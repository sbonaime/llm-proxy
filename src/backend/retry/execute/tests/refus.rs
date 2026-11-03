//! Les 429 que la reprise absorbe et celui qui l'épuise.

use super::super::*;
use super::*;
use crate::backend::retry::classify::MAX_RETRIES;
use crate::backend::sante::SanteBackend;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn execute_with_retry_success_first_try() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| false,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
}

#[tokio::test(start_paused = true)]
async fn execute_with_retry_retry_then_success() {
    let server = MockServer::start().await;
    // 1ère réponse : 429, 2e : 200
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"10 requests per minute exceeded (remaining: 0)."})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| false,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

/// Le backoff double à l'aveugle, la fenêtre de quota sait quand la place se
/// libère. Repartir avant sa réouverture ne ramène qu'un autre 429 : la reprise
/// doit dormir la plus longue des deux durées.
#[tokio::test(start_paused = true)]
async fn la_reprise_dort_le_maximum_du_backoff_et_de_la_fenetre() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"10 requests per minute exceeded (remaining: 0)."})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let depart = tokio::time::Instant::now();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| false,
            attente: &|| Some(std::time::Duration::from_secs(45)),
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_ok());
    assert!(
        depart.elapsed() >= std::time::Duration::from_secs(45),
        "la fenêtre commande, reçu {:?}",
        depart.elapsed()
    );
}

/// Un 429 absorbé par la reprise doit quand même rendre son corps : c'est la
/// seule source qui nomme le plafond RPM du modèle. Sans ça, la reprise
/// réussissait et le plafond n'était jamais appris.
#[tokio::test(start_paused = true)]
async fn le_corps_du_429_est_rendu_meme_quand_la_reprise_reussit() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"50 requests per minute exceeded (remaining: 0)."})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let corps_vus = std::sync::Mutex::new(Vec::<String>::new());
    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|corps| {
                corps_vus.lock().unwrap().push(corps.to_string());
                false
            },
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_ok(), "la reprise devait aboutir");
    let vus = corps_vus.lock().unwrap();
    assert_eq!(vus.len(), 1, "un seul refus, donc un seul corps");
    assert!(
        vus[0].contains("50 requests per minute exceeded"),
        "corps rendu : {}",
        vus[0]
    );
}

#[tokio::test(start_paused = true)]
async fn execute_with_retry_exhausted() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"10 requests per minute exceeded (remaining: 0)."})),
        )
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| false,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_err());
    // 1 appel initial + MAX_RETRIES tentatives = MAX_RETRIES+1 appels
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        (MAX_RETRIES + 1) as usize
    );
}

/// Chaque renvoi après un 429 redate la place, l'abandon final non : Albert
/// compte la reprise à son départ.
#[tokio::test(start_paused = true)]
async fn chaque_renvoi_apres_un_429_est_signale() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"Request limit per minute exceeded."})),
        )
        .mount(&server)
        .await;

    let renvois = std::sync::atomic::AtomicU32::new(0);
    let renvoyer = || {
        renvois.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    };
    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| false,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &renvoyer,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_err());
    assert_eq!(
        renvois.load(std::sync::atomic::Ordering::Relaxed),
        MAX_RETRIES
    );
}
