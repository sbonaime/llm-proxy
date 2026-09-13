//! Jeton partagé sur les routes de l'API (`PROXY_API_KEY`).
//!
//! Absent, aucun contrôle. Présent, chaque appel venu du réseau doit le
//! présenter. Les pairs de la boucle locale passent sans.

use super::AppState;
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::net::SocketAddr;

/// Les jetons que le client présente, sans leur préfixe, au plus deux.
///
/// Les clients OpenAI envoient `Authorization: Bearer`, Claude Code envoie
/// `x-api-key`. Les deux sont lus.
fn jetons_presentes(entetes: &HeaderMap) -> Vec<&[u8]> {
    let mut candidats = Vec::new();
    if let Some(valeur) = entetes.get(header::AUTHORIZATION) {
        let octets = valeur.as_bytes();
        // Le schéma est insensible à la casse (RFC 7235), le jeton non.
        if octets.len() > 7 && octets[..7].eq_ignore_ascii_case(b"Bearer ") {
            candidats.push(&octets[7..]);
        }
    }
    if let Some(valeur) = entetes.get("x-api-key") {
        candidats.push(valeur.as_bytes());
    }
    candidats
}

/// Comparaison à temps constant.
fn jeton_valide(attendu: &[u8], presente: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    bool::from(attendu.ct_eq(presente))
}

/// Refuse les requêtes sans jeton valide quand `PROXY_API_KEY` est configurée.
///
/// Les pairs de la boucle locale passent sans : les pages locales appellent ces
/// routes depuis le navigateur, sans en-tête.
pub(super) async fn verifier_jeton(
    State(state): State<AppState>,
    ConnectInfo(pair): ConnectInfo<SocketAddr>,
    requete: Request,
    next: Next,
) -> Response {
    let Some(attendu) = state.proxy_api_key.as_deref() else {
        return next.run(requete).await;
    };
    if pair.ip().is_loopback() {
        return next.run(requete).await;
    }

    let accepte = jetons_presentes(requete.headers())
        .iter()
        .any(|presente| jeton_valide(attendu.as_bytes(), presente));
    if accepte {
        return next.run(requete).await;
    }
    refus_jeton(&requete, pair)
}

/// Absent ou faux : même réponse et la valeur reçue n'est pas journalisée.
fn refus_jeton(requete: &Request, pair: SocketAddr) -> Response {
    let agent = requete
        .headers()
        .get(header::USER_AGENT)
        .and_then(|valeur| valeur.to_str().ok())
        .unwrap_or("inconnu");
    tracing::warn!(
        "🔐 Jeton refusé sur {} depuis {} ({})",
        requete.uri().path(),
        pair,
        agent
    );

    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        "Jeton d'accès requis (PROXY_API_KEY).\n",
    )
        .into_response()
}

#[cfg(test)]
mod tests;
