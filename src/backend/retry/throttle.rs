//! # État partagé pour la résilience face aux 429
//!
//! Mémoire commune à toutes les requêtes concurrentes du proxy : permet
//! d'adapter le backoff initial après un 429 récent et de placer un modèle
//! en cooldown après détection d'un quota long-terme ou d'une saturation
//! persistante.
//!
//! L'état est tenu par modèle, et non globalement, parce qu'Albert applique
//! ses quotas par routeur : une limite journalière épuisée sur un modèle ne
//! dit rien de la disponibilité d'un autre. Le cas s'est concrétisé le
//! 27 juillet 2026, quand Albert a supprimé les limites journalières du seul
//! `DeepSeek-V4-Flash` : un cooldown global armé par un 429 journalier venu
//! du modèle de repli aurait alors refusé pendant des heures des requêtes
//! vers un modèle dépourvu de quota journalier.
//!
//! Ce module contient également deux helpers temps utilisés par la couche
//! d'exécution : `duration_until_next_utc_midnight` (pour caler le cooldown
//! TPD/RPD sur le reset Albert) et `format_duration_human` (pour les logs).

use super::classify::LimitKind;
use std::collections::HashMap;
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

/// État de résilience d'un seul modèle.
#[derive(Default)]
struct ModelThrottle {
    /// Instant du dernier 429 reçu, pour adapter le backoff initial.
    last_429_at: Option<Instant>,
    /// Instant du dernier abandon, pour détecter une saturation persistante.
    last_abandon_at: Option<Instant>,
    /// Fin du cooldown : les requêtes vers ce modèle sont refusées localement
    /// jusque-là.
    cooldown_until: Option<Instant>,
}

impl ModelThrottle {
    /// Vrai si cette entrée ne peut plus influencer aucune décision : cooldown
    /// expiré, et les deux derniers évènements sortis de leurs fenêtres.
    ///
    /// Sert à purger la table, dont les clés viennent du champ `model` des
    /// requêtes clientes et croîtraient donc au fil des modèles demandés.
    fn is_stale(&self, now: Instant) -> bool {
        let cooldown_termine = match self.cooldown_until {
            Some(until) => until <= now,
            None => true,
        };
        let dernier_429_oublie = match self.last_429_at {
            Some(t) => now.duration_since(t) >= RECENT_429_WINDOW,
            None => true,
        };
        let dernier_abandon_oublie = match self.last_abandon_at {
            Some(t) => now.duration_since(t) >= CONSECUTIVE_ABANDON_WINDOW,
            None => true,
        };
        cooldown_termine && dernier_429_oublie && dernier_abandon_oublie
    }
}

/// État partagé de résilience, indexé par modèle Albert.
///
/// Mémorise, pour chaque modèle rencontré :
/// - l'instant du dernier 429 (pour adapter le backoff initial)
/// - l'instant du dernier abandon (pour détecter une saturation persistante)
/// - une éventuelle fin de cooldown (refus local des requêtes pendant ce délai)
///
/// La table est un `Arc<Mutex<...>>` pour rester partagée à travers les
/// `clone()` que fait Axum sur l'`AppState`.
///
/// ## Granularité de l'indexation
///
/// La clé est le nom de modèle transmis à Albert, alias et repli déjà résolus
/// par les handlers. Les quotas d'Albert portent en réalité sur le routeur qui
/// sert le modèle, et un routeur peut exposer plusieurs noms : deux alias du
/// même routeur auront ici deux entrées distinctes, donc deux cooldowns armés
/// séparément. Le proxy ne connaît pas la table des routeurs, et l'erreur va
/// dans le sens prudent, chaque entrée restant plus permissive que la réalité
/// plutôt que l'inverse.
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
/// Si un thread panique en tenant ce verrou, les `lock()` suivants
/// renverront un `Err(PoisonError)` -- qu'on traite comme "pas d'info
/// disponible" : `was_recently_throttled` renvoie `false`,
/// `cooldown_remaining` renvoie `None`, `record_*` ne fait rien.
///
/// Conséquence : après une panique interne, le throttling se désactive
/// silencieusement et les requêtes passent en direct (comportement
/// fail-open). C'est un compromis volontaire : on préfère laisser passer
/// du trafic plutôt que de bloquer le proxy sur un état incohérent. Aucun
/// risque de sécurité (la panique est interne au proxy, pas attacker-controlled).
#[derive(Clone, Default)]
pub struct ThrottleState {
    /// Table `nom de modèle -> état de résilience`.
    per_model: Arc<Mutex<HashMap<String, ModelThrottle>>>,
}

