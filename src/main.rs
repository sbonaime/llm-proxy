//! # LLM Proxy - Point d'entrée principal
//!
//! Charge la configuration, construit le backend Albert, le pipeline de
//! correction des tool calls et le backend de passthrough Anthropic optionnel,
//! puis démarre le serveur HTTP. Toute la logique des endpoints vit dans le
//! module `http` :
//! - `/v1/chat/completions` (format OpenAI) ;
//! - `/v1/messages` (format Anthropic / Claude Code), avec passthrough optionnel ;
//! - `/v1/messages/count_tokens` ;
//! - `/v1/models` (découverte des modèles Albert).

mod anthropic_streaming;
mod backend;
mod config;
mod http;
mod interceptors;
mod models;
mod streaming;
mod translate;
mod utils;

use backend::albert_client::AlbertBackend;
use backend::anthropic_client::AnthropicBackend;
use config::Config;
use http::AppState;
use interceptors::{
    tool_call_fixer::ToolCallFixerInterceptor, tool_call_sanitizer::ToolCallSanitizerInterceptor,
    traits::InterceptorPipeline,
};
use std::sync::Arc;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Charge `.env` AVANT d'initialiser tracing_subscriber. EnvFilter lit
    // RUST_LOG depuis l'environnement à sa création ; si dotenvy est appelé
    // plus tard (par exemple depuis Config::from_env), `RUST_LOG=trace`
    // ou `debug` écrit dans `.env` arrive trop tard et le filtre reste
    // figé sur `info`. L'appel est volontairement redondant avec celui de
    // Config::from_env : dotenvy ne réécrit pas une variable déjà présente
    // et le coût d'une seconde lecture est négligeable.
    dotenvy::dotenv().ok();

    // Lit la variable RUST_LOG (trace, debug, info, warn, error) ; tombe sur
    // `info` par défaut si la variable est absente ou invalide. Sans cet
    // EnvFilter, le filtre par défaut de `tracing_subscriber::fmt()` est
    // figé à `info` et ignore RUST_LOG, ce qui empêche d'activer `debug`
    // ou `trace` à chaud via le `.env`.
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .with_thread_ids(false)
        .with_level(true)
        .init();

    info!(
        "🚀 llm-proxy v{} ({}, build {})",
        env!("CARGO_PKG_VERSION"),
        env!("GIT_SHA"),
        env!("BUILD_DATE"),
    );

    let config = Config::from_env()?;

    info!("✅ Configuration chargée avec succès");
    info!("   Proxy: {}:{}", config.proxy_host, config.proxy_port);
    info!("   Backend: {}", config.albert_api_url);

    let backend = AlbertBackend::new(config.clone())?;

    // Précharge les fenêtres de contexte des modèles (pour afficher le
    // pourcentage de contexte utilisé dans les logs). Non bloquant : en cas
    // d'échec, les logs omettent simplement le pourcentage.
    backend.warm_context_lengths().await;

    // Ordre du pipeline :
    //   1. ToolCallFixer convertit les tool_calls XML (parser proxy) en JSON.
    //   2. ToolCallSanitizer filtre les tool_calls natifs Albert dont le name
    //      est corrompu (parser greedy côté vLLM sur du markdown). Placé après
    //      le fixer pour aussi sanitiser ce que le fixer a pu générer.
    let pipeline = Arc::new(
        InterceptorPipeline::new()
            .add(ToolCallFixerInterceptor::new())
            .add(ToolCallSanitizerInterceptor::new()),
    );

    // Passthrough Anthropic optionnel : présent seulement si activé et si une
    // clé Anthropic est configurée. Sinon, tout /v1/messages passe par Albert.
    let passthrough = AnthropicBackend::new(&config)?;
    if passthrough.is_some() {
        info!(
            "↪  Passthrough Anthropic activé : modèles '{}*' relayés vers {}",
            config.passthrough_prefix, config.anthropic_api_url
        );
    }

    let state = AppState {
        backend,
        pipeline,
        passthrough,
        passthrough_prefix: config.passthrough_prefix.to_lowercase(),
        fallback_model: config.fallback_model.clone(),
    };

    let app = http::build_router(state);

    let addr = format!("{}:{}", config.proxy_host, config.proxy_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    info!("🚀 Serveur démarré sur http://{}", addr);
    info!("   Routes disponibles:");
    info!("     POST /v1/chat/completions   (format OpenAI)");
    info!("     POST /v1/messages           (format Anthropic / Claude Code)");
    info!("     POST /v1/messages/count_tokens  (estimation du nombre de tokens)");
    info!("     GET  /v1/models             (découverte des modèles Albert)");

    axum::serve(listener, app).await?;

    Ok(())
}
