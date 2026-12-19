//! Les pannes amont (502 / 503) : ce que la reprise absorbe et ce qu'elle
//! laisse remonter.

use super::super::*;
use super::*;
use crate::backend::sante::SanteBackend;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Le cas courant : Albert hoquette, la requête passe au bout de quelques
/// tentatives sans que le client voie l'échec.
#[tokio::test(start_paused = true)]
async fn une_panne_502_est_reprise_jusqu_a_ce_qu_albert_reponde() {
    let server = serveur_en_panne(3, 502).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn un_503_est_repris_comme_un_502() {
    let server = serveur_en_panne(2, 503).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

/// Vu le 2026-12-08 sur openweight-large.
#[tokio::test(start_paused = true)]
async fn un_modele_sature_est_repris_sans_compter_de_panne() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(503)
                .insert_header("Retry-After", "2")
                .set_body_string(r#"{"detail":"Model is too busy, please try again later."}"#),
        )
        .up_to_n_times(3)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();
    let delais = std::sync::Mutex::new(Vec::new());
    let retenir = |prevue: std::time::Duration| {
        delais.lock().expect("délais").push(prevue.as_secs());
        assert!(sante.instantane().is_empty(), "saturé n'est pas en panne");
        retenir_de_test(prevue)
    };
    let retenir_panne = |_| panic!("une saturation n'est pas une panne");

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            retenir: &retenir,
            retenir_panne: &retenir_panne,
            ..suivi_de_panne(&throttle, &metriques, &sante, PALIER_PANNE_TEST)
        },
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(*delais.lock().expect("délais"), vec![2, 6, 12]);
    assert!(sante.incidents().is_empty());
}

/// Un 504 dit que le backend a reçu la requête : la reprendre la ferait
/// générer puis facturer deux fois. Elle remonte donc telle quelle.
#[tokio::test(start_paused = true)]
async fn un_504_n_est_pas_repris() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(504).set_body_string("timeout"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_err());
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

/// Le cooldown est indexé par modèle parce qu'un quota l'est. Une panne
/// d'infrastructure ne l'est pas : l'armer ferait refuser localement, avec un
/// 429 mensonger, un modèle qui n'y est pour rien.
#[tokio::test(start_paused = true)]
async fn une_panne_n_arme_aucun_cooldown() {
    let server = serveur_en_panne(3, 502).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_ok());
    assert!(throttle.cooldown_remaining(MODELE).is_none());
    assert!(!throttle.was_recently_throttled(MODELE));
}

/// `RETRY_ENABLED=false` reste le coupe-circuit : une seule tentative.
#[tokio::test]
async fn execute_simple_ne_reprend_pas_une_panne() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<h1>502 Bad Gateway</h1>"))
        .mount(&server)
        .await;

    let client = Client::new();
    let result = execute_simple(&client, &url_for(&server), en_tetes(), empty_body()).await;

    assert!(result.is_err());
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}
