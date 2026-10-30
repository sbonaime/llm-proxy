//! Endpoint `/v1/chat/completions` (format OpenAI natif).

use super::{nom_albert, relayer_flux, repondre_d_un_bloc, AppError, AppState};
use crate::models::openai::ChatCompletionRequest;
use crate::{flux, streaming::openai as sse_openai};
use axum::{
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use tracing::info;

/// Handler pour l'endpoint `/v1/chat/completions`.
pub(super) async fn chat_completions_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ChatCompletionRequest>,
) -> Result<Response, AppError> {
    state
        .backend
        .metriques()
        .enregistrer_endpoint("/v1/chat/completions");

    let client = super::client_appelant(&headers);
    let resultat = traiter_completions(&state, request, &client).await;
    if let Err(erreur) = &resultat {
        super::compter_erreur(&state, &erreur.0);
    }
    resultat
}

/// Traitement d'une requête `/v1/chat/completions`, isolé du comptage.
async fn traiter_completions(
    state: &AppState,
    mut request: ChatCompletionRequest,
    client: &str,
) -> Result<Response, AppError> {
    let is_streaming = request.stream.unwrap_or(false);

    request.model = nom_albert(&state.backend.config.alias_modeles, &request.model);

    info!(
        "📥 Requête OpenAI reçue: model={}, messages={}, stream={}",
        request.model,
        request.messages.len(),
        is_streaming
    );

    // Chemin streamé : Albert est interrogé en flux et sa réponse relayée au
    // fil de l'eau. Les erreurs d'avant le premier octet remontent par `?`.
    if is_streaming && state.stream_enabled {
        let emetteur = flux::openai::EmetteurOpenAi::default();
        return relayer_flux(state, request, client, emetteur, "OpenAI").await;
    }
    repondre_d_un_bloc(
        state,
        request,
        client,
        "OpenAI",
        |reponse| Ok(sse_openai::convert_to_sse(reponse)?),
        |reponse| Json(reponse).into_response(),
        is_streaming,
    )
    .await
}
