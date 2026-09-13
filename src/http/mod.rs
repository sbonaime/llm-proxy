//! # Couche HTTP du proxy
//!
//! Fournit les éléments partagés par les endpoints (les routes sont montées
//! dans `routeur`) :
//! l'état applicatif (`AppState`), le coeur commun aux deux protocoles
//! (`run_core`), la construction des réponses SSE et le type d'erreur
//! (`AppError`). Chaque endpoint vit dans son propre sous-module :
//! - `openai` : `/v1/chat/completions` (format OpenAI) ;
//! - `anthropic` : `/v1/messages` (format Anthropic / Claude Code) ;
//! - `count_tokens` : `/v1/messages/count_tokens` ;
//! - `responses` : `/v1/responses` (API Responses d'OpenAI) ;
//! - `models` : `/v1/models` (découverte des modèles Albert) ;
//! - `audio` : `/v1/audio/transcriptions` (relais de la transcription) ;
//! - `relais` : embeddings, rerank, search, collections, documents, chunks.

pub mod anthropic;
mod attente;
mod audio;
pub mod count_tokens;
mod erreurs;
mod etat;
mod jeton;
mod maj;
mod me;
pub mod models;
pub mod openai;
mod relais;
pub mod responses;
mod routeur;

pub(crate) use routeur::build_router;

use crate::backend::albert_client::AlbertBackend;
use crate::backend::anthropic_client::AnthropicBackend;
use crate::flux;
use crate::interceptors::traits::InterceptorPipeline;
use crate::models::openai::{ChatCompletionRequest, ChatCompletionResponse};
use crate::paliers::PaliersRepli;
use axum::{
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
use tracing::{error, info};

/// Préfixe d'alias des modèles Albert exposés par `GET /v1/models`.
///
/// Claude Code ignore les modèles dont l'id ne commence pas par `claude` ou
/// `anthropic`. On aliase donc les modèles Albert en `anthropic-albert/<id>`
/// pour qu'ils apparaissent dans le sélecteur `/model`, puis on retire ce
/// préfixe avant de transmettre la requête à Albert. Le préfixe commence par
/// `anthropic` (et non `claude`) pour ne pas être capté par le routeur de
/// passthrough, dont le préfixe par défaut est `claude`.
const ALIAS_MODELE_ALBERT: &str = "anthropic-albert/";

/// État partagé de l'application : backend Albert, pipeline d'intercepteurs et,
/// optionnellement, backend de passthrough vers l'API Anthropic.
#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) backend: AlbertBackend,
    pub(crate) pipeline: Arc<InterceptorPipeline>,
    /// Présent uniquement si le passthrough est activé et configuré.
    pub(crate) passthrough: Option<AnthropicBackend>,
    /// Préfixe (en minuscules) des modèles destinés au passthrough. Conservé
    /// même quand le passthrough est désactivé, pour détecter un modèle Claude
    /// demandé à tort et le rediriger vers le modèle de repli.
    pub(crate) passthrough_prefix: String,
    /// Modèles Albert de repli, par palier de modèle Claude et politique de
    /// raisonnement de chaque palier.
    pub(crate) paliers: PaliersRepli,
    /// Vrai si la page d'état est servie (`STATUS_ENABLED`).
    pub(crate) status_enabled: bool,
    /// Vrai si les réponses sont relayées au fil de l'eau (`STREAM_ENABLED`).
    pub(crate) stream_enabled: bool,
    /// Vrai si `/v1/models` préfixe ses identifiants (`ANTHROPIC_MODELES_PREFIXE`).
    pub(crate) anthropic_modeles_prefixe: bool,
    /// Nom de l'instance affiché par la page d'état (`PROXY_NOM`), vide si
    /// aucun n'est configuré.
    pub(crate) proxy_nom: String,
    /// Jeton exigé sur les routes de l'API (`PROXY_API_KEY`).
    pub(crate) proxy_api_key: Option<String>,
}

