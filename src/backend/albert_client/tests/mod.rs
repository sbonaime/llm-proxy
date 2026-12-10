//! Tests du backend Albert, répartis par sujet.
//!
//! - [`messages`] : adaptations de messages exigées par Albert (identifiants
//!   raccourcis, repli des `system`, pontage des tours d'outil) ;
//! - [`comptes_d_usage`] : le compte d'entrée que prend le régulateur ;
//! - [`empreinte`] : le cumul énergie et carbone lu dans `impacts` ou `carbon` ;
//! - [`outils`] : normalisation du couple `tools` / `tool_choice`, vérifiée sur
//!   le corps réellement envoyé ;
//! - [`max_tokens`] : bornage de la sortie demandée à Albert ;
//! - [`effort`] : relance sur un `reasoning_effort` refusé par le modèle ;
//! - [`reprise_fenetres`] : reprise du chargement des fenêtres de contexte quand
//!   Albert est indisponible au démarrage, face à un serveur de mock.
//!
//! Les tests de la table des fenêtres de contexte vivent dans
//! [`super::fenetres_contexte`], ceux du log d'usage dans [`super::context_log`].

mod comptes_d_usage;
mod depassement_du_quota;
mod effort;
mod empreinte;
mod max_tokens;
mod messages;
mod nom_canonique;
mod outils;
mod reprise_fenetres;
mod retenue_spreader;

use super::*;
use crate::models::openai::{ChatCompletionRequest, Message, MessageContent};
use serde_json::Map;

/// Monte un serveur de mock qui répond une complétion vide, envoie `requete`
/// et renvoie le corps JSON effectivement transmis à Albert.
pub(in crate::backend::albert_client) async fn corps_transmis(
    requete: ChatCompletionRequest,
) -> serde_json::Value {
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

/// Config de test pointant vers l'URL donnée, mock ou adresse morte.
pub(in crate::backend::albert_client) fn config_vers(url_albert: &str) -> Config {
    Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        proxy_api_key: None,
        albert_api_url: url_albert.to_string(),
        albert_api_key: "test_key".to_string(),
        retry_enabled: false,
        retry_panne_intervalle_secs: 60,
        passthrough_enabled: false,
        anthropic_api_url: "https://api.anthropic.com".to_string(),
        anthropic_api_key: None,
        passthrough_prefix: "claude".to_string(),
        anthropic_version: "2023-06-01".to_string(),
        paliers: crate::paliers::PaliersRepli::from_env(),
        albert_timeout_secs: 300,
        status_enabled: false,
        anthropic_modeles_prefixe: true,
        alias_modeles: std::collections::HashMap::new(),
        stream_enabled: true,
        albert_rpm: std::collections::HashMap::new(),
        spreader_enabled: false,
        spreader_message: false,
        spreader_lissage: 0,
        tpm_remise_cache: 80,
        proxy_nom: String::new(),
        max_tokens_plafond: 16_384,
        etat_persistant: false,
        retrait_tool_calls_vides: false,
        tool_call_id_rewrite: false,
        tool_user_bridge: false,
        correction_appels_texte: true,
        refus_dans_fenetre: false,
    }
}

#[tokio::test]
#[ignore] // Test d'intégration, nécessite ALBERT_API_KEY
async fn test_real_request_to_albert() {
    dotenvy::dotenv().ok();

    // Ce test peut panic car il nécessite ALBERT_API_KEY
    let config = Config::from_env().expect("Config invalide");
    let backend = AlbertBackend::new(config).expect("Impossible de créer le backend");

    let request = ChatCompletionRequest {
        model: "openweight-code".to_string(),
        messages: vec![Message {
            role: "user".to_string(),
            content: Some(MessageContent::Text("Dis bonjour".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: None,
            reasoning_content: None,
        }],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens: Some(50),
        stream: Some(false),
        extra: Map::new(),
    };

    let response = backend
        .send_request(request, "test/1.0")
        .await
        .expect("Erreur lors de la requête");

    assert!(!response.id.is_empty());
    assert_eq!(response.model, "openweight-code");
    assert!(!response.choices.is_empty());
    assert!(response.choices[0].message.content.is_some());
}

#[test]
fn test_backend_creation() {
    // Test que le backend se crée correctement avec une config valide
    let config = Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        proxy_api_key: None,
        albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
        albert_api_key: "test_key".to_string(),
        retry_enabled: true,
        retry_panne_intervalle_secs: 60,
        passthrough_enabled: false,
        anthropic_api_url: "https://api.anthropic.com".to_string(),
        anthropic_api_key: None,
        passthrough_prefix: "claude".to_string(),
        anthropic_version: "2023-06-01".to_string(),
        paliers: crate::paliers::PaliersRepli::from_env(),
        albert_timeout_secs: 300,
        status_enabled: false,
        anthropic_modeles_prefixe: true,
        alias_modeles: std::collections::HashMap::new(),
        stream_enabled: true,
        albert_rpm: std::collections::HashMap::new(),
        spreader_enabled: false,
        spreader_message: false,
        spreader_lissage: 0,
        tpm_remise_cache: 80,
        proxy_nom: String::new(),
        max_tokens_plafond: 16_384,
        etat_persistant: false,
        retrait_tool_calls_vides: false,
        tool_call_id_rewrite: false,
        tool_user_bridge: false,
        correction_appels_texte: true,
        refus_dans_fenetre: false,
    };

    let backend = AlbertBackend::new(config);
    assert!(backend.is_ok());
}

/// Construit un message de test avec un rôle et un contenu texte donnés.
pub(super) fn msg(role: &str) -> Message {
    Message {
        role: role.to_string(),
        content: Some(MessageContent::Text("x".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

pub(super) fn roles(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|m| m.role.as_str()).collect()
}

/// Construit un message OpenAI de rôle et contenu textuel donnés.
pub(super) fn msg_txt(role: &str, texte: &str) -> Message {
    Message {
        role: role.to_string(),
        content: Some(MessageContent::Text(texte.to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Lit le contenu textuel d'un message (panique si absent ou multimodal).
pub(super) fn texte(msg: &Message) -> &str {
    match &msg.content {
        Some(MessageContent::Text(t)) => t.as_str(),
        _ => panic!("contenu texte attendu"),
    }
}
