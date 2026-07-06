//! Endpoint `/v1/chat/completions` (format OpenAI natif).

use super::{reponse_sse, run_core, AppError, AppState};
use crate::models::openai::ChatCompletionRequest;
use crate::streaming;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use tracing::info;

/// Handler pour l'endpoint `/v1/chat/completions`
///
/// Ce handler :
/// 1. Reçoit une requête compatible OpenAI (avec ou sans streaming)
/// 2. Force `stream=false` vers le backend pour obtenir une réponse complète
/// 3. Applique le pipeline d'intercepteurs pour corriger les tool calls XML
/// 4. Si streaming demandé, convertit la réponse en format SSE
/// 5. Sinon, retourne la réponse JSON corrigée
pub(super) async fn chat_completions_handler(
    State(state): State<AppState>,
    Json(mut request): Json<ChatCompletionRequest>,
) -> Result<Response, AppError> {
    let is_streaming = request.stream.unwrap_or(false);

    info!(
        "📥 Requête OpenAI reçue: model={}, messages={}, stream={}",
        request.model,
        request.messages.len(),
        is_streaming
    );

    // Forcer stream=false vers le backend pour obtenir une réponse complète
    request.stream = Some(false);

    let corrected_response = run_core(&state, request).await?;

    if is_streaming {
        info!("🌊 Conversion en format SSE OpenAI");
        let sse_data = streaming::convert_to_sse(corrected_response)?;
        info!("✅ Réponse SSE envoyée au client");
        reponse_sse(sse_data)
    } else {
        info!("✅ Réponse JSON envoyée au client");
        Ok(Json(corrected_response).into_response())
    }
}