/// Coeur commun aux trois endpoints de conversation : envoi de la requête au backend puis
/// application du pipeline de correction des tool calls.
///
/// Ne manipule que le format OpenAI. Le handler Anthropic s'en sert après
/// avoir traduit sa requête et avant de retraduire la réponse.
async fn run_core(
    state: &AppState,
    request: ChatCompletionRequest,
    client: &str,
) -> Result<ChatCompletionResponse, AppError> {
    // Retenu avant l'envoi, qui consomme la requête : les compteurs rangent le
    // modèle sous le nom demandé, pas sous celui qu'Albert renvoie.
    let modele_demande = request.model.clone();
    let response = state.backend.send_request(request, client).await?;
    info!("📤 Réponse reçue du backend");

    let interception = state.pipeline.apply(response)?;

    // Les corrections sont comptées ici, à la sortie du pipeline : c'est le
    // seul endroit qui les voit toutes, quel que soit l'endpoint d'entrée.
    state
        .backend
        .metriques()
        .enregistrer_corrections(client, &interception.corrections);
    state
        .backend
        .compter_outils(&modele_demande, &interception.reponse);

    Ok(interception.reponse)
}

/// Étiquette du client appelant, lue dans son `User-Agent`.
///
/// Rendue ici pour que les trois endpoints nomment un même client de la même
/// façon dans les compteurs.
pub(super) fn client_appelant(entetes: &axum::http::HeaderMap) -> String {
    let user_agent = entetes
        .get(axum::http::header::USER_AGENT)
        .and_then(|valeur| valeur.to_str().ok());
    crate::metriques::client_depuis_user_agent(user_agent)
}

/// Compte une erreur renvoyée au client, sous son statut réel.
///
/// Le verdict est recalculé ici plutôt que récupéré de la construction de la
/// réponse : celle-ci a lieu dans `AppError::into_response`, qui ne connaît que
/// l'erreur et n'a aucun accès à l'état de l'application.
pub(super) fn compter_erreur(state: &AppState, erreur: &anyhow::Error) {
    let verdict = erreurs::analyser(erreur, StatusCode::INTERNAL_SERVER_ERROR);
    state
        .backend
        .metriques()
        .enregistrer_erreur_client(verdict.statut.as_u16(), !verdict.client_peut_reessayer);
}

/// Ce dont la clôture d'un flux a besoin, identique sur les trois endpoints.
///
/// Seul l'émetteur les distingue : un quatrième protocole n'a que sa ligne
/// d'appel à écrire.
fn contexte_flux(
    state: &AppState,
    modele_demande: String,
    client: String,
    place: crate::sluicer::Reservation,
    debut: std::time::Instant,
) -> flux::Contexte {
    flux::Contexte {
        backend: state.backend.clone(),
        pipeline: state.pipeline.clone(),
        modele_demande,
        client,
        debut,
        place,
    }
}

/// Construit une réponse HTTP SSE à partir d'un flux déjà sérialisé.
fn reponse_sse(flux: String) -> Result<Response, AppError> {
    let response = axum::response::Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONNECTION, "keep-alive")
        .body(axum::body::Body::from(flux))
        .map_err(|e| anyhow::anyhow!("Erreur création réponse SSE: {}", e))?;
    Ok(response)
}

/// Wrapper pour les erreurs de l'application permettant la conversion en réponse HTTP
struct AppError(anyhow::Error);

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // `{:#}` (Display alterné d'anyhow) imprime toute la chaîne de causes,
        // séparée par " : ", au lieu du seul contexte de tête. Indispensable
        // pour diagnostiquer une panne réseau : sans ça, on ne voit que
        // "Erreur lors de l'envoi de la requête vers Albert" et jamais la
        // vraie cause sous-jacente (erreur reqwest : TLS, proxy, connexion
        // refusée, timeout...). On l'applique au log ET à la réponse renvoyée
        // au client pour aider au diagnostic des deux côtés.
        error!("❌ Erreur: {:#}", self.0);

        // Par défaut 500, sauf si une couche inférieure (backend Albert) a
        // attaché un StatusHint : on propage alors le vrai statut (429 quota,
        // 5xx amont...) pour que le client puisse appliquer son backoff au lieu
        // de recevoir un 500 opaque. Le verdict porte aussi le Retry-After à
        // relayer et l'éventuelle consigne de ne pas réessayer.
        let verdict = erreurs::analyser(&self.0, StatusCode::INTERNAL_SERVER_ERROR);

        let mut reponse = (verdict.statut, format!("Erreur interne: {:#}", self.0)).into_response();
        verdict.appliquer(&mut reponse);
        reponse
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
