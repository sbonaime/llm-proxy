//! # LLM Proxy - Point d'entrée principal
//!
//! Ce module contient le serveur HTTP principal du proxy LLM.
//! Il expose l'endpoint `/v1/chat/completions` compatible OpenAI et applique
//! automatiquement les intercepteurs de correction sur les réponses des backends.

mod backend;
mod config;
mod interceptors;
mod models;
mod streaming;
mod utils;

use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use backend::albert_client::AlbertBackend;
use config::Config;
use interceptors::{
    tool_call_fixer::ToolCallFixerInterceptor,
    tool_call_sanitizer::ToolCallSanitizerInterceptor,
    traits::InterceptorPipeline,
};
use models::openai::ChatCompletionRequest;
use std::sync::Arc;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

/// État partagé de l'application contenant le backend et le pipeline d'intercepteurs
#[derive(Clone)]
struct AppState {
    backend: AlbertBackend,
    pipeline: Arc<InterceptorPipeline>,
}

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

    let state = AppState { backend, pipeline };

    let app = Router::new()
        .route("/v1/chat/completions", post(chat_completions_handler))
        .with_state(state);

    let addr = format!("{}:{}", config.proxy_host, config.proxy_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    info!("🚀 Serveur démarré sur http://{}", addr);
    info!("   Route disponible: POST /v1/chat/completions");

    axum::serve(listener, app).await?;

    Ok(())
}

/// Handler pour l'endpoint `/v1/chat/completions`
///
/// Ce handler :
/// 1. Reçoit une requête compatible OpenAI (avec ou sans streaming)
/// 2. Force `stream=false` vers le backend pour obtenir une réponse complète
/// 3. Applique le pipeline d'intercepteurs pour corriger les tool calls XML
/// 4. Si streaming demandé, convertit la réponse en format SSE
/// 5. Sinon, retourne la réponse JSON corrigée
async fn chat_completions_handler(
    State(state): State<AppState>,
    Json(mut request): Json<ChatCompletionRequest>,
) -> Result<Response, AppError> {
    let is_streaming = request.stream.unwrap_or(false);

    info!(
        "📥 Requête reçue: model={}, messages={}, stream={}",
        request.model,
        request.messages.len(),
        is_streaming
    );

    // Forcer stream=false vers le backend pour obtenir une réponse complète
    request.stream = Some(false);

    let response = state.backend.send_request(request).await?;

    info!("📤 Réponse reçue du backend");

    let corrected_response = state.pipeline.apply(response)?;

    if is_streaming {
        info!("🌊 Conversion en format SSE");
        let sse_data = streaming::convert_to_sse(corrected_response)?;
        
        // Retourner une réponse SSE
        let response = axum::response::Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .header(header::CONNECTION, "keep-alive")
            .body(axum::body::Body::from(sse_data))
            .map_err(|e| anyhow::anyhow!("Erreur création réponse SSE: {}", e))?;
        
        info!("✅ Réponse SSE envoyée au client");
        Ok(response)
    } else {
        info!("✅ Réponse JSON envoyée au client");
        Ok(Json(corrected_response).into_response())
    }
}

/// Wrapper pour les erreurs de l'application permettant la conversion en réponse HTTP
struct AppError(anyhow::Error);

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // `{:#}` (Display alterné d'anyhow) imprime toute la chaîne de causes,
        // séparée par " : ", au lieu du seul contexte de tête. Indispensable
        // pour diagnostiquer une panne réseau : sans ça, on ne voit que
        // "Erreur lors de l'envoi de la requête vers Albert" et jamais la
        // vraie cause sous-jacente (erreur reqwest : TLS, proxy, connexion
        // refusée, timeout...). On l'applique au log ET à la réponse renvoyée
        // au client pour aider au diagnostic des deux côtés.
        error!("❌ Erreur: {:#}", self.0);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Erreur interne: {:#}", self.0),
        )
            .into_response()
    }
}

impl<E> From<E> for AppError
where
    E: Into<anyhow::Error>,
{
    fn from(err: E) -> Self {
        Self(err.into())
    }
}
