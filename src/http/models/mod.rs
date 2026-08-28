//! Endpoint `GET /v1/models` : découverte des modèles Albert.
//!
//! Sert deux publics. Claude Code, dont la découverte native impose des
//! identifiants préfixés `anthropic-albert/` et le vocabulaire Anthropic
//! (`display_name`). Et les clients OpenAI qui savent lire cet endpoint, comme
//! OpenCode par le plugin `opencode/albert-modeles.js` du dépôt, pour lesquels
//! chaque entrée porte aussi la fenêtre de contexte annoncée par Albert.
//!
//! Albert sert ses identifiants nus ; le préfixe est ajouté ici et retiré à la
//! réception, donc les deux formes marchent. `ANTHROPIC_MODELES_PREFIXE=false`
//! l'enlève de la liste annoncée.

use super::{AppState, ALIAS_MODELE_ALBERT};
use crate::backend::albert_client::ModeleDeclare;
use crate::models::openai::ModelEntry;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use tracing::info;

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

    let prefixe = prefixe(&state);
    let data: Vec<serde_json::Value> = modeles_exposes(&state)
        .await
        .iter()
        .map(|m| entree_modele(prefixe, &m.alias, &m.noms_amont, m.fenetre))
        .collect();

    info!("📚 /v1/models: {} modèle(s) exposé(s)", data.len());
    Json(json!({ "data": data, "has_more": false })).into_response()
}

/// Handler pour `GET /api/v1/models`, la forme native de LM Studio.
///
/// Crush ne lit pas `max_context_length` sur `/v1/models` : sa découverte
/// openai-compat n'y décode que `id`, `object`, `created` et `owned_by`. Il la
/// lit sur cette route, à condition d'être déclaré avec `--type lmstudio`.
/// Sans elle, ses modèles arrivent avec une fenêtre nulle et il désactive sa
/// compaction automatique, en silence.
pub(super) async fn api_models_handler(State(state): State<AppState>) -> Response {
    state
        .backend
        .metriques()
        .enregistrer_endpoint("/api/v1/models");

    let prefixe = prefixe(&state);
    let models: Vec<serde_json::Value> = modeles_exposes(&state)
        .await
        .iter()
        .map(|m| entree_lmstudio(prefixe, m))
        .collect();

    info!("📚 /api/v1/models: {} modèle(s) exposé(s)", models.len());
    Json(json!({ "models": models })).into_response()
}

/// Préfixe à poser devant les alias, vide s'il est désactivé.
fn prefixe(state: &AppState) -> &'static str {
    if state.anthropic_modeles_prefixe {
        ALIAS_MODELE_ALBERT
    } else {
        ""
    }
}

/// Un modèle de conversation tel que les deux endpoints l'exposent.
struct ModeleExpose {
    alias: String,
    fenetre: Option<u32>,
    /// Vrai pour les modèles qui acceptent une image en entrée.
    vision: bool,
    /// Les noms qu'Albert donne au modèle, son identifiant complet compris.
    ///
    /// Annoncés dans `aliases` pour qu'un client puisse apparier ce modèle avec
    /// les événements de `/v1/me/usage`, qui portent l'identifiant amont et non
    /// l'alias servi ici.
    noms_amont: Vec<String>,
}

/// Interroge Albert et retient ses modèles de conversation, sous leur alias
/// court. En cas d'échec, rend le dernier état connu, sinon rien.
async fn modeles_exposes(state: &AppState) -> Vec<ModeleExpose> {
    let modeles = match state.backend.list_models().await {
        Ok(modeles) => modeles,
        Err(e) => {
            // Repli sur le dernier chargement réussi : de vrais modèles, avec
            // leurs fenêtres. Couvre le hoquet réseau passager.
            let connus = state.backend.instantane_fenetres();
            if !connus.is_empty() {
                tracing::warn!(
                    "Impossible de lister les modèles Albert ({:#}). \
                     Dernier état connu servi ({} modèle(s)).",
                    e,
                    connus.len()
                );
                return repli_depuis_table(connus);
            }

            // Rien en cache : ne rien annoncer. Une liste inventée ferait
            // démarrer une session qui échouera au premier message, alors
            // qu'Albert est le seul backend. Mieux vaut que le client refuse
            // tout de suite.
            tracing::warn!(
                "Impossible de lister les modèles Albert ({:#}), \
                 et aucun chargement n'a abouti. Aucun modèle annoncé.",
                e
            );
            return Vec::new();
        }
    };

    // La table peut tenir une fenêtre plus étroite que celle qu'Albert déclare
    // ici, apprise d'un refus. Annoncer la valeur déclarée laisserait le client
    // se configurer sur une limite qui le refusera.
    let corrigees = fenetres_connues(state.backend.instantane_fenetres());

    let mut vus = HashSet::new();
    let mut liste = Vec::new();
    for modele in modeles {
        if !est_modele_conversationnel(&modele.model_type) {
            continue;
        }
        let corrigee = std::iter::once(&modele.id)
            .chain(modele.aliases.iter())
            .find_map(|nom| corrigees.get(nom).copied());
        let alias = alias_prefere(&modele);
        // Déduplique au cas où deux entrées partageraient un alias.
        if vus.insert(alias.clone()) {
            liste.push(ModeleExpose {
                alias,
                fenetre: plafonner(modele.max_context_length, corrigee),
                vision: est_modele_vision(&modele.model_type),
                noms_amont: std::iter::once(modele.id.clone())
                    .chain(modele.aliases.iter().cloned())
                    .collect(),
            });
        }
    }
    liste
}

