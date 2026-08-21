//! # Classification des réponses 429 d'Albert
//!
//! Logique pure (sans I/O) qui décide, pour un `429 Too Many Requests` donné,
//! s'il faut réessayer (et après combien de temps) ou abandonner. Distingue
//! les limites courtes (par seconde, minute) qui sont récupérables des
//! limites longues (par heure, jour) qui ne le sont pas dans une session.
//!
//! ## Règles de décision
//!
//! 1. Si le header `Retry-After` est présent :
//!    - Valeur ≤ `MAX_RETRY_AFTER_SECONDS` → on attend et on réessaie
//!    - Valeur > `MAX_RETRY_AFTER_SECONDS` → on abandonne (probable quota long)
//! 2. Sinon, on inspecte le corps de la réponse :
//!    - "per day" / "per hour" → on abandonne
//!    - rien de reconnaissable ou "per minute" / "per second" → backoff
//! 3. Par défaut, backoff exponentiel : 6 s, 12 s, 24 s, 48 s, soit quatre
//!    réessais après l'appel initial.

use std::time::Duration;

/// Nombre maximal de tentatives de retry après l'appel initial.
pub const MAX_RETRIES: u32 = 4;

/// Backoff par défaut (en secondes) quand aucun délai n'est imposé par le serveur.
///
/// La dernière marche existe pour couvrir la fenêtre TPM d'Albert, qui se
/// réinitialise sur 60 secondes.
///
/// Deux chemins coexistent, selon que `RECENT_429_BACKOFF_OFFSET` décale ou non
/// l'indice de départ (cf. `throttle.rs`) :
///
/// - premier 429 après une période calme, sans décalage : les trois marches
///   d'origine ne cumulaient que 42 secondes, en deçà de la fenêtre. Avec la
///   quatrième, le cumul atteint 90 secondes ;
/// - 429 datant de moins de `RECENT_429_WINDOW`, avec décalage : la séquence
///   démarre à 12 s et le dernier indice retombe sur `FALLBACK_BACKOFF_SECONDS`,
///   soit 12 + 24 + 48 + 48 = 132 secondes, contre 60 auparavant.
///
/// Les deux abandons relevés dans le journal d'une session Claude Code saturée
/// sont survenus sur le premier chemin, celui qui s'arrêtait à 42 secondes ;
/// aucune séquence décalée, déjà à 60 secondes, n'a abandonné. C'est donc bien
/// le chemin sans décalage que la quatrième marche corrige, le second n'étant
/// allongé que par effet de bord.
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
/// On teste `tokens` en premier car les variantes "input tokens" / "output
/// tokens" contiennent toujours le mot.
fn detect_resource(body_lower: &str) -> Resource {
    if body_lower.contains("tokens") {
        Resource::Tokens
    } else if body_lower.contains("requests") {
        Resource::Requests
    } else {
        Resource::Unspecified
    }
}

/// Extrait le champ `detail` du corps JSON renvoyé par Albert.
///
/// Albert renvoie typiquement `{"detail":"10 requests per minute exceeded..."}`.
/// Cette aide retourne `None` si le corps n'est pas du JSON ou ne contient pas
/// le champ attendu -- l'appelant peut alors logger le corps brut.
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

#[cfg(test)]
mod tests;
