//! Endpoint `/v1/messages` (format Anthropic / Claude Code).
//!
//! Deux chemins selon le modèle : passthrough vers l'API Anthropic réelle (si
//! activé et modèle Claude), ou traduction vers Albert (cas par défaut). Les
//! erreurs sont renvoyées au format Anthropic pour ne pas bloquer Claude Code.

use super::{reponse_sse, run_core, AppError, AppState, ALIAS_MODELE_ALBERT};
use crate::backend::anthropic_client::AnthropicBackend;
use crate::models::anthropic::MessagesRequest;
use crate::{anthropic_streaming, translate};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use serde::Deserialize;
use serde_json::json;
use tracing::{error, info};

/// Structure minimale pour lire le seul champ `model` d'une requête sans la
/// désérialiser entièrement (utile au routage avant de choisir le chemin).
#[derive(Deserialize)]
struct ModelPeek {
    model: String,
}

/// Construit une réponse d'erreur au format Anthropic :
/// `{"type":"error","error":{"type":..,"message":..}}`.
///
/// Indispensable sur `/v1/messages` : Claude Code sait interpréter et afficher
/// ce format, alors qu'une erreur en texte brut le laisse bloqué (retries).
fn reponse_erreur_anthropic(statut: StatusCode, type_erreur: &str, message: &str) -> Response {
    let corps = json!({
        "type": "error",
        "error": {
            "type": type_erreur,
            "message": message,
        }
    });
    (statut, Json(corps)).into_response()
}

/// Handler pour l'endpoint `/v1/messages` (format Anthropic / Claude Code).
///
/// Deux chemins possibles selon le modèle demandé :
/// - passthrough (si activé et modèle Claude) : la requête brute est relayée
///   telle quelle vers l'API Anthropic réelle, la réponse est streamée au
///   client sans traduction ni correction ;
/// - traduction Albert (cas par défaut) : la requête est convertie en OpenAI,
///   passe par le coeur commun (backend + correction des tool calls), puis la
///   réponse est retraduite en Anthropic.
///
/// Le corps est reçu en octets bruts (`Bytes`) : cela permet de relayer la
/// requête de passthrough sans perdre les champs que le proxy ne modélise pas.
pub(super) async fn messages_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // On formate toute erreur au format Anthropic pour que Claude Code puisse
    // l'afficher, plutôt que de rester bloqué sur une erreur non reconnue.
    match traiter_messages(&state, &headers, body).await {
        Ok(reponse) => reponse,
        Err(erreur) => {
            error!("❌ Erreur /v1/messages: {:#}", erreur.0);
            reponse_erreur_anthropic(
                StatusCode::BAD_GATEWAY,
                "api_error",
                &format!("{:#}", erreur.0),
            )
        }
    }
}

/// Logique de traitement d'une requête `/v1/messages`, isolée du formatage des
/// erreurs (fait par `messages_handler`).
async fn traiter_messages(
    state: &AppState,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    // Lire le nom du modèle sans désérialiser toute la requête. Une erreur de
    // parsing est une faute du client : on renvoie un 400 terminal (et non le
    // 502 générique, que Claude Code retenterait en boucle).
    let peek: ModelPeek = match serde_json::from_slice(&body) {
        Ok(peek) => peek,
        Err(e) => {
            return Ok(reponse_erreur_anthropic(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                &format!("Requête invalide (champ model) : {}", e),
            ))
        }
    };

    // Routage passthrough : si actif, les modèles Claude sont relayés vers
    // l'API Anthropic réelle.
    if let Some(passthrough) = &state.passthrough {
        if passthrough.should_handle(&peek.model) {
            info!("↪  Passthrough Anthropic pour le modèle {}", peek.model);
            return passthrough_messages(passthrough, headers, body).await;
        }
    }

    // Chemin par défaut : traduction vers Albert.
    let mut anthropic_request: MessagesRequest = match serde_json::from_slice(&body) {
        Ok(requete) => requete,
        Err(e) => {
            return Ok(reponse_erreur_anthropic(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                &format!("Requête invalide : {}", e),
            ))
        }
    };

    // Si le modèle vient du sélecteur /model (alias de découverte), retirer le
    // préfixe pour retrouver le vrai nom attendu par Albert.
    if let Some(reel) = anthropic_request.model.strip_prefix(ALIAS_MODELE_ALBERT) {
        anthropic_request.model = reel.to_string();
    }

    // Repli : un modèle Claude demandé alors que le passthrough est désactivé
    // (Claude Code propose toujours Opus/Sonnet/Haiku) est redirigé vers le
    // modèle Albert de repli, pour ne pas bloquer la session.
    if state.passthrough.is_none()
        && anthropic_request
            .model
            .to_lowercase()
            .starts_with(&state.passthrough_prefix)
    {
        info!(
            "↺ Modèle Claude '{}' sans passthrough : repli sur '{}'",
            anthropic_request.model, state.fallback_model
        );
        anthropic_request.model = state.fallback_model.clone();
    }

    let is_streaming = anthropic_request.stream.unwrap_or(false);

    info!(
        "📥 Requête Anthropic reçue: model={}, messages={}, stream={}",
        anthropic_request.model,
        anthropic_request.messages.len(),
        is_streaming
    );

    // Anthropic -> OpenAI
    let openai_request = translate::anthropic_to_openai(anthropic_request)?;

    // Coeur commun (identique à l'endpoint OpenAI)
    let corrected_response = run_core(state, openai_request).await?;

    // OpenAI -> Anthropic
    let anthropic_response = translate::openai_to_anthropic(corrected_response)?;

    if is_streaming {
        info!("🌊 Conversion en format SSE Anthropic");
        let sse_data = anthropic_streaming::convert_to_sse(anthropic_response)?;
        info!("✅ Réponse SSE Anthropic envoyée au client");
        reponse_sse(sse_data)
    } else {
        info!("✅ Réponse JSON Anthropic envoyée au client");
        Ok(Json(anthropic_response).into_response())
    }
}

