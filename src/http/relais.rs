//! Relais du reste de l'API Albert : un client RAG n'a qu'une base_url.
//!
//! Embeddings et rerank passent par le régulateur comme le chat. La recherche
//! aussi, mais sans CORS. Collections, documents et chunks repartent tels
//! quels, sans CORS.

use super::anthropic::passthrough::relayer_reponse;
use super::audio::TAILLE_MAX_CORPS;
use super::{AppError, AppState};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, OriginalUri, State},
    http::{header, HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, post},
    Router,
};
use std::time::Instant;
use tracing::{info, warn};

#[derive(PartialEq)]
enum Famille {
    /// Place prise dans la fenêtre du modèle, jetons confirmés.
    Regule,
    /// Méthode, chemin, requête et corps repassés tels quels.
    Nu,
}

/// Les routes relayées. Tout autre chemin reste 404.
const RELAIS: [(&str, Famille); 5] = [
    ("/v1/embeddings", Famille::Regule),
    ("/v1/rerank", Famille::Regule),
    ("/v1/collections", Famille::Nu),
    ("/v1/documents", Famille::Nu),
    ("/v1/chunks", Famille::Nu),
];

/// La recherche lit les collections, comme les routes nues, mais facture des
/// jetons d'embeddings : Albert la compte en `/v1/embeddings` sur ce modèle
/// (mesuré le 2026-09-13 dans `/v1/me/usage`).
const ROUTE_RECHERCHE: &str = "/v1/search";
const MODELE_RECHERCHE: &str = "openweight-embeddings";

/// Embeddings et rerank, montés avec les routes du chat et leur CORS.
pub(super) fn routes_regulees() -> Router<AppState> {
    RELAIS
        .iter()
        .filter(|(_, famille)| *famille == Famille::Regule)
        .fold(Router::new(), |routeur, (route, _)| {
            let route: &'static str = route;
            let handler = move |state, entetes, corps| relayer_regule(state, route, entetes, corps);
            routeur.route(route, post(handler))
        })
}

/// L'état du compte et la recherche, montés sans CORS : une page web ne doit
/// pouvoir ni effacer une collection ni la lire.
pub(super) fn routes_nues() -> Router<AppState> {
    RELAIS
        .iter()
        .filter(|(_, famille)| *famille == Famille::Nu)
        .fold(Router::new(), |routeur, (route, _)| {
            let route: &'static str = route;
            let handler = move |state, methode, uri, entetes, corps| {
                relayer_nu(state, route, methode, uri, entetes, corps)
            };
            let methodes = any(handler).layer(DefaultBodyLimit::max(TAILLE_MAX_CORPS));
            routeur
                .route(route, methodes.clone())
                .route(&format!("{route}/{{*reste}}"), methodes)
        })
        .route(ROUTE_RECHERCHE, post(relayer_recherche))
}

async fn relayer_regule(
    State(state): State<AppState>,
    route: &'static str,
    entetes: HeaderMap,
    corps: Bytes,
) -> Result<Response, AppError> {
    state.backend.metriques().enregistrer_endpoint(route);

    let Some(modele) = modele_demande(&corps) else {
        let message = "Champ model attendu dans le corps JSON.";
        return Ok((StatusCode::BAD_REQUEST, message).into_response());
    };
    let client = super::client_appelant(&entetes);
    let chemin = route.trim_start_matches("/v1/");

    let resultat = state
        .backend
        .poster_regule(chemin, &modele, &client, corps, true)
        .await;
    repondre(&state, resultat)
}

/// Sans cache : un document ajouté à la collection change la réponse.
async fn relayer_recherche(
    State(state): State<AppState>,
    entetes: HeaderMap,
    corps: Bytes,
) -> Result<Response, AppError> {
    state
        .backend
        .metriques()
        .enregistrer_endpoint(ROUTE_RECHERCHE);
    if let Some(refus) = refus_page_web(&entetes, &Method::POST, ROUTE_RECHERCHE) {
        return Ok(refus);
    }
    let client = super::client_appelant(&entetes);
    let resultat = state
        .backend
        .poster_regule("search", MODELE_RECHERCHE, &client, corps, false)
        .await;
    repondre(&state, resultat)
}

