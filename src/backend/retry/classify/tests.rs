//! Tests de [`super`].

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

/// Les quatre textes d'Albert 0.9.1, sans chiffre ni pluriel.
#[test]
fn les_textes_d_albert_0_9_1_sont_reconnus() {
    let cas = [
        (
            "Token limit per minute exceeded.",
            LimitKind::PerMinute(Resource::Tokens),
        ),
        (
            "Token limit per day exceeded.",
            LimitKind::PerDay(Resource::Tokens),
        ),
        (
            "Request limit per minute exceeded.",
            LimitKind::PerMinute(Resource::Requests),
        ),
        (
            "Request limit per day exceeded.",
            LimitKind::PerDay(Resource::Requests),
        ),
    ];
    for (detail, attendu) in cas {
        let body = format!(r#"{{"detail":"{}"}}"#, detail);
        let (_, kind) = classify_429(None, &body, 1);
        assert_eq!(kind, attendu, "{}", detail);
    }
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

/// L'étiquette des compteurs ne doit pas embarquer la valeur du `Retry-After` :
/// une durée variable multiplierait les clés d'une table censée rester bornée.
#[test]
fn l_etiquette_de_limite_reste_bornee() {
    assert_eq!(LimitKind::HeaderRetryAfter(30).etiquette(), "Retry-After");
    assert_eq!(LimitKind::HeaderRetryAfter(300).etiquette(), "Retry-After");
    assert_eq!(LimitKind::PerMinute(Resource::Tokens).etiquette(), "TPM");
    assert_eq!(LimitKind::PerDay(Resource::Requests).etiquette(), "RPD");
    assert_eq!(LimitKind::Unknown.etiquette(), "indéterminé");
}

// ===============================================================
//  Pannes amont (502 / 503)
// ===============================================================

/// Seuls les statuts qui prouvent que le frontal n'a rien pu obtenir de son
/// backend sont repris. Le 504 en est écarté : le backend a pu traiter la
/// requête, la renvoyer la ferait générer -- et facturer -- deux fois.
#[test]
fn seuls_502_et_503_sont_des_pannes_reprisables() {
    assert!(est_panne_amont(502));
    assert!(est_panne_amont(503));

    assert!(!est_panne_amont(504));
    assert!(!est_panne_amont(500));
    assert!(!est_panne_amont(429));
    assert!(!est_panne_amont(400));
    assert!(!est_panne_amont(200));
}

#[test]
fn seul_le_503_too_busy_est_une_saturation() {
    let sature = r#"{"detail":"Model is too busy, please try again later."}"#;
    assert!(est_saturation(503, sature));
    assert!(!est_saturation(502, sature));
    assert!(!est_saturation(
        503,
        r#"{"detail":"Model is temporarily unavailable."}"#
    ));
}

#[test]
fn la_saturation_suit_le_delai_d_albert() {
    let delais = |retry_after| -> Vec<u64> {
        (1..=6)
            .map(|n| delai_saturation(n, retry_after, Duration::from_secs(60)).as_secs())
            .collect()
    };
    assert_eq!(delais(Some("2")), [2, 6, 12, 24, 48, 60]);
    assert_eq!(delais(Some("20")), [20, 20, 20, 24, 48, 60]);
    // Bornes : jamais zéro, jamais des heures.
    assert_eq!(delais(Some("0"))[0], 1);
    assert_eq!(delais(Some("86400"))[0], MAX_RETRY_AFTER_SECONDS);
    // Sans délai lisible, les marches habituelles.
    assert_eq!(delais(None), [6, 12, 24, 48, 60, 60]);
}

/// Les quatre premières attentes reprennent les marches du 429.
#[test]
fn les_premieres_attentes_suivent_le_backoff() {
    let palier = Duration::from_secs(60);
    assert_eq!(delai_panne_amont(1, palier), Duration::from_secs(6));
    assert_eq!(delai_panne_amont(2, palier), Duration::from_secs(12));
    assert_eq!(delai_panne_amont(3, palier), Duration::from_secs(24));
    assert_eq!(delai_panne_amont(4, palier), Duration::from_secs(48));
}

/// Passé les marches, l'attente se stabilise : la boucle ne s'arrête pas, donc
/// le délai ne doit plus croître.
#[test]
fn au_dela_des_marches_l_attente_reste_au_palier() {
    let palier = Duration::from_secs(60);
    assert_eq!(delai_panne_amont(5, palier), palier);
    assert_eq!(delai_panne_amont(6, palier), palier);
    assert_eq!(delai_panne_amont(1_000, palier), palier);
}

/// Le palier est réglable et c'est bien sa valeur qui est servie.
#[test]
fn le_palier_est_celui_qu_on_lui_donne() {
    let palier = Duration::from_secs(10);
    assert_eq!(delai_panne_amont(5, palier), Duration::from_secs(10));
}
