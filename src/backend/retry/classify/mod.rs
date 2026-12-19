//! # Classification des réponses 429 d'Albert
//!
//! Logique pure (sans I/O) qui décide, pour un `429 Too Many Requests` donné,
//! s'il faut réessayer (et après combien de temps) ou abandonner. Distingue
//! les limites courtes (par seconde, minute) qui sont récupérables des
//! limites longues (par heure, jour) qui ne le sont pas dans une session.
//!
//! L'en-tête `Retry-After` décide en premier : au-delà de
//! `MAX_RETRY_AFTER_SECONDS`, c'est un quota long et on abandonne. Sans lui,
//! le corps tranche, "per day" et "per hour" font abandonner. Sinon backoff :
//! 6, 12, 24 puis 48 secondes.
//!
//! Le cadencement des reprises sur panne d'Albert (502, 503) vit ici aussi :
//! même backoff, mais sans abandon possible.

use std::time::Duration;

/// Nombre maximal de tentatives de retry après l'appel initial.
pub const MAX_RETRIES: u32 = 4;

/// Backoff par défaut (en secondes) quand aucun délai n'est imposé par le serveur.
///
/// La quatrième marche couvre la fenêtre TPM d'Albert, qui se réinitialise sur
/// 60 secondes : les trois d'origine ne cumulaient que 42 secondes et
/// abandonnaient juste avant. Les deux abandons relevés en session saturée
/// venaient de là.
pub const BACKOFF_SECONDS: [u64; 4] = [6, 12, 24, 48];

/// Délai utilisé au-delà du dernier indice de `BACKOFF_SECONDS`.
/// Évalué à la compilation : si `BACKOFF_SECONDS` était vide, ce serait une erreur de build.
const FALLBACK_BACKOFF_SECONDS: u64 = BACKOFF_SECONDS[BACKOFF_SECONDS.len() - 1];

/// Au-delà de ce délai, on considère que le serveur signale une limite longue
/// (par jour, par heure) et on abandonne plutôt que d'attendre.
pub const MAX_RETRY_AFTER_SECONDS: u64 = 120;

/// Décision à prendre face à une réponse 429.
#[derive(Debug, PartialEq, Eq)]
pub enum RetryDecision {
    /// Attendre la durée indiquée puis réessayer.
    RetryAfter(Duration),
    /// Abandonner immédiatement et remonter l'erreur au client.
    Abandon,
}

/// Ressource sur laquelle la limite porte (requêtes ou jetons).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Resource {
    /// Limite sur le nombre de requêtes (R... des sigles RPM/RPD...).
    Requests,
    /// Limite sur le nombre de jetons en entrée ou sortie (T... des sigles TPM/TPD...).
    Tokens,
    /// Impossible de déterminer (pas de marqueur explicite dans le body).
    Unspecified,
}

impl Resource {
    /// Lettre du sigle : `R` pour Requests, `T` pour Tokens, `R/T` sinon.
    fn letter(self) -> &'static str {
        match self {
            Resource::Requests => "R",
            Resource::Tokens => "T",
            Resource::Unspecified => "R/T",
        }
    }
}

/// Nature de la limite identifiée dans la réponse 429.
///
/// Permet de tracer dans les logs quel type de quota a été déclenché,
/// indépendamment de la décision (retry ou abandon).
#[derive(Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// Header `Retry-After` du serveur (valeur en secondes).
    HeaderRetryAfter(u64),
    /// Limite par seconde (RPS ou TPS selon `Resource`).
    PerSecond(Resource),
    /// Limite par minute (RPM ou TPM selon `Resource`).
    PerMinute(Resource),
    /// Limite par heure (RPH ou TPH selon `Resource`).
    PerHour(Resource),
    /// Limite par jour (RPD ou TPD selon `Resource`).
    PerDay(Resource),
    /// Aucun marqueur reconnaissable, backoff par défaut.
    Unknown,
}

impl LimitKind {
    /// Nom stable du type de limite, destiné aux compteurs de la page d'état.
    ///
    /// Distinct de l'affichage : celui-ci fait figurer la valeur du
    /// `Retry-After`, ce qui donnerait autant de clés distinctes que de durées
    /// annoncées par Albert. Une table de compteurs doit rester bornée, donc on
    /// ne garde ici que la nature de la limite.
    pub fn etiquette(&self) -> &'static str {
        match self {
            LimitKind::HeaderRetryAfter(_) => "Retry-After",
            LimitKind::PerSecond(r) => match r.letter() {
                "R" => "RPS",
                "T" => "TPS",
                _ => "par seconde",
            },
            LimitKind::PerMinute(r) => match r.letter() {
                "R" => "RPM",
                "T" => "TPM",
                _ => "par minute",
            },
            LimitKind::PerHour(r) => match r.letter() {
                "R" => "RPH",
                "T" => "TPH",
                _ => "par heure",
            },
            LimitKind::PerDay(r) => match r.letter() {
                "R" => "RPD",
                "T" => "TPD",
                _ => "par jour",
            },
            LimitKind::Unknown => "indéterminé",
        }
    }
}

impl std::fmt::Display for LimitKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LimitKind::HeaderRetryAfter(s) => write!(f, "Retry-After={}s", s),
            LimitKind::PerSecond(r) => write!(f, "{}PS", r.letter()),
            LimitKind::PerMinute(r) => write!(f, "{}PM", r.letter()),
            LimitKind::PerHour(r) => write!(f, "{}PH", r.letter()),
            LimitKind::PerDay(r) => write!(f, "{}PD", r.letter()),
            LimitKind::Unknown => write!(f, "indéterminé"),
        }
    }
}

