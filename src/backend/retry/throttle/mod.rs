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

/// Prolongation quand le quota est encore épuisé après le reset supposé.
///
/// Minuit UTC est une hypothèse, non documentée par Albert. Plutôt que de la
/// vérifier, on la laisse se tester : la première requête après l'échéance dit
/// si elle était bonne, et le journal date le vrai retour.
const PROLONGATION_JOURNALIERE: Duration = Duration::from_secs(3600);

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
    /// Vrai quand le cooldown courant vient d'un quota journalier épuisé.
    ///
    /// Sans ce drapeau, la page d'état affiche la même ligne pour un filet de
    /// sécurité de trente secondes et pour un modèle indisponible jusqu'à
    /// minuit. Ce ne sont pas les mêmes nouvelles.
    cooldown_journalier: bool,
}

impl ModelThrottle {
    /// Vrai si cette entrée ne peut plus influencer aucune décision : cooldown
    /// expiré et les deux derniers évènements sortis de leurs fenêtres.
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

/// État de résilience d'un modèle, tel que la page d'état le montre.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InstantaneThrottle {
    pub modele: String,
    /// Secondes restantes avant la fin du cooldown, s'il est armé.
    pub cooldown_restant_secs: Option<u64>,
    /// Ancienneté du dernier 429 suivi d'un nouvel essai, en secondes.
    pub dernier_429_il_y_a_secs: Option<u64>,
    /// Ancienneté du dernier abandon, en secondes.
    ///
    /// Distinct du champ précédent, qui n'est renseigné que sur les 429 suivis
    /// d'une nouvelle tentative. Un abandon est pourtant l'évènement le plus
    /// parlant : c'est celui qui a fait remonter une erreur au client. Le taire
    /// laisserait un modèle refusé passer pour un modèle sans histoire, tant
    /// qu'un second abandon rapproché n'a pas armé de cooldown.
    pub dernier_abandon_il_y_a_secs: Option<u64>,
    /// Vrai quand le cooldown armé vient d'un quota journalier épuisé.
    ///
    /// La page dit alors que le modèle est indisponible jusqu'au reset, au lieu
    /// d'afficher une durée que le lecteur doit interpréter lui-même.
    pub cooldown_journalier: bool,
}

/// État partagé de résilience, indexé par modèle Albert.
///
/// La clé est le nom transmis à Albert, alias et repli résolus. Les quotas
/// portent en réalité sur le routeur qui sert le modèle et un routeur peut
/// exposer plusieurs noms : deux alias auront donc deux cooldowns séparés. Le
/// proxy ne connaît pas la table des routeurs et l'erreur va dans le sens
/// permissif.
///
/// `std::sync::Mutex` et non celui de Tokio : le verrou n'est jamais tenu à
/// travers un `await`, c'est le cas que la doc Tokio réserve au verrou standard.
/// Un verrou empoisonné par une panique est traité comme une absence
/// d'information : le throttling se désactive au lieu de bloquer le proxy.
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

            // Le cooldown journalier précédent est arrivé à son terme et Albert
            // refuse toujours : minuit UTC n'était pas la bonne échéance.
            let reset_manque = entree.cooldown_journalier
                && entree.cooldown_until.map(|fin| fin <= now).unwrap_or(false);

            let cooldown_duration = if quota_journalier {
                if reset_manque {
                    tracing::warn!(
                        "🗓 Quota journalier de {} toujours épuisé après le reset supposé, \
                         nouvelle tentative dans 1 h",
                        model
                    );
                    PROLONGATION_JOURNALIERE
                } else {
                    duration_until_next_utc_midnight() + TPD_RESET_MARGIN
                }
            } else if abandon_recent {
                SHORT_BACKEND_COOLDOWN
            } else {
                return;
            };

            entree.cooldown_until = Some(now + cooldown_duration);
            entree.cooldown_journalier = quota_journalier;
        });
    }

    /// Renvoie la durée restante du cooldown de ce modèle ou `None` s'il n'est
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

    /// Instantané de la résilience, modèle par modèle, pour la page d'état.
    ///
    /// Ne renvoie que les modèles qui portent une information vivante : un
    /// cooldown en cours ou un 429 récent. Les entrées inertes ne diraient rien
    /// et alourdiraient la lecture.
    ///
    /// Un verrou empoisonné donne une liste vide, dans la même logique
    /// d'ouverture que le reste du module : l'absence de mesure ne doit pas
    /// faire échouer une requête de consultation.
    pub fn instantane(&self) -> Vec<InstantaneThrottle> {
        let Ok(table) = self.per_model.lock() else {
            return Vec::new();
        };

        let maintenant = Instant::now();
        let mut lignes: Vec<InstantaneThrottle> = table
            .iter()
            .filter_map(|(modele, etat)| {
                let cooldown = etat
                    .cooldown_until
                    .filter(|fin| *fin > maintenant)
                    .map(|fin| (fin - maintenant).as_secs());
                let dernier_429 = etat
                    .last_429_at
                    .map(|instant| maintenant.duration_since(instant).as_secs());
                let dernier_abandon = etat
                    .last_abandon_at
                    .map(|instant| maintenant.duration_since(instant).as_secs());

                if cooldown.is_none() && dernier_429.is_none() && dernier_abandon.is_none() {
                    return None;
                }
                Some(InstantaneThrottle {
                    modele: modele.clone(),
                    cooldown_restant_secs: cooldown,
                    dernier_429_il_y_a_secs: dernier_429,
                    dernier_abandon_il_y_a_secs: dernier_abandon,
                    // Ne vaut que tant qu'un cooldown est armé : passé le
                    // reset, le drapeau reste posé mais n'est plus lu.
                    cooldown_journalier: cooldown.is_some() && etat.cooldown_journalier,
                })
            })
            .collect();

        lignes.sort_by(|a, b| a.modele.cmp(&b.modele));
        lignes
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
mod tests;
