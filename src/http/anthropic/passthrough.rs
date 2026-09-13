//! Relais vers l'API Anthropic réelle, quand `PASSTHROUGH_ENABLED=true` et que
//! le modèle demandé porte le préfixe configuré. Le corps repart tel quel, en
//! flux, sans passer par la traduction ni par les correcteurs.

use crate::backend::anthropic_client::AnthropicBackend;
use crate::http::AppError;
use axum::{
    http::{header, HeaderMap, StatusCode},
    response::Response,
};
use bytes::Bytes;

/// Relaie une requête vers l'API Anthropic réelle et renvoie sa réponse au
/// client, en flux, sans la modifier.
pub(super) async fn passthrough_messages(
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
pub(in crate::http) fn relayer_reponse(
    reponse_amont: reqwest::Response,
) -> Result<Response, AppError> {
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
    builder = recopier_entetes_utiles(builder, reponse_amont.headers());

    // Body::from_stream relaie le corps morceau par morceau : le streaming de
    // Claude est ainsi préservé de bout en bout.
    let corps = axum::body::Body::from_stream(reponse_amont.bytes_stream());
    let reponse = builder
        .body(corps)
        .map_err(|e| anyhow::anyhow!("Erreur de relais de la réponse Anthropic : {}", e))?;
    Ok(reponse)
}

/// Relaie les en-têtes utiles au client : Retry-After et les quotas
/// anthropic-ratelimit-* lui permettent de calculer son backoff sur un 429,
/// x-request-id sert au diagnostic. Sans eux, une réponse 429 relayée serait
/// inexploitable côté client.
fn recopier_entetes_utiles(
    mut builder: axum::http::response::Builder,
    entetes_amont: &reqwest::header::HeaderMap,
) -> axum::http::response::Builder {
    for (nom, valeur) in entetes_amont {
        let nom_minuscule = nom.as_str().to_ascii_lowercase();
        let a_relayer = nom_minuscule == "retry-after"
            || nom_minuscule == "x-request-id"
            || nom_minuscule.starts_with("anthropic-ratelimit");
        if a_relayer {
            builder = builder.header(nom.as_str(), valeur.clone());
        }
    }
    builder
}

/// Lit un en-tête HTTP sous forme de chaîne, s'il est présent et lisible.
pub(super) fn valeur_entete(headers: &HeaderMap, nom: &str) -> Option<String> {
    headers
        .get(nom)
        .and_then(|valeur| valeur.to_str().ok())
        .map(|s| s.to_string())
}
