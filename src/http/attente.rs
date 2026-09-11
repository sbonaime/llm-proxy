//! Route `GET /proxy/attente?model=X` : les attentes de quota sur un modèle.
//!
//! Pour un client qui affiche un décompte pendant qu'une requête attend. Hors
//! de `/v1`, pour ne pas croiser une future route d'Albert.

use super::{AppState, ALIAS_MODELE_ALBERT};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

#[derive(serde::Deserialize)]
pub(super) struct Parametres {
    model: String,
}

/// Handler pour `GET /proxy/attente`.
///
/// Non compté dans les métriques : un client l'interroge chaque seconde.
pub(super) async fn attente_handler(
    State(state): State<AppState>,
    Query(parametres): Query<Parametres>,
) -> Response {
    // Comme les routes de conversation : un client peut reprendre l'id de /v1/models.
    let modele = parametres
        .model
        .strip_prefix(ALIAS_MODELE_ALBERT)
        .unwrap_or(&parametres.model);
    match state.backend.attente_modele(modele) {
        Some(vue) => Json(vue).into_response(),
        None => (StatusCode::NOT_FOUND, "Modèle inconnu d'Albert.").into_response(),
    }
}