/// Aplatit la table des fenêtres en `nom -> fenêtre`, tous les noms d'un modèle
/// menant à la même valeur.
fn fenetres_connues(connus: Vec<ModeleDeclare>) -> HashMap<String, u32> {
    let mut connues = HashMap::new();
    for declare in connus {
        for nom in declare.autres_noms {
            connues.insert(nom, declare.fenetre);
        }
        connues.insert(declare.nom, declare.fenetre);
    }
    connues
}

/// Retient la plus petite des deux fenêtres, celle qu'Albert déclare et celle
/// que la table tient pour vraie.
///
/// Sans valeur déclarée, la table sert de repli ; sans table, la déclaration
/// reste seule.
fn plafonner(declaree: Option<u32>, connue: Option<u32>) -> Option<u32> {
    match (declaree, connue) {
        (Some(declaree), Some(connue)) => Some(declaree.min(connue)),
        (declaree, connue) => declaree.or(connue),
    }
}

/// Convertit le dernier état connu de la table des fenêtres en modèles exposés.
///
/// La table ne retient pas la modalité : `vision` est annoncé à faux. Un client
/// qui envoie quand même une image se fera refuser par Albert, ce qui vaut
/// mieux qu'une capacité annoncée puis démentie.
fn repli_depuis_table(connus: Vec<ModeleDeclare>) -> Vec<ModeleExpose> {
    connus
        .into_iter()
        .map(|declare| ModeleExpose {
            alias: declare.nom,
            fenetre: Some(declare.fenetre),
            vision: false,
            noms_amont: declare.autres_noms,
        })
        .collect()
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
pub(crate) fn est_modele_conversationnel(type_modele: &str) -> bool {
    matches!(type_modele, "text-generation" | "image-text-to-text")
}

/// Indique si un type de modèle Albert accepte une image en entrée.
pub(crate) fn est_modele_vision(type_modele: &str) -> bool {
    type_modele == "image-text-to-text"
}

/// Construit une entrée de modèle pour `/v1/models` : id aliasé
/// (`anthropic-albert/<alias>`), `display_name` = le nom court, et la fenêtre
/// de contexte quand Albert la déclare.
///
/// `aliases` annonce la forme nue de l'id, que `/v1/chat/completions` accepte
/// aussi. Un client écrit pour Albert reconnaît ses modèles par ce champ, le
/// `type` étant pris par le vocabulaire Anthropic.
///
/// `max_context_length` reprend le nom du champ d'Albert plutôt que d'en
/// inventer un. Claude Code l'ignore, les champs inconnus ne le gênant pas,
/// mais un client qui découvre les modèles par cet endpoint en a besoin :
/// sans elle, il ne peut pas gérer le remplissage du contexte. C'est le cas du
/// plugin de découverte d'OpenCode (voir `docs/clients/opencode.md`).
fn entree_modele(
    prefixe: &str,
    alias: &str,
    noms_amont: &[String],
    fenetre_contexte: Option<u32>,
) -> serde_json::Value {
    // L'alias d'abord, puis les noms d'Albert que la liste n'a pas déjà. Un
    // client qui apparie `/v1/me/usage`, dont les événements portent
    // l'identifiant amont, ne trouve le modèle que par ce champ.
    let mut noms = vec![alias.to_string()];
    for nom in noms_amont {
        if !noms.iter().any(|connu| connu.eq_ignore_ascii_case(nom)) {
            noms.push(nom.clone());
        }
    }

    let mut entree = json!({
        "type": "model",
        "id": format!("{}{}", prefixe, alias),
        "display_name": alias,
        "aliases": noms,
    });

    // Champ omis plutôt que nul quand Albert ne déclare pas de fenêtre : un
    // consommateur distingue ainsi "inconnue" de "déclarée à zéro".
    if let Some(fenetre) = fenetre_contexte {
        entree["max_context_length"] = json!(fenetre);
    }

    entree
}

/// Construit une entrée au format LM Studio.
///
/// La clé reprend l'identifiant servi par `/v1/models`, préfixe compris :
/// l'enrichisseur de Crush apparie les deux listes sur cet identifiant exact,
/// et une clé sans préfixe ne serait jamais reconnue.
fn entree_lmstudio(prefixe: &str, modele: &ModeleExpose) -> serde_json::Value {
    let mut entree = json!({
        "key": format!("{}{}", prefixe, modele.alias),
        "display_name": modele.alias,
        "capabilities": { "vision": modele.vision },
    });

    if let Some(fenetre) = modele.fenetre {
        entree["max_context_length"] = json!(fenetre);
    }

    entree
}

#[cfg(test)]
mod tests;
