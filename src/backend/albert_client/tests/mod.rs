//! Tests du backend Albert, répartis par sujet.
//!
//! - [`messages`] : adaptations de messages exigées par Albert (identifiants
//!   raccourcis, repli des `system`, pontage des tours d'outil) ;
//! - [`outils`] : normalisation du couple `tools` / `tool_choice`, vérifiée sur
//!   le corps réellement envoyé ;
//! - [`reprise_fenetres`] : reprise du chargement des fenêtres de contexte quand
//!   Albert est indisponible au démarrage, face à un serveur de mock.
//!
//! Les tests de la table des fenêtres de contexte vivent dans
//! [`super::fenetres_contexte`], ceux du log d'usage dans [`super::context_log`].

mod messages;
mod outils;
mod reprise_fenetres;

use super::*;
use crate::models::openai::{Message, MessageContent};
use serde_json::Map;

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
        albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
        albert_api_key: "test_key".to_string(),
        retry_enabled: true,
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
        tpm_limites: std::collections::HashMap::new(),
        tpm_auto: false,
        proxy_nom: String::new(),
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

/// Le compte rend une limite par routeur et par type, `value` nul quand la
/// limite ne s'applique pas. Seuls les plafonds TPM réels nous intéressent.
#[test]
fn les_plafonds_tpm_du_compte_sont_dedupliques() {
    let corps = r#"{
        "object": "userInfo",
        "limits": [
            {"router_id": 337, "type": "rpm", "value": 50},
            {"router_id": 337, "type": "tpm", "value": 246000},
            {"router_id": 339, "type": "tpm", "value": 246000},
            {"router_id": 342, "type": "tpm", "value": null},
            {"router_id": 420, "type": "tpm", "value": 128000}
        ]
    }"#;

    assert_eq!(tpm_declares(corps).unwrap(), vec![128000, 246000]);
}

#[test]
fn un_corps_illisible_ne_donne_pas_de_plafond() {
    assert!(tpm_declares("pas du json").is_err());
}

/// Le compte n'associe pas ses plafonds aux modèles. Une valeur unique
/// s'applique donc à tous, plusieurs ne s'appliquent à aucun.
#[test]
fn le_plafond_ne_s_applique_que_s_il_est_unique() {
    assert_eq!(plafond_unique(&[246000]), Some(246000));
    assert_eq!(plafond_unique(&[]), None);
    assert_eq!(plafond_unique(&[128000, 246000]), None);
}
