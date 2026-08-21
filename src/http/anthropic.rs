//! Endpoint `/v1/messages` (format Anthropic / Claude Code).
//!
//! Deux chemins selon le modèle : passthrough vers l'API Anthropic réelle (si
//! activé et modèle Claude), ou traduction vers Albert (cas par défaut). Les
//! erreurs sont renvoyées au format Anthropic pour ne pas bloquer Claude Code.

use super::erreurs::{self, VerdictErreur};
use super::{reponse_sse, run_core, AppError, AppState, ALIAS_MODELE_ALBERT};
use crate::backend::anthropic_client::AnthropicBackend;
use crate::models::anthropic::MessagesRequest;
use crate::paliers::Raisonnement;
use crate::{flux, streaming::anthropic as sse_anthropic, translate};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use serde::Deserialize;
use serde_json::json;
use std::time::Instant;
use tracing::{error, info, warn};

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
///
/// Le verdict fournit le statut, le `Retry-After` à relayer et la consigne de
/// reprise. Sans lui, un 429 de quota arrivait ici aplati en 502 : le client ne
/// voyait ni le motif réel ni le délai à respecter, et relançait aussitôt.
fn reponse_erreur(verdict: VerdictErreur, message: &str) -> Response {
    let corps = json!({
        "type": "error",
        "error": {
            "type": type_erreur_anthropic(verdict.statut),
            "message": message,
        }
    });

    let mut reponse = (verdict.statut, Json(corps)).into_response();
    verdict.appliquer(&mut reponse);
    reponse
}