fn repondre(state: &AppState, resultat: anyhow::Result<Bytes>) -> Result<Response, AppError> {
    match resultat {
        Ok(octets) => Ok(([(header::CONTENT_TYPE, "application/json")], octets).into_response()),
        Err(erreur) => {
            super::compter_erreur(state, &erreur);
            Err(AppError(erreur))
        }
    }
}

/// Un navigateur envoie toujours Origin : sans ce refus, un formulaire d'une
/// page tierce pourrait lire ou écrire dans le compte.
fn refus_page_web(entetes: &HeaderMap, methode: &Method, chemin: &str) -> Option<Response> {
    if !entetes.contains_key(header::ORIGIN) {
        return None;
    }
    warn!("🗂️ {} {} refusé : requête d'une page web", methode, chemin);
    let message = "Route du compte Albert fermée aux pages web.";
    Some((StatusCode::FORBIDDEN, message).into_response())
}

async fn relayer_nu(
    State(state): State<AppState>,
    route: &'static str,
    methode: Method,
    OriginalUri(uri): OriginalUri,
    entetes: HeaderMap,
    corps: Bytes,
) -> Result<Response, AppError> {
    state.backend.metriques().enregistrer_endpoint(route);

    let chemin = uri.path();
    if let Some(refus) = refus_page_web(&entetes, &methode, chemin) {
        return Ok(refus);
    }
    if !chemin_sur(chemin) {
        warn!("🗂️ {} {} refusé : chemin avec ..", methode, chemin);
        return Ok((StatusCode::BAD_REQUEST, "Chemin refusé.").into_response());
    }

    let amont = appeler_albert_nu(&state, methode, &uri, &entetes, corps).await?;
    relayer_reponse(amont)
}

/// La requête repart telle quelle vers Albert, avec la clé du proxy.
async fn appeler_albert_nu(
    state: &AppState,
    methode: Method,
    uri: &axum::http::Uri,
    entetes: &HeaderMap,
    corps: Bytes,
) -> Result<reqwest::Response, AppError> {
    let chemin = uri.path();
    let type_contenu = type_de_contenu(entetes);
    let multipart = type_contenu.is_some_and(|valeur| valeur.starts_with("multipart/"));
    let delai = state.backend.delai_relais(multipart);

    let libelle = format!("{} {}", methode, chemin);
    let debut = Instant::now();
    let amont = state
        .backend
        .relayer_brut(
            methode,
            chemin.trim_start_matches("/v1/"),
            uri.query(),
            type_contenu,
            corps,
            delai,
        )
        .await?;
    journaliser_relais(&libelle, &amont, debut);
    Ok(amont)
}

fn type_de_contenu(entetes: &HeaderMap) -> Option<&str> {
    entetes
        .get(header::CONTENT_TYPE)
        .and_then(|valeur| valeur.to_str().ok())
}

/// Ni corps ni requête au journal : ils portent des noms de documents.
fn journaliser_relais(libelle: &str, amont: &reqwest::Response, debut: Instant) {
    info!(
        "🗂️ {} : {} en {:.1} s",
        libelle,
        amont.status().as_u16(),
        debut.elapsed().as_secs_f32()
    );
}

/// Faux si le chemin contient `..`, en clair ou encodé : une fois l'URL
/// normalisée, il sortirait de la table avec la clé du proxy.
fn chemin_sur(chemin: &str) -> bool {
    !chemin.contains("..") && !chemin.to_ascii_lowercase().contains("%2e")
}

/// Le champ `model` du corps JSON, seul lu : le corps repart octet pour octet.
fn modele_demande(corps: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Modele {
        model: String,
    }
    serde_json::from_slice::<Modele>(corps)
        .ok()
        .map(|corps| corps.model)
}

#[cfg(test)]
mod tests;
