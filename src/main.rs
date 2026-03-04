mod backend;
mod config;
mod interceptors;
mod models;
mod utils;

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use backend::albert_client::AlbertBackend;
use config::Config;
use interceptors::{tool_call_fixer::ToolCallFixerInterceptor, traits::InterceptorPipeline};
use models::openai::{ChatCompletionRequest, ChatCompletionResponse};
use std::sync::Arc;
use tracing::{error, info};
use tracing_subscriber;

#[derive(Clone)]
struct AppState {
    backend: AlbertBackend,
    pipeline: Arc<InterceptorPipeline>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_target(false)
        .with_thread_ids(false)
        .with_level(true)
        .init();

    let config = Config::from_env()?;

    info!("✅ Configuration chargée avec succès");
    info!("   Proxy: {}:{}", config.proxy_host, config.proxy_port);
    info!("   Backend: {}", config.albert_api_url);

    let backend = AlbertBackend::new(config.clone())?;

    let pipeline = Arc::new(
        InterceptorPipeline::new().add(ToolCallFixerInterceptor::new()),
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

async fn chat_completions_handler(
    State(state): State<AppState>,
    Json(request): Json<ChatCompletionRequest>,
) -> Result<Json<ChatCompletionResponse>, AppError> {
    info!(
        "📥 Requête reçue: model={}, messages={}",
        request.model,
        request.messages.len()
    );

    let response = state.backend.send_request(request).await?;

    info!("📤 Réponse reçue du backend");

    let corrected_response = state.pipeline.apply(response)?;

    info!("✅ Réponse traitée et envoyée au client");

    Ok(Json(corrected_response))
}

struct AppError(anyhow::Error);

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        error!("❌ Erreur: {}", self.0);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Erreur interne: {}", self.0),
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
