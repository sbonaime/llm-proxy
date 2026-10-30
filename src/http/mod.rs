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
use std::collections::HashMap;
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
pub(crate) const ALIAS_MODELE_ALBERT: &str = "anthropic-albert/";

/// Nom qu'Albert attend : préfixe de découverte retiré, alias `ALIAS_MODELES` résolu.
fn nom_albert(alias: &HashMap<String, String>, modele: &str) -> String {
    let sans_prefixe = modele.strip_prefix(ALIAS_MODELE_ALBERT).unwrap_or(modele);
    match alias.get(sans_prefixe) {
        Some(cible) => cible.clone(),
        None => sans_prefixe.to_string(),
    }
}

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
    let outils = request.noms_des_outils();
    let response = state.backend.send_request(request, client).await?;
    info!("📤 Réponse reçue du backend");

    let interception = state.pipeline.apply(response, &outils)?;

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
    outils: Vec<String>,
    client: String,
    place: crate::sluicer::Reservation,
    debut: std::time::Instant,
) -> flux::Contexte {
    flux::Contexte {
        backend: state.backend.clone(),
        pipeline: state.pipeline.clone(),
        modele_demande,
        outils,
        client,
        debut,
        place,
    }
}

/// Albert interrogé en flux, sa réponse relayée au fil de l'eau.
async fn relayer_flux<E>(
    state: &AppState,
    request: ChatCompletionRequest,
    client: &str,
    emetteur: E,
    protocole: &str,
) -> Result<Response, AppError>
where
    E: flux::Emetteur + Send + 'static,
{
    let modele_demande = request.model.clone();
    let outils = request.noms_des_outils();
    let debut = std::time::Instant::now();
    let (reponse_amont, place) = state.backend.send_request_stream(request, client).await?;
    info!("🌊 Relais du flux SSE {protocole}");
    Ok(flux::relayer(
        reponse_amont,
        emetteur,
        contexte_flux(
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
    protocole: &str,
    en_sse: impl FnOnce(ChatCompletionResponse) -> Result<String, AppError>,
    en_json: impl FnOnce(ChatCompletionResponse) -> Response,
    is_streaming: bool,
) -> Result<Response, AppError> {
    let reponse = run_core(state, request, client).await?;

    if is_streaming {
        info!("🌊 Conversion en format SSE {protocole}");
        let flux_sse = en_sse(reponse)?;
        info!("✅ Réponse SSE envoyée au client");
        reponse_sse(flux_sse)
    } else {
        info!("✅ Réponse JSON envoyée au client");
        Ok(en_json(reponse))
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
        // StatusHint compris : sans lui, on perd la vraie cause réseau (TLS,
        // proxy, timeout...). Le corps envoyé au client, lui, l'omet.
        error!("❌ Erreur: {:#}", self.0);

        // 500 par défaut. Si le backend a attaché un StatusHint, le vrai
        // statut (429, 5xx amont) part au client avec le Retry-After et la
        // consigne éventuelle de ne pas réessayer.
        let verdict = erreurs::analyser(&self.0, StatusCode::INTERNAL_SERVER_ERROR);

        let mut reponse = (verdict.statut, corps_client(&self.0, verdict.statut)).into_response();
        verdict.appliquer(&mut reponse);
        reponse
    }
}

/// Le corps rendu au client : `message_sans_hint`, avec "Erreur interne: "
/// en tête seulement sur un 5xx.
fn corps_client(erreur: &anyhow::Error, statut: StatusCode) -> String {
    let message = message_sans_hint(erreur);
    if statut.is_server_error() {
        format!("Erreur interne: {}", message)
    } else {
        message
    }
}

/// La chaîne de causes sans le `StatusHint` (le journal, lui, garde tout via
/// `{:#}`). `StatusHint` seul évite un message vide. Visible du module
/// `anthropic`, qui rend ses erreurs dans son propre format.
fn message_sans_hint(erreur: &anyhow::Error) -> String {
    let sans_hint: Vec<String> = erreur
        .chain()
        .filter(|cause| cause.downcast_ref::<crate::backend::StatusHint>().is_none())
        .map(|cause| cause.to_string())
        .collect();

    if sans_hint.is_empty() {
        erreur.to_string()
    } else {
        sans_hint.join(": ")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::StatusHint;

    #[test]
    fn nom_albert_retire_le_prefixe_puis_resout_l_alias() {
        let alias = HashMap::from([("flash".to_string(), "deepseek-v4-flash".to_string())]);
        assert_eq!(
            nom_albert(&alias, "anthropic-albert/flash"),
            "deepseek-v4-flash"
        );
        assert_eq!(nom_albert(&alias, "flash"), "deepseek-v4-flash");
        assert_eq!(
            nom_albert(&alias, "anthropic-albert/openweight-large"),
            "openweight-large"
        );
        assert_eq!(nom_albert(&alias, "openweight-large"), "openweight-large");
    }

    #[test]
    fn un_refus_400_rend_le_message_seul() {
        let erreur = anyhow::Error::new(StatusHint::finalise(400, None))
            .context("Requête trop grosse : plus que le quota d'une minute.");
        assert_eq!(
            corps_client(&erreur, StatusCode::BAD_REQUEST),
            "Requête trop grosse : plus que le quota d'une minute."
        );
    }

    #[test]
    fn un_refus_429_rend_le_message_seul() {
        let erreur = anyhow::Error::new(StatusHint::finalise(429, Some("30".to_string())))
            .context("Modèle en cooldown");
        assert_eq!(
            corps_client(&erreur, StatusCode::TOO_MANY_REQUESTS),
            "Modèle en cooldown"
        );
    }

    #[test]
    fn sans_statushint_le_prefixe_et_toute_la_chaine_restent() {
        let erreur = anyhow::anyhow!("panne réseau").context("Appel à Albert échoué");
        assert_eq!(
            corps_client(&erreur, StatusCode::INTERNAL_SERVER_ERROR),
            "Erreur interne: Appel à Albert échoué: panne réseau"
        );
    }

    #[test]
    fn un_5xx_garde_le_prefixe_sans_la_queue_du_statushint() {
        let erreur = anyhow::Error::new(StatusHint::new(503)).context("Albert indisponible");
        assert_eq!(
            corps_client(&erreur, StatusCode::SERVICE_UNAVAILABLE),
            "Erreur interne: Albert indisponible"
        );
    }

    #[test]
    fn un_statushint_seul_ne_rend_pas_un_corps_vide() {
        let erreur = anyhow::Error::new(StatusHint::new(400));
        assert!(!corps_client(&erreur, StatusCode::BAD_REQUEST).is_empty());
    }
}
