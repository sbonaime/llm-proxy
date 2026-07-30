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
    /// Limite sur le nombre de requêtes (R… des sigles RPM/RPD…).
    Requests,
    /// Limite sur le nombre de jetons en entrée ou sortie (T… des sigles TPM/TPD…).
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
mod tests {
    use super::*;

    #[test]
    fn header_court_donne_retry_after() {
        let (decision, kind) = classify_429(Some("5"), "", 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(5)));
        assert_eq!(kind, LimitKind::HeaderRetryAfter(5));
    }

    #[test]
    fn header_zero_arrondi_a_une_seconde() {
        let (decision, kind) = classify_429(Some("0"), "", 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(1)));
        assert_eq!(kind, LimitKind::HeaderRetryAfter(0));
    }

    #[test]
    fn header_long_donne_abandon() {
        let (decision, kind) = classify_429(Some("3600"), "", 1);
        assert_eq!(decision, RetryDecision::Abandon);
        assert_eq!(kind, LimitKind::HeaderRetryAfter(3600));
    }

    #[test]
    fn header_invalide_traite_comme_absent() {
        let (decision, kind) = classify_429(Some("not-a-number"), "", 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(6)));
        assert_eq!(kind, LimitKind::Unknown);
    }

    #[test]
    fn body_per_day_requests_donne_rpd() {
        let body = r#"{"detail":"500 requests per day exceeded (remaining: 0)."}"#;
        let (decision, kind) = classify_429(None, body, 1);
        assert_eq!(decision, RetryDecision::Abandon);
        assert_eq!(kind, LimitKind::PerDay(Resource::Requests));
    }

    #[test]
    fn body_per_hour_requests_donne_rph() {
        let body = r#"{"detail":"100 requests per hour exceeded."}"#;
        let (decision, kind) = classify_429(None, body, 1);
        assert_eq!(decision, RetryDecision::Abandon);
        assert_eq!(kind, LimitKind::PerHour(Resource::Requests));
    }

    #[test]
    fn body_per_minute_requests_donne_rpm() {
        let body = r#"{"detail":"10 requests per minute exceeded (remaining: 0)."}"#;
        let (decision, kind) = classify_429(None, body, 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(6)));
        assert_eq!(kind, LimitKind::PerMinute(Resource::Requests));
    }

    #[test]
    fn body_per_minute_input_tokens_donne_tpm() {
        let body = r#"{"detail":"128000 input tokens per minute exceeded (remaining: 0)."}"#;
        let (decision, kind) = classify_429(None, body, 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(6)));
        assert_eq!(kind, LimitKind::PerMinute(Resource::Tokens));
    }

    #[test]
    fn body_per_minute_output_tokens_donne_tpm() {
        let body = r#"{"detail":"5000 output tokens per minute exceeded."}"#;
        let (decision, kind) = classify_429(None, body, 1);
        assert_eq!(kind, LimitKind::PerMinute(Resource::Tokens));
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(6)));
    }

    #[test]
    fn body_per_day_tokens_donne_tpd() {
        let body = r#"{"detail":"5000000 tokens per day exceeded."}"#;
        let (_, kind) = classify_429(None, body, 1);
        assert_eq!(kind, LimitKind::PerDay(Resource::Tokens));
    }

    #[test]
    fn body_per_second_donne_backoff_avec_kind_seconde() {
        let body = r#"{"detail":"5 requests per second exceeded."}"#;
        let (decision, kind) = classify_429(None, body, 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(6)));
        assert_eq!(kind, LimitKind::PerSecond(Resource::Requests));
    }

    #[test]
    fn backoff_progresse_avec_tentatives() {
        let (d1, _) = classify_429(None, "", 1);
        let (d2, _) = classify_429(None, "", 2);
        let (d3, _) = classify_429(None, "", 3);
        let (d4, _) = classify_429(None, "", 4);
        assert_eq!(d1, RetryDecision::RetryAfter(Duration::from_secs(6)));
        assert_eq!(d2, RetryDecision::RetryAfter(Duration::from_secs(12)));
        assert_eq!(d3, RetryDecision::RetryAfter(Duration::from_secs(24)));
        assert_eq!(d4, RetryDecision::RetryAfter(Duration::from_secs(48)));
    }

    #[test]
    fn backoff_plafonne_au_dela_du_tableau() {
        let (decision, _) = classify_429(None, "", 99);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(48)));
    }

    /// La séquence complète doit couvrir la fenêtre TPM d'Albert, qui se
    /// réinitialise sur 60 secondes. Sans cette garantie, une session qui
    /// sature le quota de jetons par minute abandonne avant sa réouverture.
    #[test]
    fn backoff_cumule_couvre_la_fenetre_tpm() {
        let cumul: u64 = BACKOFF_SECONDS.iter().sum();
        assert!(
            cumul >= 60,
            "le backoff cumulé ({} s) doit couvrir la fenêtre TPM de 60 s",
            cumul
        );
        assert_eq!(
            BACKOFF_SECONDS.len() as u32,
            MAX_RETRIES,
            "chaque retry doit avoir sa marche de backoff propre"
        );
    }

    #[test]
    fn body_vide_utilise_backoff() {
        let (decision, kind) = classify_429(None, "", 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(6)));
        assert_eq!(kind, LimitKind::Unknown);
    }

    #[test]
    fn header_prioritaire_sur_body() {
        let body = r#"{"detail":"requests per day exceeded."}"#;
        let (decision, kind) = classify_429(Some("3"), body, 1);
        assert_eq!(decision, RetryDecision::RetryAfter(Duration::from_secs(3)));
        assert_eq!(kind, LimitKind::HeaderRetryAfter(3));
    }

    #[test]
    fn extract_detail_extrait_le_message_albert() {
        let body = r#"{"detail":"10 requests per minute exceeded (remaining: 0)."}"#;
        assert_eq!(
            extract_detail(body).as_deref(),
            Some("10 requests per minute exceeded (remaining: 0).")
        );
    }

    #[test]
    fn extract_detail_renvoie_none_sur_json_invalide() {
        assert_eq!(extract_detail("pas du json"), None);
        assert_eq!(extract_detail(""), None);
        assert_eq!(extract_detail(r#"{"autre":"champ"}"#), None);
    }

    #[test]
    fn limit_kind_display_lisible() {
        assert_eq!(LimitKind::PerMinute(Resource::Requests).to_string(), "RPM");
        assert_eq!(LimitKind::PerMinute(Resource::Tokens).to_string(), "TPM");
        assert_eq!(
            LimitKind::PerMinute(Resource::Unspecified).to_string(),
            "R/TPM"
        );
        assert_eq!(LimitKind::PerDay(Resource::Tokens).to_string(), "TPD");
        assert_eq!(LimitKind::HeaderRetryAfter(8).to_string(), "Retry-After=8s");
        assert_eq!(LimitKind::Unknown.to_string(), "indéterminé");
    }
}
