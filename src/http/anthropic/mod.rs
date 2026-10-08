//! Endpoint `/v1/messages` (format Anthropic / Claude Code).
//!
//! Deux chemins selon le modèle : passthrough vers l'API Anthropic réelle (si
//! activé et modèle Claude) ou traduction vers Albert (cas par défaut). Les
//! erreurs sont renvoyées au format Anthropic pour ne pas bloquer Claude Code.

mod erreur_anthropic;
pub(super) mod passthrough;

use super::erreurs::{self, VerdictErreur};
use super::{reponse_sse, run_core, AppError, AppState, ALIAS_MODELE_ALBERT};
use crate::models::anthropic::MessagesRequest;
use crate::models::openai::ChatCompletionRequest;
use crate::paliers::Raisonnement;
use crate::{flux, streaming::anthropic as sse_anthropic, translate};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use erreur_anthropic::reponse_erreur;
use passthrough::passthrough_messages;
use serde::Deserialize;
use std::time::Instant;
use tracing::{error, info, warn};

/// Structure minimale pour lire le seul champ `model` d'une requête sans la
/// désérialiser entièrement (utile au routage avant de choisir le chemin).
#[derive(Deserialize)]
struct ModelPeek {
    model: String,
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
            reponse_erreur(verdict, &super::message_sans_hint(&erreur.0))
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

    let peek: ModelPeek = match lire_json(&body, "champ model") {
        Ok(peek) => peek,
        Err(refus) => return Ok(*refus),
    };

    // Routage passthrough : si actif, les modèles Claude sont relayés vers
    // l'API Anthropic réelle.
    if let Some(passthrough) = &state.passthrough {
        if passthrough.should_handle(&peek.model) {
            info!("↪  Passthrough Anthropic pour le modèle {}", peek.model);
            return passthrough_messages(passthrough, headers, body).await;
        }
    }

    traiter_vers_albert(state, body, client).await
}

/// Chemin par défaut : traduction vers Albert.
async fn traiter_vers_albert(
    state: &AppState,
    body: Bytes,
    client: String,
) -> Result<Response, AppError> {
    let anthropic_request: MessagesRequest = match lire_json(&body, "corps") {
        Ok(requete) => requete,
        Err(refus) => return Ok(*refus),
    };

    let is_streaming = anthropic_request.stream.unwrap_or(false);
    let traduite = traduire(state, anthropic_request, is_streaming)?;

    // Chemin streamé : Albert est interrogé en flux et sa réponse relayée au
    // fil de l'eau. Les erreurs d'avant le premier octet (429, cooldown, 5xx
    // amont) remontent par `?` et gardent donc le format d'erreur Anthropic.
    if is_streaming && state.stream_enabled {
        return relayer_flux(state, traduite.requete, client).await;
    }
    repondre_d_un_bloc(state, traduite.requete, &client, is_streaming).await
}

/// Réponse entière d'Albert, rendue en JSON ou convertie en SSE si le client
/// a demandé un flux que le proxy ne relaie pas.
async fn repondre_d_un_bloc(
    state: &AppState,
    requete: ChatCompletionRequest,
    client: &str,
    is_streaming: bool,
) -> Result<Response, AppError> {
    // Coeur commun (identique à l'endpoint OpenAI)
    let corrected_response = run_core(state, requete, client).await?;
    let anthropic_response = retraduire(state, corrected_response)?;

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

/// Résout le modèle visé puis traduit la requête vers OpenAI. Les pertes du
/// sens aller sont notées ici, avant l'appel : elles ont eu lieu, qu'Albert
/// réponde ou non.
fn traduire(
    state: &AppState,
    mut requete: MessagesRequest,
    is_streaming: bool,
) -> Result<translate::RequeteTraduite, AppError> {
    // Un modèle venu du sélecteur /model porte l'alias de découverte : le
    // retirer redonne le nom qu'Albert attend.
    if let Some(reel) = requete.model.strip_prefix(ALIAS_MODELE_ALBERT) {
        requete.model = reel.to_string();
    }
    let raisonnement = appliquer_repli(state, &mut requete.model);

    info!(
        "📥 Requête Anthropic reçue: model={}, messages={}, stream={}",
        requete.model,
        requete.messages.len(),
        is_streaming
    );

    let traduite = translate::anthropic_to_openai(requete, raisonnement)?;
    let metriques = state.backend.metriques();
    metriques.enregistrer_traduction(&traduite.pertes);
    metriques.enregistrer_expansion(traduite.messages_entrants, traduite.messages_sortants);
    Ok(traduite)
}

/// Retraduit la réponse d'Albert en Anthropic et note ce que le retour perd.
fn retraduire(
    state: &AppState,
    reponse: crate::models::openai::ChatCompletionResponse,
) -> Result<crate::models::anthropic::MessagesResponse, AppError> {
    let retraduite = translate::openai_to_anthropic(reponse)?;
    let metriques = state.backend.metriques();
    metriques.enregistrer_traduction(&retraduite.pertes);
    if let Some(motif) = &retraduite.reponse.stop_reason {
        metriques.enregistrer_stop_reason(motif);
    }
    Ok(retraduite.reponse)
}

/// Désérialise le corps ou rend le 400 à renvoyer au client.
///
/// Terminal et non le 502 générique, que Claude Code retenterait en boucle. Le
/// refus est journalisé : sans ça il n'est visible que du client.
fn lire_json<T: serde::de::DeserializeOwned>(body: &Bytes, quoi: &str) -> Result<T, Box<Response>> {
    serde_json::from_slice(body).map_err(|e| {
        warn!("⚠️  Requête /v1/messages refusée ({quoi}) : {e}");
        Box::new(reponse_erreur(
            VerdictErreur::sans_espoir(StatusCode::BAD_REQUEST),
            &format!("Requête invalide ({quoi}) : {e}"),
        ))
    })
}

/// Interroge Albert en flux et relaie sa réponse au fil de l'eau.
///
/// Les erreurs d'avant le premier octet (429, cooldown, 5xx amont) remontent
/// par `?` et gardent donc le format d'erreur Anthropic.
async fn relayer_flux(
    state: &AppState,
    requete: crate::models::openai::ChatCompletionRequest,
    client: String,
) -> Result<Response, AppError> {
    let modele_demande = requete.model.clone();
    let outils = requete.noms_des_outils();
    let debut = Instant::now();
    let (reponse_amont, place) = state.backend.send_request_stream(requete, &client).await?;
    info!("🌊 Relais du flux SSE Anthropic");
    Ok(flux::relayer(
        reponse_amont,
        flux::anthropic::EmetteurAnthropic::nouveau(state.backend.metriques().clone()),
        super::contexte_flux(state, modele_demande, outils, client, place, debut),
    ))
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