/// Nomme l'erreur selon la nomenclature Anthropic, à partir du statut HTTP.
///
/// Claude Code se sert de ce nom pour choisir son message et son comportement :
/// un `rate_limit_error` ne se traite pas comme un `invalid_request_error`.
fn type_erreur_anthropic(statut: StatusCode) -> &'static str {
    match statut.as_u16() {
        400 => "invalid_request_error",
        401 => "authentication_error",
        403 => "permission_error",
        404 => "not_found_error",
        413 => "request_too_large",
        429 => "rate_limit_error",
        529 => "overloaded_error",
        _ => "api_error",
    }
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
    state
        .backend
        .metriques()
        .enregistrer_endpoint("/v1/messages");

    // On formate toute erreur au format Anthropic pour que Claude Code puisse
    // l'afficher, plutôt que de rester bloqué sur une erreur non reconnue.
    match traiter_messages(&state, &headers, body).await {
        Ok(reponse) => reponse,
        Err(erreur) => {
            error!("❌ Erreur /v1/messages: {:#}", erreur.0);
            super::compter_erreur(&state, &erreur.0);
            // 502 seulement à défaut de diagnostic : quand le backend a attaché
            // un statut (429 de quota, 5xx amont), c'est celui-là qui part.
            let verdict = erreurs::analyser(&erreur.0, StatusCode::BAD_GATEWAY);
            reponse_erreur(verdict, &format!("{:#}", erreur.0))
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
    let client = super::client_appelant(headers);

    // Lire le nom du modèle sans désérialiser toute la requête. Une erreur de
    // parsing est une faute du client : on renvoie un 400 terminal (et non le
    // 502 générique, que Claude Code retenterait en boucle).
    let peek: ModelPeek = match serde_json::from_slice(&body) {
        Ok(peek) => peek,
        Err(e) => {
            // Journalisé, car la ligne « Requête Anthropic reçue » n'est émise
            // qu'après la désérialisation : sans ce warn, un refus de parsing ne
            // laisse aucune trace côté proxy et n'est visible que du client.
            warn!("⚠️  Requête /v1/messages refusée (champ model) : {}", e);
            return Ok(reponse_erreur(
                VerdictErreur::sans_espoir(StatusCode::BAD_REQUEST),
                &format!("Requête invalide (champ model) : {}", e),
            ));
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
            warn!("⚠️  Requête /v1/messages refusée : {}", e);
            return Ok(reponse_erreur(
                VerdictErreur::sans_espoir(StatusCode::BAD_REQUEST),
                &format!("Requête invalide : {}", e),
            ));
        }
    };

    // Si le modèle vient du sélecteur /model (alias de découverte), retirer le
    // préfixe pour retrouver le vrai nom attendu par Albert.
    if let Some(reel) = anthropic_request.model.strip_prefix(ALIAS_MODELE_ALBERT) {
        anthropic_request.model = reel.to_string();
    }

    let raisonnement = appliquer_repli(state, &mut anthropic_request.model);

    let is_streaming = anthropic_request.stream.unwrap_or(false);

    info!(
        "📥 Requête Anthropic reçue: model={}, messages={}, stream={}",
        anthropic_request.model,
        anthropic_request.messages.len(),
        is_streaming
    );

    // Anthropic -> OpenAI. Les pertes du sens aller sont enregistrées avant
    // l'appel : elles ont eu lieu, qu'Albert réponde ou non.
    let traduite = translate::anthropic_to_openai(anthropic_request, raisonnement)?;
    let metriques = state.backend.metriques();
    metriques.enregistrer_traduction(&traduite.pertes);
    metriques.enregistrer_expansion(traduite.messages_entrants, traduite.messages_sortants);

    // Chemin streamé : Albert est interrogé en flux et sa réponse relayée au
    // fil de l'eau. Les erreurs d'avant le premier octet (429, cooldown, 5xx
    // amont) remontent par `?` et gardent donc le format d'erreur Anthropic.
    if is_streaming && state.stream_enabled {
        let modele_demande = traduite.requete.model.clone();
        let debut = Instant::now();
        let reponse_amont = state
            .backend
            .send_request_stream(traduite.requete, &client)
            .await?;
        info!("🌊 Relais du flux SSE Anthropic");
        return Ok(flux::relayer(
            reponse_amont,
            flux::anthropic::EmetteurAnthropic::nouveau(metriques.clone()),
            flux::Contexte {
                backend: state.backend.clone(),
                pipeline: state.pipeline.clone(),
                modele_demande,
                client,
                debut,
            },
        ));
    }

    // Coeur commun (identique à l'endpoint OpenAI)
    let corrected_response = run_core(state, traduite.requete, &client).await?;

    // OpenAI -> Anthropic
    let retraduite = translate::openai_to_anthropic(corrected_response)?;
    metriques.enregistrer_traduction(&retraduite.pertes);
    if let Some(motif) = &retraduite.reponse.stop_reason {
        metriques.enregistrer_stop_reason(motif);
    }
    let anthropic_response = retraduite.reponse;

    if is_streaming {
        info!("🌊 Conversion en format SSE Anthropic");
        let sse_data = sse_anthropic::convert_to_sse(anthropic_response)?;
        info!("✅ Réponse SSE Anthropic envoyée au client");
        reponse_sse(sse_data)
    } else {
        info!("✅ Réponse JSON Anthropic envoyée au client");
        Ok(Json(anthropic_response).into_response())
    }
}

/// Choisit le modèle Albert et la politique de raisonnement de la requête.
///
/// Un modèle Claude demandé alors que le passthrough est désactivé (Claude Code
/// propose toujours Fable/Opus/Sonnet/Haiku dans son sélecteur) est remplacé
/// par le modèle Albert de son palier, pour ne pas bloquer la session. Router
/// chaque palier séparément évite surtout de traiter les requêtes de fond de
/// Claude Code, qui partent en Haiku, avec le même modèle lourd que la boucle
/// principale.
///
/// Un modèle Albert demandé nommément garde son nom : il n'emprunte au palier
/// par défaut que sa politique de raisonnement.
fn appliquer_repli(state: &AppState, modele: &mut String) -> Raisonnement {
    let est_modele_claude =
        state.passthrough.is_none() && modele.to_lowercase().starts_with(&state.passthrough_prefix);

    if !est_modele_claude {
        return state.paliers.defaut().raisonnement;
    }

    let palier = state.paliers.palier_pour(modele);
    // La politique de raisonnement figure dans la ligne : c'est le seul endroit
    // où un réglage par palier se constate, la requête partant ensuite avec ou
    // sans `chat_template_kwargs` sans que rien d'autre ne le dise.
    info!(
        "↺ Modèle Claude '{}' sans passthrough : repli sur '{}' (raisonnement {})",
        modele, palier.modele, palier.raisonnement
    );
    *modele = palier.modele.clone();
    palier.raisonnement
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
    let statut =
        StatusCode::from_u16(reponse_amont.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);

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
