//! Endpoint `GET /v1/models` : découverte des modèles Albert par Claude Code.

use super::{AppState, ALIAS_MODELE_ALBERT};
use crate::models::openai::ModelEntry;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::collections::HashSet;
use tracing::info;

/// Liste de repli des alias de modèles Albert pour `GET /v1/models`.
///
/// `/v1/models` interroge Albert et lit le champ `aliases` de chaque modèle.
/// Cette liste ne sert que si cet appel échoue, pour continuer d'exposer les
/// noms courts usuels au sélecteur `/model` de Claude Code.
const MODELES_ALBERT_REPLI: &[&str] = &[
    "openweight-large",
    "openweight-medium",
    "openweight-small",
    "openweight-code",
];

/// Handler pour `GET /v1/models`.
///
/// Alimente la découverte de modèles de Claude Code (activée côté client par
/// `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`). On interroge Albert et, pour
/// chaque modèle de conversation, on expose son alias court (`openweight-*`, lu
/// dans le champ `aliases` de la réponse) sous la forme `anthropic-albert/<alias>` :
/// sans ce préfixe, Claude Code filtrerait l'entrée (il ignore les modèles dont
/// l'id ne commence pas par `claude` ou `anthropic`). Le nom court est renvoyé
/// dans `display_name` pour un affichage propre dans le sélecteur `/model`.
pub(super) async fn models_handler(State(state): State<AppState>) -> Response {
    let alias_modeles: Vec<String> = match state.backend.list_models().await {
        Ok(modeles) => {
            let mut vus = HashSet::new();
            let mut liste = Vec::new();
            for modele in modeles {
                if !est_modele_conversationnel(&modele.model_type) {
                    continue;
                }
                let alias = alias_prefere(&modele);
                // Déduplique au cas où deux entrées partageraient un alias.
                if vus.insert(alias.clone()) {
                    liste.push(alias);
                }
            }
            liste
        }
        Err(e) => {
            tracing::warn!(
                "Impossible de lister les modèles Albert ({:#}). \
                 Liste de repli utilisée.",
                e
            );
            MODELES_ALBERT_REPLI.iter().map(|s| s.to_string()).collect()
        }
    };

    let data: Vec<serde_json::Value> = alias_modeles
        .iter()
        .map(|alias| entree_modele(alias))
        .collect();

    info!("📚 /v1/models: {} modèle(s) exposé(s)", data.len());
    Json(json!({ "data": data, "has_more": false })).into_response()
}

/// Renvoie l'alias à afficher pour un modèle : le premier alias `openweight-*`
/// s'il existe (nom court stable), sinon l'id canonique en dernier recours.
fn alias_prefere(modele: &ModelEntry) -> String {
    modele
        .aliases
        .iter()
        .find(|alias| alias.to_lowercase().starts_with("openweight-"))
        .cloned()
        .unwrap_or_else(|| modele.id.clone())
}

/// Indique si un type de modèle Albert est utilisable en conversation.
///
/// On garde la génération de texte et les modèles multimodaux texte+image ;
/// on écarte les embeddings, le reclassement et la transcription audio.
fn est_modele_conversationnel(type_modele: &str) -> bool {
    matches!(type_modele, "text-generation" | "image-text-to-text")
}

/// Construit une entrée de modèle pour `/v1/models` : id aliasé
/// (`anthropic-albert/<alias>`) et `display_name` = le nom court.
fn entree_modele(alias: &str) -> serde_json::Value {
    json!({
        "type": "model",
        "id": format!("{}{}", ALIAS_MODELE_ALBERT, alias),
        "display_name": alias,
    })
}
