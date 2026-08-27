//! Routes `GET /v1/me/info` et `GET /v1/me/usage` : relais du compte Albert.
//!
//! Le proxy ne fabrique rien ici, il repasse le plat. Un client pointé sur le
//! proxy au lieu d'Albert perdait l'accès aux limites et à la consommation de
//! son compte, faute d'avoir une seconde paire clé plus URL sous la main.
//!
//! Le corps repart tel quel, sans filtrage : la parité avec l'accès direct est
//! le but, et une variante amputée obligerait chaque client à connaître deux
//! formes de réponse.
//!
//! Deux conséquences à connaître, acceptées en connaissance de cause :
//! - l'appel part avec `ALBERT_API_KEY`, celle du proxy, et non celle que le
//!   client présente. Un `Authorization` entrant sert au contrôle d'accès du
//!   proxy s'il y en a un, il n'est jamais relayé ;
//! - ces routes portent le CORS permissif de `routes_api`, donc toute page web
//!   ouverte dans le navigateur peut lire l'adresse électronique, les quotas et
//!   les coûts du compte. C'est l'écart assumé pour rendre la parité aux
//!   extensions de navigateur.

use super::anthropic::passthrough::relayer_reponse;
use super::{AppError, AppState};
use axum::{extract::RawQuery, extract::State, response::Response};

/// Handler pour `GET /v1/me/info`.
pub(super) async fn info_handler(
    State(state): State<AppState>,
    RawQuery(requete): RawQuery,
) -> Result<Response, AppError> {
    relayer(&state, "/v1/me/info", requete).await
}

/// Handler pour `GET /v1/me/usage`.
///
/// La chaîne de requête est transmise : cette route est paginée côté Albert
/// (`limit`, 10 par défaut et 100 au plus, puis `offset`), et un client qui
/// reconstitue sa journée doit pouvoir la parcourir.
pub(super) async fn usage_handler(
    State(state): State<AppState>,
    RawQuery(requete): RawQuery,
) -> Result<Response, AppError> {
    relayer(&state, "/v1/me/usage", requete).await
}

/// Relaie une route du compte et compte l'appel dans les métriques.
///
/// `route` sert d'étiquette de compteur, d'où le `'static` : les étiquettes
/// nomment un endpoint, elles n'embarquent jamais de valeur variable.
async fn relayer(
    state: &AppState,
    route: &'static str,
    requete: Option<String>,
) -> Result<Response, AppError> {
    state.backend.metriques().enregistrer_endpoint(route);

    let chemin = route.trim_start_matches("/v1/");
    let amont = state.backend.get_compte(chemin, requete.as_deref()).await?;
    relayer_reponse(amont)
}
