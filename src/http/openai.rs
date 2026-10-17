//! Endpoint `/v1/chat/completions` (format OpenAI natif).

use super::{relayer_flux, repondre_d_un_bloc, AppError, AppState, ALIAS_MODELE_ALBERT};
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

    info!(
        "📥 Requête OpenAI reçue: model={}, messages={}, stream={}",
        request.model,
        request.messages.len(),
        is_streaming
    );

    // Un client qui réutilise tel quel l'`id` renvoyé par `GET /v1/models`
    // (alias `anthropic-albert/<id>` destiné au sélecteur Claude Code) envoie
    // ce préfixe ici aussi : le retirer pour retrouver le nom attendu par Albert.
    if let Some(reel) = request.model.strip_prefix(ALIAS_MODELE_ALBERT) {
        request.model = reel.to_string();
    }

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
