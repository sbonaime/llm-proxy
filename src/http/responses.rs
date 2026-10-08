//! Endpoint `/v1/responses` (API Responses d'OpenAI).
//!
//! Même déroulé que `/v1/chat/completions`, avec une traduction de part et
//! d'autre du coeur commun. Ajouté pour DBeaver, dont le moteur "openai" ne
//! parle plus que ce protocole depuis sa version 26.

use super::{reponse_sse, run_core, AppError, AppState, ALIAS_MODELE_ALBERT};
use crate::models::openai::ChatCompletionRequest;
use crate::models::responses::ResponsesRequest;
use crate::translate::responses::{openai_to_responses, responses_to_openai};
use crate::{flux, flux::responses::EmetteurResponses};
use axum::{
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use std::time::Instant;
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

    info!(
        "📥 Requête Responses reçue: model={}, messages={}, stream={}",
        request.model,
        request.messages.len(),
        is_streaming
    );

    // Comme sur les autres endpoints : un client qui réutilise tel quel l'id
    // de `GET /v1/models` envoie le préfixe ici aussi.
    if let Some(reel) = request.model.strip_prefix(ALIAS_MODELE_ALBERT) {
        request.model = reel.to_string();
    }

    if is_streaming && state.stream_enabled {
        return relayer_flux(state, request, client).await;
    }
    repondre_d_un_bloc(state, request, client, is_streaming).await
}

/// Albert interrogé en flux, sa réponse relayée au fil de l'eau.
async fn relayer_flux(
    state: &AppState,
    request: ChatCompletionRequest,
    client: &str,
) -> Result<Response, AppError> {
    let modele_demande = request.model.clone();
    let outils = request.noms_des_outils();
    let debut = Instant::now();
    let (reponse_amont, place) = state.backend.send_request_stream(request, client).await?;
    info!("🌊 Relais du flux SSE Responses");
    Ok(flux::relayer(
        reponse_amont,
        EmetteurResponses::default(),
        super::contexte_flux(
            state,
            modele_demande,
            outils,
            client.to_string(),
            place,
            debut,
        ),
    ))
}

/// Réponse entière d'Albert, rendue en JSON ou convertie en SSE.
async fn repondre_d_un_bloc(
    state: &AppState,
    request: ChatCompletionRequest,
    client: &str,
    is_streaming: bool,
) -> Result<Response, AppError> {
    let corrected_response = run_core(state, request, client).await?;

    if is_streaming {
        info!("🌊 Conversion en format SSE Responses");
        let sse_data = flux::responses::flux_depuis_reponse(&corrected_response);
        info!("✅ Réponse SSE envoyée au client");
        reponse_sse(sse_data)
    } else {
        info!("✅ Réponse JSON envoyée au client");
        Ok(Json(openai_to_responses(&corrected_response)).into_response())
    }
}