/// Relaie une requête vers l'API Anthropic réelle et renvoie sa réponse au
/// client, en flux, sans la modifier.
async fn passthrough_messages(
    backend: &AnthropicBackend,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    // Transmettre les en-têtes de version et de fonctionnalités du client.
    let version = valeur_entete(headers, "anthropic-version");
    let beta = valeur_entete(headers, "anthropic-beta");

    let reponse_amont = backend.forward(body, version, beta).await?;
    relayer_reponse(reponse_amont)
}

/// Construit la réponse axum à partir de la réponse reqwest de l'amont, en
/// streamant le corps (SSE ou JSON) sans le bufferiser.
///
/// Le statut et le type de contenu de l'amont sont recopiés, de sorte qu'une
/// erreur Anthropic (par exemple 401) et un flux SSE sont transmis fidèlement.
fn relayer_reponse(reponse_amont: reqwest::Response) -> Result<Response, AppError> {
    let statut = StatusCode::from_u16(reponse_amont.status().as_u16())
        .unwrap_or(StatusCode::BAD_GATEWAY);

    let type_contenu = reponse_amont
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|valeur| valeur.to_str().ok())
        .map(|s| s.to_string());

    let mut builder = Response::builder().status(statut);
    if let Some(type_contenu) = type_contenu {
        builder = builder.header(header::CONTENT_TYPE, type_contenu);
    }
    builder = builder.header(header::CACHE_CONTROL, "no-cache");

    // Relaie les en-têtes utiles au client : Retry-After et les quotas
    // anthropic-ratelimit-* lui permettent de calculer son backoff sur un 429,
    // x-request-id sert au diagnostic. Sans eux, une réponse 429 relayée serait
    // inexploitable côté client.
    for (nom, valeur) in reponse_amont.headers() {
        let nom_minuscule = nom.as_str().to_ascii_lowercase();
        let a_relayer = nom_minuscule == "retry-after"
            || nom_minuscule == "x-request-id"
            || nom_minuscule.starts_with("anthropic-ratelimit");
        if a_relayer {
            builder = builder.header(nom.as_str(), valeur.clone());
        }
    }

    // Body::from_stream relaie le corps morceau par morceau : le streaming de
    // Claude est ainsi préservé de bout en bout.
    let corps = axum::body::Body::from_stream(reponse_amont.bytes_stream());
    let reponse = builder
        .body(corps)
        .map_err(|e| anyhow::anyhow!("Erreur de relais de la réponse Anthropic : {}", e))?;
    Ok(reponse)
}

/// Lit un en-tête HTTP sous forme de chaîne, s'il est présent et lisible.
fn valeur_entete(headers: &HeaderMap, nom: &str) -> Option<String> {
    headers
        .get(nom)
        .and_then(|valeur| valeur.to_str().ok())
        .map(|s| s.to_string())
}
