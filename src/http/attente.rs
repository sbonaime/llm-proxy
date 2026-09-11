//! Route `GET /proxy/attente?model=X` : les attentes de quota sur un modèle.
//!
//! Pour un client qui affiche un décompte pendant qu'une requête attend. Hors
//! de `/v1`, pour ne pas croiser une future route d'Albert.

use super::AppState;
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
    match state.backend.attente_modele(&parametres.model) {
        Some(vue) => Json(vue).into_response(),
        None => (StatusCode::NOT_FOUND, "Modèle inconnu d'Albert.").into_response(),
    }
}
