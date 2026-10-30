//! Endpoint `/v1/responses` (API Responses d'OpenAI).
//!
//! Même déroulé que `/v1/chat/completions`, avec une traduction de part et
//! d'autre du coeur commun. Ajouté pour DBeaver, dont le moteur "openai" ne
//! parle plus que ce protocole depuis sa version 26.

use super::{nom_albert, relayer_flux, repondre_d_un_bloc, AppError, AppState};
use crate::models::responses::ResponsesRequest;
use crate::translate::responses::{openai_to_responses, responses_to_openai};
use crate::{flux, flux::responses::EmetteurResponses};
use axum::{
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use tracing::info;

/// Handler pour l'endpoint `/v1/responses`.
pub(super) async fn responses_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ResponsesRequest>,
) -> Result<Response, AppError> {
    state
        .backend
        .metriques()
        .enregistrer_endpoint("/v1/responses");

    let client = super::client_appelant(&headers);
    let resultat = traiter_responses(&state, request, &client).await;
    if let Err(erreur) = &resultat {
        super::compter_erreur(&state, &erreur.0);
    }
    resultat
}

/// Traitement d'une requête `/v1/responses`, isolé du comptage.
async fn traiter_responses(
    state: &AppState,
    request: ResponsesRequest,
    client: &str,
) -> Result<Response, AppError> {
    let is_streaming = request.stream.unwrap_or(false);
    let mut request = responses_to_openai(request);

    request.model = nom_albert(&state.backend.config.alias_modeles, &request.model);

    info!(
        "📥 Requête Responses reçue: model={}, messages={}, stream={}",
        request.model,
        request.messages.len(),
        is_streaming
    );

    if is_streaming && state.stream_enabled {
        return relayer_flux(
            state,
            request,
            client,
            EmetteurResponses::default(),
            "Responses",
        )
        .await;
    }
    repondre_d_un_bloc(
        state,
        request,
        client,
        "Responses",
        |reponse| Ok(flux::responses::flux_depuis_reponse(&reponse)),
        |reponse| Json(openai_to_responses(&reponse)).into_response(),
        is_streaming,
    )
    .await
}
