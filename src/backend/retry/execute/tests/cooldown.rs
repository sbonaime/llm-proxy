//! L'abandon sur quota journalier, le cooldown qu'il arme et le chemin sans
//! résilience.

use super::super::*;
use super::*;
use crate::backend::retry::classify::{LimitKind, Resource};
use crate::backend::sante::SanteBackend;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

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
    // Un seul appel : abandon immédiat, pas de retry
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    // Le cooldown doit être armé (TPD reset au prochain minuit UTC) et sur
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