impl ThrottleState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enregistre la réception d'un 429 sur un modèle (cas retry, pas abandon).
    pub(super) fn record_429(&self, model: &str) {
        self.modifier_entree(model, |entree, now| {
            entree.last_429_at = Some(now);
        });
    }

    /// Vrai si ce modèle a reçu un 429 dans la dernière `RECENT_429_WINDOW`.
    pub(super) fn was_recently_throttled(&self, model: &str) -> bool {
        match self.per_model.lock() {
            Ok(table) => table
                .get(model)
                .and_then(|entree| entree.last_429_at)
                .map(|t| t.elapsed() < RECENT_429_WINDOW)
                .unwrap_or(false),
            Err(_) => false,
        }
    }

    /// Enregistre un abandon sur un modèle et applique le cooldown si nécessaire.
    ///
    /// Deux niveaux de cooldown :
    /// - **Quota journalier (`PerDay`)** : cooldown jusqu'au prochain minuit
    ///   UTC + marge. Reflète le fait que le quota journalier ne se libérera
    ///   pas avant ce reset.
    /// - **Saturation persistante** (deux abandons à moins de
    ///   `CONSECUTIVE_ABANDON_WINDOW` d'écart) : cooldown court de filet de
    ///   sécurité (`SHORT_BACKEND_COOLDOWN`).
    ///
    /// Dans les deux cas, le cooldown ne vise que le modèle en cause.
    pub(super) fn record_abandon(&self, model: &str, kind: &LimitKind) {
        let quota_journalier = matches!(kind, LimitKind::PerDay(_));

        self.modifier_entree(model, |entree, now| {
            let abandon_recent = entree
                .last_abandon_at
                .map(|t| now.duration_since(t) < CONSECUTIVE_ABANDON_WINDOW)
                .unwrap_or(false);
            entree.last_abandon_at = Some(now);

            let cooldown_duration = if quota_journalier {
                duration_until_next_utc_midnight() + TPD_RESET_MARGIN
            } else if abandon_recent {
                SHORT_BACKEND_COOLDOWN
            } else {
                return;
            };

            entree.cooldown_until = Some(now + cooldown_duration);
        });
    }

    /// Renvoie la durée restante du cooldown de ce modèle, ou `None` s'il n'est
    /// pas actif.
    pub(super) fn cooldown_remaining(&self, model: &str) -> Option<Duration> {
        let table = self.per_model.lock().ok()?;
        let until = table.get(model)?.cooldown_until?;
        let now = Instant::now();
        if until > now {
            Some(until - now)
        } else {
            None
        }
    }

    /// Applique une modification à l'entrée d'un modèle, en la créant au besoin.
    ///
    /// La table est purgée de ses entrées inertes au passage. Purger avant de
    /// chercher l'entrée du modèle courant est sans effet sur la décision : une
    /// entrée jugée inerte n'aurait de toute façon armé aucun cooldown ni
    /// décalé aucun backoff.
    fn modifier_entree<F>(&self, model: &str, modification: F)
    where
        F: FnOnce(&mut ModelThrottle, Instant),
    {
        if let Ok(mut table) = self.per_model.lock() {
            let now = Instant::now();
            table.retain(|_, entree| !entree.is_stale(now));
            let entree = table.entry(model.to_string()).or_default();
            modification(entree, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::retry::classify::Resource;

    /// Modèle témoin des tests, et son voisin pour vérifier l'isolation.
    const MODELE: &str = "openweight-large";
    const AUTRE_MODELE: &str = "DeepSeek-V4-Flash";

    #[test]
    fn recent_initialement_faux() {
        let t = ThrottleState::new();
        assert!(!t.was_recently_throttled(MODELE));
    }

    #[test]
    fn recent_vrai_apres_record() {
        let t = ThrottleState::new();
        t.record_429(MODELE);
        assert!(t.was_recently_throttled(MODELE));
    }

    #[test]
    fn recent_partage_entre_clones() {
        let t = ThrottleState::new();
        let c = t.clone();
        c.record_429(MODELE);
        assert!(t.was_recently_throttled(MODELE));
    }

    #[test]
    fn recent_ne_deborde_pas_sur_un_autre_modele() {
        let t = ThrottleState::new();
        t.record_429(MODELE);
        assert!(!t.was_recently_throttled(AUTRE_MODELE));
    }

    #[test]
    fn cooldown_initialement_inactif() {
        let t = ThrottleState::new();
        assert!(t.cooldown_remaining(MODELE).is_none());
    }

    #[test]
    fn cooldown_actif_apres_perday() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));
        let remaining = t.cooldown_remaining(MODELE);
        assert!(remaining.is_some());
        let d = remaining.unwrap();
        // Cooldown jusqu'au prochain minuit UTC + marge : entre quelques secondes
        // et un peu plus de 24 h selon l'heure UTC du test.
        assert!(d >= Duration::from_secs(1));
        assert!(d <= Duration::from_secs(SECONDS_PER_DAY) + TPD_RESET_MARGIN);
    }

    /// Le cas qui motive l'indexation par modèle : Albert a supprimé les limites
    /// journalières de `DeepSeek-V4-Flash` seul. Un 429 journalier venu du modèle
    /// de repli ne doit pas refuser les requêtes vers un modèle qui n'a plus de
    /// quota journalier.
    #[test]
    fn cooldown_journalier_ne_deborde_pas_sur_un_autre_modele() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));
        assert!(t.cooldown_remaining(MODELE).is_some());
        assert!(t.cooldown_remaining(AUTRE_MODELE).is_none());
    }

    #[test]
    fn cooldown_inactif_apres_perminute_unique() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
        assert!(t.cooldown_remaining(MODELE).is_none());
    }

    #[test]
    fn cooldown_apres_2_abandons_consecutifs() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
        assert!(t.cooldown_remaining(MODELE).is_none());
        t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
        let remaining = t.cooldown_remaining(MODELE);
        assert!(remaining.is_some());
        let d = remaining.unwrap();
        assert!(d <= SHORT_BACKEND_COOLDOWN);
        assert!(d > SHORT_BACKEND_COOLDOWN - Duration::from_secs(2));
    }

    /// Deux abandons par minute sur deux modèles différents ne sont pas deux
    /// abandons consécutifs : chaque modèle compte les siens.
    #[test]
    fn deux_abandons_sur_deux_modeles_ne_declenchent_pas_de_cooldown() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
        t.record_abandon(AUTRE_MODELE, &LimitKind::PerMinute(Resource::Tokens));
        assert!(t.cooldown_remaining(MODELE).is_none());
        assert!(t.cooldown_remaining(AUTRE_MODELE).is_none());
    }

    #[test]
    fn cooldown_perhour_seul_ne_declenche_pas() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerHour(Resource::Requests));
        assert!(t.cooldown_remaining(MODELE).is_none());
    }

    #[test]
    fn cooldown_partage_entre_clones() {
        let t = ThrottleState::new();
        let c = t.clone();
        c.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));
        assert!(t.cooldown_remaining(MODELE).is_some());
    }

    /// Une entrée sans cooldown actif et dont les évènements sont sortis de
    /// leurs fenêtres est purgée, sinon la table croîtrait au fil des modèles
    /// demandés par les clients.
    #[test]
    fn entree_inerte_purgee_a_la_modification_suivante() {
        let t = ThrottleState::new();
        t.record_429(MODELE);
        // On vieillit artificiellement l'entrée au-delà de la fenêtre des 429.
        // `checked_sub` renvoie `None` sur une machine démarrée depuis moins
        // longtemps que la fenêtre, cas où l'entrée est inerte de la même façon.
        if let Ok(mut table) = t.per_model.lock() {
            let entree = table.get_mut(MODELE).unwrap();
            entree.last_429_at =
                Instant::now().checked_sub(RECENT_429_WINDOW + Duration::from_secs(1));
        }

        t.record_429(AUTRE_MODELE);

        let table = t.per_model.lock().unwrap();
        assert!(!table.contains_key(MODELE));
        assert!(table.contains_key(AUTRE_MODELE));
    }

    /// À l'inverse, un cooldown encore actif protège son entrée de la purge,
    /// même longtemps après le 429 qui l'a armé.
    #[test]
    fn entree_en_cooldown_survit_a_la_purge() {
        let t = ThrottleState::new();
        t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));

        t.record_429(AUTRE_MODELE);

        assert!(t.cooldown_remaining(MODELE).is_some());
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
