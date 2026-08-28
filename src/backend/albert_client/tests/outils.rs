//! Normalisation du couple `tools` / `tool_choice`, vérifiée sur le corps
//! réellement envoyé à Albert.

use super::super::*;
use super::msg_txt;
use crate::models::openai::{ChatCompletionRequest, FunctionDefinition, Tool, ToolChoice};
use serde_json::Map;

/// Construit une config de test pointant vers un serveur de mock.
fn config_vers(url_albert: &str) -> Config {
    Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        proxy_api_key: None,
        albert_api_url: url_albert.to_string(),
        albert_api_key: "test_key".to_string(),
        retry_enabled: false,
        passthrough_enabled: false,
        anthropic_api_url: "https://api.anthropic.com".to_string(),
        anthropic_api_key: None,
        passthrough_prefix: "claude".to_string(),
        anthropic_version: "2023-06-01".to_string(),
        paliers: crate::paliers::PaliersRepli::from_env(),
        albert_timeout_secs: 300,
        status_enabled: false,
        anthropic_modeles_prefixe: true,
        stream_enabled: true,
        tpm_auto: false,
        proxy_nom: String::new(),
    }
}

/// Requête minimale d'un tour utilisateur, avec les outils fournis.
fn requete_avec_outils(
    tools: Option<Vec<Tool>>,
    tool_choice: Option<ToolChoice>,
) -> ChatCompletionRequest {
    ChatCompletionRequest {
        model: "openweight-small".to_string(),
        messages: vec![msg_txt("user", "salut")],
        tools,
        tool_choice,
        temperature: None,
        max_tokens: Some(50),
        stream: Some(false),
        extra: Map::new(),
    }
}

/// Un outil quelconque, pour vérifier qu'une liste non vide passe intacte.
fn outil_bidon() -> Tool {
    Tool {
        tool_type: "function".to_string(),
        function: FunctionDefinition {
            name: "lire_fichier".to_string(),
            description: "Lit un fichier".to_string(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        },
    }
}

/// Monte un serveur de mock qui répond une complétion vide, envoie `requete`
/// et renvoie le corps JSON effectivement transmis à Albert.
async fn corps_transmis(requete: ChatCompletionRequest) -> serde_json::Value {
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::path("/v1/chat/completions"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "cmpl-test",
                "object": "chat.completion",
                "created": 0,
                "model": "openweight-small",
                "choices": [],
            })),
        )
        .mount(&server)
        .await;

    let backend = AlbertBackend::new(config_vers(&crate::utils::joindre_url(&server.uri(), "v1")))
        .expect("Impossible de créer le backend");
    backend
        .send_request(requete, "test/1.0")
        .await
        .expect("La requête vers le mock doit aboutir");

    let recues = server
        .received_requests()
        .await
        .expect("Le mock doit avoir enregistré la requête");
    assert_eq!(recues.len(), 1);
    serde_json::from_slice(&recues[0].body).expect("Le corps transmis doit être du JSON valide")
}

/// Régression du 400 "`tools` must not be an empty array" : Claude Code envoie
/// `tools: []` sur ses requêtes auxiliaires, Albert refuse la requête entière.
/// Le champ doit être omis avant l'envoi.
#[tokio::test]
async fn send_request_omet_le_tableau_tools_vide() {
    let corps = corps_transmis(requete_avec_outils(
        Some(vec![]),
        Some(ToolChoice::String("none".to_string())),
    ))
    .await;

    assert!(
        corps.get("tools").is_none(),
        "`tools` vide doit être omis, corps transmis : {}",
        corps
    );
    assert!(
        corps.get("tool_choice").is_none(),
        "`tool_choice` doit partir avec `tools`, corps transmis : {}",
        corps
    );
}

/// Le cas nominal ne doit pas être affecté : une liste d'outils non vide part
/// telle quelle, `tool_choice` compris.
#[tokio::test]
async fn send_request_conserve_les_outils_non_vides() {
    let corps = corps_transmis(requete_avec_outils(
        Some(vec![outil_bidon()]),
        Some(ToolChoice::String("auto".to_string())),
    ))
    .await;

    assert_eq!(
        corps["tools"].as_array().map(|outils| outils.len()),
        Some(1),
        "les outils doivent être transmis, corps : {}",
        corps
    );
    assert_eq!(corps["tool_choice"], "auto");
}

