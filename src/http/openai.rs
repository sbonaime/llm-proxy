//! Endpoint `/v1/chat/completions` (format OpenAI natif).

use super::{reponse_sse, run_core, AppError, AppState, ALIAS_MODELE_ALBERT};
use crate::models::openai::ChatCompletionRequest;
use crate::{flux, streaming::openai as sse_openai};
use axum::{
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use std::time::Instant;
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
    let debut = Instant::now();
    let (reponse_amont, place) = state.backend.send_request_stream(request, client).await?;
    info!("🌊 Relais du flux SSE OpenAI");
    Ok(flux::relayer(
        reponse_amont,
        flux::openai::EmetteurOpenAi::default(),
        super::contexte_flux(state, modele_demande, client.to_string(), place, debut),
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
        info!("🌊 Conversion en format SSE OpenAI");
        let sse_data = sse_openai::convert_to_sse(corrected_response)?;
        info!("✅ Réponse SSE envoyée au client");
        reponse_sse(sse_data)
    } else {
        info!("✅ Réponse JSON envoyée au client");
        Ok(Json(corrected_response).into_response())
    }
}