/// Détecte la ressource (`Requests` / `Tokens`) dans le body 429.
///
/// On teste `token` en premier car les variantes "input tokens" / "output
/// tokens" contiennent toujours le mot. Le singulier couvre aussi les textes
/// d'Albert 0.9.1 : "Token limit per minute exceeded.", "Request limit...".
fn detect_resource(body_lower: &str) -> Resource {
    if body_lower.contains("token") {
        Resource::Tokens
    } else if body_lower.contains("request") {
        Resource::Requests
    } else {
        Resource::Unspecified
    }
}

/// Extrait le champ `detail` du corps JSON renvoyé par Albert.
///
/// Albert renvoie typiquement `{"detail":"10 requests per minute exceeded..."}`.
/// Cette aide retourne `None` si le corps n'est pas du JSON ou ne contient pas
/// le champ attendu. L'appelant peut alors logger le corps brut.
pub fn extract_detail(body: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()?
        .get("detail")?
        .as_str()
        .map(str::to_string)
}

/// Classifie une réponse 429 et décide du comportement.
///
/// # Arguments
/// * `retry_after_header` - Valeur brute du header `Retry-After` si présent
/// * `body` - Corps de la réponse (peut contenir un `detail` parsable)
/// * `attempt` - Numéro de la tentative à venir (1-indexé)
///
/// # Retour
/// Couple `(décision, nature de la limite)` pour permettre un logging informatif
/// dès le premier 429.
pub fn classify_429(
    retry_after_header: Option<&str>,
    body: &str,
    attempt: u32,
) -> (RetryDecision, LimitKind) {
    // 1. Le header Retry-After est prioritaire s'il est présent et numérique
    if let Some(value) = retry_after_header.and_then(|s| s.trim().parse::<u64>().ok()) {
        let kind = LimitKind::HeaderRetryAfter(value);
        let decision = if value <= MAX_RETRY_AFTER_SECONDS {
            RetryDecision::RetryAfter(Duration::from_secs(value.max(1)))
        } else {
            RetryDecision::Abandon
        };
        return (decision, kind);
    }

    // 2. Inspection du corps : on identifie la fenêtre et la ressource
    let body_lower = body.to_lowercase();
    let resource = detect_resource(&body_lower);

    if body_lower.contains("per day") {
        return (RetryDecision::Abandon, LimitKind::PerDay(resource));
    }
    if body_lower.contains("per hour") {
        return (RetryDecision::Abandon, LimitKind::PerHour(resource));
    }

    let kind = if body_lower.contains("per minute") {
        LimitKind::PerMinute(resource)
    } else if body_lower.contains("per second") {
        LimitKind::PerSecond(resource)
    } else {
        LimitKind::Unknown
    };

    // 3. Backoff exponentiel par défaut pour les limites courtes
    let idx = attempt.saturating_sub(1) as usize;
    let secs = BACKOFF_SECONDS
        .get(idx)
        .copied()
        .unwrap_or(FALLBACK_BACKOFF_SECONDS);
    (RetryDecision::RetryAfter(Duration::from_secs(secs)), kind)
}

// ===============================================================
//  Pannes amont (502 / 503)
// ===============================================================

/// Dit si le statut vient d'une panne d'Albert plutôt que d'un refus.
///
/// 502 et 503 : le frontal nginx n'a pas joint son backend, la requête n'a
/// jamais atteint le modèle, la renvoyer ne coûte rien. 504 exclu : là, le
/// backend a pu la traiter et la reprendre facturerait deux fois.
pub fn est_panne_amont(statut: u16) -> bool {
    statut == 502 || statut == 503
}

/// Délai avant la tentative suivante, face à une panne amont.
///
/// Suit les marches de [`BACKOFF_SECONDS`] (`attempt` est 1-indexé), puis
/// reste à `palier`. Pas de plafond de tentatives ici : on repique jusqu'au
/// retour d'Albert et un délai qui doublerait sans fin attendrait des heures.
pub fn delai_panne_amont(attempt: u32, palier: Duration) -> Duration {
    let indice = attempt.saturating_sub(1) as usize;

    match BACKOFF_SECONDS.get(indice) {
        Some(secondes) => Duration::from_secs(*secondes),
        None => palier,
    }
}

/// Un 503 "too busy" : le modèle est saturé, pas en panne.
pub fn est_saturation(statut: u16, corps: &str) -> bool {
    statut == 503 && corps.to_lowercase().contains("too busy")
}

/// Délai avant de réessayer un modèle saturé : celui d'Albert, puis les marches
/// de la panne, car un modèle fermé répond aussi "too busy".
pub fn delai_saturation(attempt: u32, retry_after: Option<&str>, palier: Duration) -> Duration {
    let Some(secondes) = retry_after.and_then(|valeur| valeur.trim().parse::<u64>().ok()) else {
        return delai_panne_amont(attempt, palier);
    };
    let demande = Duration::from_secs(secondes.clamp(1, MAX_RETRY_AFTER_SECONDS));
    if attempt <= 1 {
        return demande;
    }
    demande.max(delai_panne_amont(attempt - 1, palier))
}

#[cfg(test)]
mod tests;
