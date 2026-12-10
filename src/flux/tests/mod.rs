//! Relais de bout en bout, d'un flux SSE d'Albert jusqu'aux octets envoyés au
//! client.
//!
//! Les tests unitaires des pièces vivent dans leurs modules respectifs
//! ([`super::amont`], [`super::portillon`], [`super::accumulateur`], les deux
//! émetteurs). Ceux-ci vérifient leur assemblage, en particulier ce qu'aucun
//! d'eux ne peut vérifier seul : qu'un appel d'outil écrit dans le texte par
//! Albert n'atteint jamais le client en clair.

mod relais;
mod retenue;

use super::{
    anthropic::EmetteurAnthropic, openai::EmetteurOpenAi, relayer, Contexte, Emetteur, Evenement,
};
use crate::backend::albert_client::AlbertBackend;
use crate::config::Config;
use crate::interceptors::{
    tool_call_args_repair::ToolCallArgsRepairInterceptor,
    tool_call_fixer::ToolCallFixerInterceptor, tool_call_sanitizer::ToolCallSanitizerInterceptor,
    traits::InterceptorPipeline,
};
use crate::models::openai::{ChatCompletionRequest, Message, MessageContent};
use serde_json::Map;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Construit un événement SSE portant un delta, tel qu'Albert les envoie.
fn evenement(delta: serde_json::Value) -> String {
    let chunk = serde_json::json!({
        "id": "chatcmpl-1",
        "object": "chat.completion.chunk",
        "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B",
        "choices": [{"index": 0, "delta": delta, "finish_reason": null}]
    });
    format!("data: {}\n\n", chunk)
}

/// Les deux derniers événements d'un flux Albert : le motif d'arrêt, puis
/// l'usage dans un chunk sans choix, puis le marqueur de fin.
fn cloture(finish_reason: &str) -> String {
    let arret = serde_json::json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B",
        "choices": [{"index": 0, "delta": {"content": ""}, "finish_reason": finish_reason}]
    });
    let usage = serde_json::json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B", "choices": [],
        "usage": {"prompt_tokens": 7, "completion_tokens": 4, "total_tokens": 11}
    });
    format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", arret, usage)
}

/// Sert le flux donné sur `/v1/chat/completions` et rend un backend qui vise ce
/// serveur.
async fn backend_servant(
    serveur: &MockServer,
    flux: String,
    albert_rpm: HashMap<String, u32>,
) -> AlbertBackend {
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(flux, "text/event-stream"))
        .mount(serveur)
        .await;

    let config = Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        proxy_api_key: None,
        albert_api_url: format!("{}/v1", serveur.uri()),
        albert_api_key: "cle_de_test".to_string(),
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
        albert_rpm,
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
    AlbertBackend::new(config).expect("backend de test")
}

/// Le pipeline réel du proxy, celui que `main` assemble.
fn pipeline() -> Arc<InterceptorPipeline> {
    Arc::new(
        InterceptorPipeline::new()
            .add(ToolCallFixerInterceptor::new())
            .add(ToolCallSanitizerInterceptor::new())
            .add(ToolCallArgsRepairInterceptor::new()),
    )
}

fn requete() -> ChatCompletionRequest {
    ChatCompletionRequest {
        model: "openweight-code".to_string(),
        messages: vec![Message {
            role: "user".to_string(),
            content: Some(MessageContent::Text("bonjour".to_string())),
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
        stream: Some(true),
        extra: Map::new(),
    }
}

/// Joue un flux Albert de bout en bout et rend les octets reçus par le client.
async fn relayer_flux(flux: String, anthropic: bool) -> String {
    let serveur = MockServer::start().await;
    let backend = backend_servant(&serveur, flux, HashMap::new()).await;
    relayer_sur(&backend, anthropic).await
}

/// Relaie une requête sur ce backend et rend les octets reçus par le client.
async fn relayer_sur(backend: &AlbertBackend, anthropic: bool) -> String {
    let (reponse_amont, place) = backend
        .send_request_stream(requete(), "test")
        .await
        .expect("Albert répond");

    let contexte = Contexte {
        backend: backend.clone(),
        pipeline: pipeline(),
        modele_demande: "openweight-code".to_string(),
        outils: vec!["lire_fichier".to_string()],
        client: "test/1.0".to_string(),
        debut: Instant::now(),
        place,
    };

    let reponse = if anthropic {
        relayer(
            reponse_amont,
            EmetteurAnthropic::nouveau(backend.metriques().clone()),
            contexte,
        )
    } else {
        relayer(reponse_amont, EmetteurOpenAi::default(), contexte)
    };

    let octets = axum::body::to_bytes(reponse.into_body(), usize::MAX)
        .await
        .expect("corps lisible");
    String::from_utf8(octets.to_vec()).expect("flux SSE en UTF-8")
}
