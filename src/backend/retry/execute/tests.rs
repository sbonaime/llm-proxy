//! Tests de la boucle d'envoi et de la gestion des 429.

use super::*;
use crate::backend::retry::classify::{LimitKind, Resource, MAX_RETRIES};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Modèle témoin des tests, et son voisin pour vérifier l'isolation des
/// cooldowns.
const MODELE: &str = "openweight-large";
const AUTRE_MODELE: &str = "DeepSeek-V4-Flash";

fn empty_body() -> Bytes {
    Bytes::from_static(b"{}")
}

fn url_for(server: &MockServer) -> String {
    format!("{}/v1/chat/completions", server.uri())
}

/// Fenêtre de quota libre : la reprise dort son backoff, sans rallonge.
fn sans_attente() -> Option<std::time::Duration> {
    None
}

/// Le registre d'un sluicer isolé : la reprise y inscrit son sommeil, personne
/// ne le relit ici.
fn retenir_de_test(prevue: std::time::Duration) -> crate::sluicer::GardeAttente {
    crate::sluicer::Sluicer::pour_test().retenir_reprise("test", prevue)
}

fn en_tetes() -> EnTetes<'static> {
    EnTetes {
        auth_token: "tok",
        user_agent: "test/1.0 llm-proxy/0.0.0",
    }
}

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
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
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
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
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
            sur_refus: &|_| {},
            attente: &|| Some(std::time::Duration::from_secs(45)),
            retenir: &retenir_de_test,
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
            sur_refus: &|corps| corps_vus.lock().unwrap().push(corps.to_string()),
            attente: &sans_attente,
            retenir: &retenir_de_test,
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
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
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

#[tokio::test]
async fn execute_with_retry_immediate_abandon_on_perday() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"500 requests per day exceeded (remaining: 0)."})),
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
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
        },
    )
    .await;

    assert!(result.is_err());
    // Un seul appel : abandon immédiat, pas de retry
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    // Le cooldown doit être armé (TPD reset au prochain minuit UTC), et sur
    // le seul modèle qui a reçu le 429.
    assert!(throttle.cooldown_remaining(MODELE).is_some());
    assert!(throttle.cooldown_remaining(AUTRE_MODELE).is_none());
}

#[tokio::test]
async fn execute_with_retry_cooldown_pre_flight_blocks() {
    let server = MockServer::start().await;
    // Aucun mock posé : si la requête atteint le serveur, elle échouera
    // mais on ne veut même pas qu'elle parte.

    let client = Client::new();
    let throttle = ThrottleState::new();
    // Arme le cooldown manuellement
    throttle.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
        },
    )
    .await;

    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(
        err.contains("cooldown"),
        "le message d'erreur doit mentionner cooldown, reçu: {}",
        err
    );
    // Aucune requête ne doit avoir atteint le serveur
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
}

/// Un cooldown armé sur un modèle ne doit pas refuser les requêtes vers un
/// autre : depuis le 27 juillet 2026, `DeepSeek-V4-Flash` n'a plus de limite
/// journalière alors que les autres modèles gardent la leur.
#[tokio::test]
async fn execute_with_retry_cooldown_ne_bloque_pas_un_autre_modele() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    // Le modèle de repli a épuisé son quota journalier.
    throttle.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: AUTRE_MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
        },
    )
    .await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn execute_simple_no_retry_on_429() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(429).set_body_string("nope"))
        .mount(&server)
        .await;

    let client = Client::new();
    let result = execute_simple(&client, &url_for(&server), en_tetes(), empty_body()).await;

    assert!(result.is_err());
    // Une seule tentative, pas de retry
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn execute_simple_success() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let result = execute_simple(&client, &url_for(&server), en_tetes(), empty_body()).await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
}
