//! Endpoint `GET /v1/models` : découverte des modèles Albert.
//!
//! Sert deux publics. Claude Code, dont la découverte native impose des
//! identifiants préfixés `anthropic-albert/` et le vocabulaire Anthropic
//! (`display_name`). Et les clients OpenAI qui savent lire cet endpoint, comme
//! OpenCode par le plugin `opencode/albert-modeles.js` du dépôt, pour lesquels
//! chaque entrée porte aussi la fenêtre de contexte annoncée par Albert.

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
    state.backend.metriques().enregistrer_endpoint("/v1/models");

    // Alias court et fenêtre de contexte, quand Albert la déclare.
    let alias_modeles: Vec<(String, Option<u32>)> = match state.backend.list_models().await {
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
                    liste.push((alias, modele.max_context_length));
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
            MODELES_ALBERT_REPLI
                .iter()
                .map(|s| (s.to_string(), None))
                .collect()
        }
    };

    let data: Vec<serde_json::Value> = alias_modeles
        .iter()
        .map(|(alias, fenetre)| entree_modele(alias, *fenetre))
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
/// (`anthropic-albert/<alias>`), `display_name` = le nom court, et la fenêtre
/// de contexte quand Albert la déclare.
///
/// `max_context_length` reprend le nom du champ d'Albert plutôt que d'en
/// inventer un. Claude Code l'ignore, les champs inconnus ne le gênant pas,
/// mais un client qui découvre les modèles par cet endpoint en a besoin :
/// sans elle, il ne peut pas gérer le remplissage du contexte. C'est le cas du
/// plugin de découverte d'OpenCode (voir `docs/clients/opencode.md`).
fn entree_modele(alias: &str, fenetre_contexte: Option<u32>) -> serde_json::Value {
    let mut entree = json!({
        "type": "model",
        "id": format!("{}{}", ALIAS_MODELE_ALBERT, alias),
        "display_name": alias,
    });

    // Champ omis plutôt que nul quand Albert ne déclare pas de fenêtre : un
    // consommateur distingue ainsi "inconnue" de "déclarée à zéro".
    if let Some(fenetre) = fenetre_contexte {
        entree["max_context_length"] = json!(fenetre);
    }

    entree
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entree_modele_expose_la_fenetre_de_contexte() {
        let entree = entree_modele("openweight-code-2", Some(393_216));
        assert_eq!(entree["id"], "anthropic-albert/openweight-code-2");
        assert_eq!(entree["display_name"], "openweight-code-2");
        assert_eq!(entree["max_context_length"], 393_216);
    }

    #[test]
    fn entree_modele_omet_la_fenetre_inconnue() {
        let entree = entree_modele("openweight-large", None);
        assert!(
            entree.get("max_context_length").is_none(),
            "la fenêtre inconnue doit être absente, pas nulle : {}",
            entree
        );
    }

    #[test]
    fn alias_prefere_retient_l_alias_court() {
        let modele = ModelEntry {
            id: "deepseek-ai/DeepSeek-V4-Flash".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![
                "deepseek-v4-flash".to_string(),
                "openweight-code-2".to_string(),
            ],
            max_context_length: Some(393_216),
        };
        assert_eq!(alias_prefere(&modele), "openweight-code-2");
    }

    #[test]
    fn alias_prefere_retombe_sur_l_id() {
        let modele = ModelEntry {
            id: "albert-large".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: None,
        };
        assert_eq!(alias_prefere(&modele), "albert-large");
    }
}