/// Régression du "Claude Code ne fait rien" : sans `tool_choice`, les modèles
/// répondent par du texte au lieu d'appeler l'outil, et Claude Code reçoit un
/// tour sans action. Quatre des cinq modèles de conversation d'Albert sont
/// touchés, même sur une consigne impérative triviale. Le proxy doit donc
/// expliciter le défaut OpenAI `"auto"` dès qu'il transmet des outils.
#[tokio::test]
async fn send_request_force_tool_choice_auto_si_absent() {
    let corps = corps_transmis(requete_avec_outils(Some(vec![outil_bidon()]), None)).await;

    assert_eq!(
        corps["tool_choice"], "auto",
        "`tool_choice` doit valoir \"auto\", corps transmis : {}",
        corps
    );
}

/// La stratégie choisie par le client prime : le proxy ne la remplace jamais
/// par `"auto"`.
#[tokio::test]
async fn send_request_respecte_le_tool_choice_du_client() {
    let corps = corps_transmis(requete_avec_outils(
        Some(vec![outil_bidon()]),
        Some(ToolChoice::String("required".to_string())),
    ))
    .await;

    assert_eq!(corps["tool_choice"], "required");
}

/// Sans outils du tout, rien n'est ajouté : une requête de conversation simple
/// ne doit pas se voir greffer un `tool_choice` sans objet.
#[tokio::test]
async fn send_request_sans_outils_n_ajoute_pas_de_tool_choice() {
    let corps = corps_transmis(requete_avec_outils(None, None)).await;

    assert!(corps.get("tools").is_none());
    assert!(
        corps.get("tool_choice").is_none(),
        "aucun `tool_choice` sans outils, corps transmis : {}",
        corps
    );
}

/// Symétrique du tableau vide : un `tool_choice` transmis sans `tools` fait
/// répondre à Albert "When using `tool_choice`, `tools` must be set" et rejeter
/// la requête en 400. Le champ resté seul doit donc disparaître.
#[tokio::test]
async fn send_request_retire_le_tool_choice_orphelin() {
    let corps = corps_transmis(requete_avec_outils(
        None,
        Some(ToolChoice::String("auto".to_string())),
    ))
    .await;

    assert!(
        corps.get("tool_choice").is_none(),
        "`tool_choice` orphelin doit être retiré, corps transmis : {}",
        corps
    );
}

/// Réponse d'un tour, avec les appels d'outils fournis.
fn reponse_avec(
    tool_calls: Option<Vec<crate::models::openai::ToolCall>>,
) -> ChatCompletionResponse {
    let mut message = msg_txt("assistant", "x");
    message.tool_calls = tool_calls;
    ChatCompletionResponse {
        id: "id".to_string(),
        object: "chat.completion".to_string(),
        created: 0,
        model: "openweight-code".to_string(),
        choices: vec![crate::models::openai::Choice {
            index: 0,
            message,
            finish_reason: Some("tool_calls".to_string()),
            logprobs: None,
        }],
        usage: None,
        system_fingerprint: None,
        service_tier: None,
    }
}

fn appel_outil() -> crate::models::openai::ToolCall {
    crate::models::openai::ToolCall {
        id: "abc123def".to_string(),
        tool_type: "function".to_string(),
        function: crate::models::openai::FunctionCall {
            name: "lire".to_string(),
            arguments: "{}".to_string(),
        },
    }
}

/// La pastille "outils" de la page d'état vient de ce compteur. Un tableau vide
/// ne doit pas la faire apparaître : Albert renvoie parfois `tool_calls: []` sur
/// une réponse purement textuelle, et le modèle passerait pour avoir appelé un
/// outil qu'il n'a jamais appelé.
#[test]
fn seuls_les_vrais_appels_d_outils_sont_comptes() {
    let backend = AlbertBackend::new(config_vers("http://127.0.0.1:1/v1")).expect("backend");

    backend.compter_outils("openweight-code", &reponse_avec(None));
    backend.compter_outils("openweight-code", &reponse_avec(Some(Vec::new())));
    assert!(
        backend.metriques().instantane().modeles.is_empty(),
        "ni l'absence de champ ni un tableau vide ne comptent pour un appel"
    );

    backend.compter_outils("openweight-code", &reponse_avec(Some(vec![appel_outil()])));
    let modeles = backend.metriques().instantane().modeles;
    assert_eq!(modeles.len(), 1);
    assert_eq!(modeles[0].modele, "openweight-code");
    assert_eq!(modeles[0].reponses_outils, 1);
}
