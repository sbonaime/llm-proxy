//! Relance sur un `reasoning_effort` refusé, face à un mock qui répond comme
//! le vLLM d'`openweight-large` : 400 sur `none`, 200 sur `low`.

use super::super::AlbertBackend;
use super::{config_vers, msg_txt};
use crate::models::openai::ChatCompletionRequest;
use serde_json::{json, Map, Value};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Monte le mock et rend le backend qui le vise.
async fn backend_face_a_vllm() -> (MockServer, AlbertBackend) {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({ "reasoning_effort": "none" })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "detail": {"error": {"message": "1 validation error:\n {'type': 'literal_error', \
                'loc': ('body', 'reasoning_effort'), \
                'msg': \"Input should be 'low', 'medium' or 'high'\", 'input': 'none'}"}}
        })))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "cmpl-test",
            "object": "chat.completion",
            "created": 0,
            "model": "openweight-large",
            "choices": [],
        })))
        .mount(&server)
        .await;

    let backend = AlbertBackend::new(config_vers(&crate::utils::joindre_url(&server.uri(), "v1")))
        .expect("Impossible de créer le backend");
    (server, backend)
}

/// Requête d'un tour utilisateur qui coupe le raisonnement.
fn requete_sans_raisonnement() -> ChatCompletionRequest {
    let mut extra = Map::new();
    extra.insert("reasoning_effort".to_string(), Value::from("none"));
    ChatCompletionRequest {
        model: "openweight-large".to_string(),
        messages: vec![msg_txt("user", "salut")],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens: None,
        stream: Some(false),
        extra,
    }
}

/// Efforts envoyés à Albert, dans l'ordre des appels. Les `GET /v1/models`
/// du chargement des fenêtres sont écartés.
async fn efforts_recus(server: &MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .expect("Le mock doit enregistrer les requêtes")
        .iter()
        .filter(|requete| requete.url.path() == "/v1/chat/completions")
        .map(|requete| {
            let corps: Value = serde_json::from_slice(&requete.body).expect("Corps JSON attendu");
            corps["reasoning_effort"].clone()
        })
        .collect()
}

/// Le premier appel échoue puis repart en `low` ; le suivant part
/// directement en `low`.
#[tokio::test]
async fn un_effort_refuse_est_relance_puis_retenu() {
    let (server, backend) = backend_face_a_vllm().await;

    backend
        .send_request(requete_sans_raisonnement(), "test/1.0")
        .await
        .expect("La relance en low doit aboutir");
    backend
        .send_request(requete_sans_raisonnement(), "test/1.0")
        .await
        .expect("Le deuxième appel doit aboutir du premier coup");

    assert_eq!(efforts_recus(&server).await, ["none", "low", "low"]);
}
