//! # État partagé pour la résilience face aux 429
//!
//! Mémoire commune à toutes les requêtes concurrentes du proxy : permet
//! d'adapter le backoff initial après un 429 récent et de placer le backend
//! en cooldown après détection d'un quota long-terme ou d'une saturation
//! persistante.
//!
//! Ce module contient également deux helpers temps utilisés par la couche
//! d'exécution : `duration_until_next_utc_midnight` (pour caler le cooldown
//! TPD/RPD sur le reset Albert) et `format_duration_human` (pour les logs).

use super::classify::LimitKind;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Fenêtre pendant laquelle un 429 récent est considéré comme "pertinent"
/// pour adapter le backoff de la prochaine requête.
pub(super) const RECENT_429_WINDOW: Duration = Duration::from_secs(30);

/// Décalage appliqué à l'index du backoff quand un 429 récent est mémorisé.
/// Avec `BACKOFF_SECONDS = [6, 12, 24, 48]`, un offset de 1 démarre la séquence
/// à 12 s au lieu de 6 s, couvrant mieux la fenêtre TPM glissante de 60 s.
pub(super) const RECENT_429_BACKOFF_OFFSET: u32 = 1;

/// Cooldown court placé sur le backend en filet de sécurité quand deux abandons
/// surviennent à moins de `CONSECUTIVE_ABANDON_WINDOW` d'écart. Pour les quotas
/// journaliers (`PerDay`), on utilise un cooldown plus long calculé jusqu'au
/// prochain minuit UTC (cf. `duration_until_next_utc_midnight`).
const SHORT_BACKEND_COOLDOWN: Duration = Duration::from_secs(300);

/// Deux abandons à moins de cette durée d'écart déclenchent un cooldown
/// générique du backend, indépendamment du type de limite.
const CONSECUTIVE_ABANDON_WINDOW: Duration = Duration::from_secs(60);

/// Marge ajoutée au cooldown TPD/RPD pour ne pas tester pile à la frontière
/// du reset journalier. Évite une rafale d'erreurs si l'horloge serveur dérive.
const TPD_RESET_MARGIN: Duration = Duration::from_secs(60);

/// Nombre de secondes dans une journée. Pas de seconde intercalaire en temps Unix.
const SECONDS_PER_DAY: u64 = 86_400;

/// Durée restante jusqu'au prochain minuit UTC.
///
/// OpenGateLLM (qui sert Albert) utilise par défaut `FixedWindowRateLimiter`
/// de la bibliothèque Python `limits`. Cette dernière calcule la fenêtre
/// journalière via `int(time.time() // 86400)`, ce qui aligne le reset sur
/// 00:00:00 UTC (soit ~1 h ou ~2 h heure de Paris selon DST).
fn duration_until_next_utc_midnight() -> Duration {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let seconds_into_day = now_secs % SECONDS_PER_DAY;
    Duration::from_secs(SECONDS_PER_DAY - seconds_into_day)
}

/// Formate une durée en `Hh MMm`, `Mm SSs` ou `Ss` selon sa grandeur.
pub(super) fn format_duration_human(d: Duration) -> String {
    let total = d.as_secs();
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{}h{:02}m", h, m)
    } else if m > 0 {
        format!("{}m{:02}s", m, s)
    } else {
        format!("{}s", s)
    }
}

/// État partagé de résilience.
///
/// Mémorise :
/// - l'instant du dernier 429 (pour adapter le backoff initial)
/// - l'instant du dernier abandon (pour détecter une saturation persistante)
/// - une éventuelle fin de cooldown (refus local des requêtes pendant ce délai)
///
/// Tous les champs sont des `Arc<Mutex<...>>` pour rester partagés à travers
/// les `clone()` que fait Axum sur l'`AppState`.
///
/// ## Choix de `std::sync::Mutex` plutôt que `tokio::sync::Mutex`
///
/// La doc Tokio recommande explicitement `std::sync::Mutex` quand le verrou
/// n'est jamais tenu à travers un `await` :
/// <https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html>
///
/// Toutes nos sections critiques sont des accès en mémoire de quelques
/// nanosecondes (lecture/écriture d'un `Option<Instant>`), sans I/O ni
/// `await` à l'intérieur. `std::sync::Mutex` est strictement plus performant
/// dans ce cas (pas de futur, pas de scheduling Tokio).
///
/// ## Gestion du poison silencieuse
///
/// Si un thread panique en tenant l'un de ces verrous, les `lock()`
/// suivants renverront un `Err(PoisonError)` -- qu'on traite comme "pas
/// d'info disponible" : `was_recently_throttled` renvoie `false`,
/// `cooldown_remaining` renvoie `None`, `record_*` ne fait rien.
///
/// Conséquence : après une panique interne, le throttling se désactive
/// silencieusement et les requêtes passent en direct (comportement
/// fail-open). C'est un compromis volontaire : on préfère laisser passer
/// du trafic plutôt que de bloquer le proxy sur un état incohérent. Aucun
/// risque de sécurité (la panique est interne au proxy, pas attacker-controlled).
#[derive(Clone, Default)]
pub struct ThrottleState {
    last_429_at: Arc<Mutex<Option<Instant>>>,
    last_abandon_at: Arc<Mutex<Option<Instant>>>,
    cooldown_until: Arc<Mutex<Option<Instant>>>,
}

