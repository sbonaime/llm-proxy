//! Relais du reste de l'API Albert : un client RAG n'a qu'une base_url.
//!
//! Embeddings et rerank passent par le régulateur comme le chat. Collections,
//! documents, chunks et recherche repartent tels quels, sans CORS.

use super::anthropic::passthrough::relayer_reponse;
use super::audio::TAILLE_MAX_AUDIO;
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
const RELAIS: [(&str, Famille); 6] = [
    ("/v1/embeddings", Famille::Regule),
    ("/v1/rerank", Famille::Regule),
    ("/v1/collections", Famille::Nu),
    ("/v1/documents", Famille::Nu),
    ("/v1/chunks", Famille::Nu),
    ("/v1/search", Famille::Nu),
];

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

/// L'état du compte, monté sans CORS : une page web ne doit pas pouvoir
/// effacer une collection.
pub(super) fn routes_nues() -> Router<AppState> {
    RELAIS
        .iter()
        .filter(|(_, famille)| *famille == Famille::Nu)
        .fold(Router::new(), |routeur, (route, _)| {
            let route: &'static str = route;
            let handler = move |state, methode, uri, entetes, corps| {
                relayer_nu(state, route, methode, uri, entetes, corps)
            };
            let methodes = any(handler).layer(DefaultBodyLimit::max(TAILLE_MAX_AUDIO));
            routeur
                .route(route, methodes.clone())
                .route(&format!("{route}/{{*reste}}"), methodes)
        })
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
        .poster_regule(chemin, &modele, &client, corps)
        .await;
    match resultat {
        Ok(octets) => Ok(([(header::CONTENT_TYPE, "application/json")], octets).into_response()),
        Err(erreur) => {
            super::compter_erreur(&state, &erreur);
            Err(AppError(erreur))
        }
    }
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

    // Un navigateur envoie toujours Origin : sans ce refus, un formulaire
    // d'une page tierce pourrait écrire dans le compte.
    let chemin = uri.path();
    if entetes.contains_key(header::ORIGIN) {
        warn!("🗂️ {} {} refusé : requête d'une page web", methode, chemin);
        let message = "Route du compte Albert fermée aux pages web.";
        return Ok((StatusCode::FORBIDDEN, message).into_response());
    }
    if !chemin_sur(chemin) {
        warn!("🗂️ {} {} refusé : chemin avec ..", methode, chemin);
        return Ok((StatusCode::BAD_REQUEST, "Chemin refusé.").into_response());
    }

    let type_contenu = entetes
        .get(header::CONTENT_TYPE)
        .and_then(|valeur| valeur.to_str().ok());
    let multipart = type_contenu.is_some_and(|valeur| valeur.starts_with("multipart/"));
    let delai = state.backend.delai_relais(multipart);

    // Ni corps ni requête au journal : ils portent des noms de documents.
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
    info!(
        "🗂️ {} : {} en {:.1} s",
        libelle,
        amont.status().as_u16(),
        debut.elapsed().as_secs_f32()
    );
    relayer_reponse(amont)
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