impl ThrottleState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enregistre la réception d'un 429 (cas retry, pas abandon).
    pub(super) fn record_429(&self) {
        if let Ok(mut guard) = self.last_429_at.lock() {
            *guard = Some(Instant::now());
        }
    }

    /// Vrai si un 429 a été reçu dans la dernière `RECENT_429_WINDOW`.
    pub(super) fn was_recently_throttled(&self) -> bool {
        match self.last_429_at.lock() {
            Ok(guard) => guard
                .as_ref()
                .map(|t| t.elapsed() < RECENT_429_WINDOW)
                .unwrap_or(false),
            Err(_) => false,
        }
    }

    /// Enregistre un abandon et applique le cooldown si nécessaire.
    ///
    /// Deux niveaux de cooldown :
    /// - **Quota journalier (`PerDay`)** : cooldown jusqu'au prochain minuit
    ///   UTC + marge. Reflète le fait que le quota journalier ne se libérera
    ///   pas avant ce reset.
    /// - **Saturation persistante** (deux abandons à moins de
    ///   `CONSECUTIVE_ABANDON_WINDOW` d'écart) : cooldown court de filet de
    ///   sécurité (`SHORT_BACKEND_COOLDOWN`).
    pub(super) fn record_abandon(&self, kind: &LimitKind) {
        let now = Instant::now();

        let was_recent_abandon = if let Ok(mut guard) = self.last_abandon_at.lock() {
            let recent = guard
                .map(|t| now.duration_since(t) < CONSECUTIVE_ABANDON_WINDOW)
                .unwrap_or(false);
            *guard = Some(now);
            recent
        } else {
            false
        };

        let cooldown_duration = if matches!(kind, LimitKind::PerDay(_)) {
            duration_until_next_utc_midnight() + TPD_RESET_MARGIN
        } else if was_recent_abandon {
            SHORT_BACKEND_COOLDOWN
        } else {
            return;
        };

        if let Ok(mut guard) = self.cooldown_until.lock() {
            *guard = Some(now + cooldown_duration);
        }
    }

    /// Renvoie la durée restante du cooldown, ou `None` s'il n'est pas actif.
    pub(super) fn cooldown_remaining(&self) -> Option<Duration> {
        let guard = self.cooldown_until.lock().ok()?;
        let until = (*guard)?;
        let now = Instant::now();
        if until > now {
            Some(until - now)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::retry::classify::Resource;

    #[test]
    fn recent_initialement_faux() {
        let t = ThrottleState::new();
        assert!(!t.was_recently_throttled());
    }

    #[test]
    fn recent_vrai_apres_record() {
        let t = ThrottleState::new();
        t.record_429();
        assert!(t.was_recently_throttled());
    }

    #[test]
    fn recent_partage_entre_clones() {
        let t = ThrottleState::new();
        let c = t.clone();
        c.record_429();
        assert!(t.was_recently_throttled());
    }

    #[test]
    fn cooldown_initialement_inactif() {
        let t = ThrottleState::new();
        assert!(t.cooldown_remaining().is_none());
    }

    #[test]
    fn cooldown_actif_apres_perday() {
        let t = ThrottleState::new();
        t.record_abandon(&LimitKind::PerDay(Resource::Tokens));
        let remaining = t.cooldown_remaining();
        assert!(remaining.is_some());
        let d = remaining.unwrap();
        // Cooldown jusqu'au prochain minuit UTC + marge : entre quelques secondes
        // et un peu plus de 24 h selon l'heure UTC du test.
        assert!(d >= Duration::from_secs(1));
        assert!(d <= Duration::from_secs(SECONDS_PER_DAY) + TPD_RESET_MARGIN);
    }

    #[test]
    fn cooldown_inactif_apres_perminute_unique() {
        let t = ThrottleState::new();
        t.record_abandon(&LimitKind::PerMinute(Resource::Tokens));
        assert!(t.cooldown_remaining().is_none());
    }

    #[test]
    fn cooldown_apres_2_abandons_consecutifs() {
        let t = ThrottleState::new();
        t.record_abandon(&LimitKind::PerMinute(Resource::Tokens));
        assert!(t.cooldown_remaining().is_none());
        t.record_abandon(&LimitKind::PerMinute(Resource::Tokens));
        let remaining = t.cooldown_remaining();
        assert!(remaining.is_some());
        let d = remaining.unwrap();
        assert!(d <= SHORT_BACKEND_COOLDOWN);
        assert!(d > SHORT_BACKEND_COOLDOWN - Duration::from_secs(2));
    }

    #[test]
    fn cooldown_perhour_seul_ne_declenche_pas() {
        let t = ThrottleState::new();
        t.record_abandon(&LimitKind::PerHour(Resource::Requests));
        assert!(t.cooldown_remaining().is_none());
    }

    #[test]
    fn cooldown_partage_entre_clones() {
        let t = ThrottleState::new();
        let c = t.clone();
        c.record_abandon(&LimitKind::PerDay(Resource::Tokens));
        assert!(t.cooldown_remaining().is_some());
    }

    #[test]
    fn duration_until_next_utc_midnight_dans_la_journee() {
        let d = duration_until_next_utc_midnight();
        assert!(d > Duration::ZERO);
        assert!(d <= Duration::from_secs(SECONDS_PER_DAY));
    }

    #[test]
    fn format_duration_human_lisible() {
        assert_eq!(format_duration_human(Duration::from_secs(5)), "5s");
        assert_eq!(format_duration_human(Duration::from_secs(65)), "1m05s");
        assert_eq!(format_duration_human(Duration::from_secs(3725)), "1h02m");
        assert_eq!(format_duration_human(Duration::from_secs(86400)), "24h00m");
    }
}
