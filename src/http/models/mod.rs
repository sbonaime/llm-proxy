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
use crate::backend::albert_client::{nom_affiche, ModeleDeclare};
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
        .map(|m| entree_modele(prefixe_du_modele(prefixe, m), m))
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
        // Conversation seulement : cette liste remplit des sélecteurs de chat,
        // où un modèle de transcription casserait au premier message.
        .filter(|m| est_modele_conversationnel(&m.model_type))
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

/// Un modèle tel que les deux endpoints l'exposent.
struct ModeleExpose {
    alias: String,
    fenetre: Option<u32>,
    /// Type déclaré par Albert (`text-generation`, `image-text-to-text`,
    /// `automatic-speech-recognition`), vide s'il vient du repli. Servi tel
    /// quel : le champ `type` de l'entrée est pris par le mot Anthropic.
    model_type: String,
    /// Les noms qu'Albert donne au modèle, son identifiant complet compris.
    ///
    /// Annoncés dans `aliases` pour qu'un client puisse filtrer `/v1/usage` :
    /// Albert n'y accepte que le nom de routeur, pas l'alias servi ici.
    noms_amont: Vec<String>,
}

/// Interroge Albert et retient ses modèles servis par le proxy, sous leur alias
/// court. En cas d'échec, rend le dernier état connu, sinon rien.
async fn modeles_exposes(state: &AppState) -> Vec<ModeleExpose> {
    let modeles = match state.backend.list_models().await {
        Ok(modeles) => modeles,
        Err(erreur) => return repli_sur_echec(state, &erreur),
    };

    // La table peut tenir une fenêtre plus étroite que celle qu'Albert déclare
    // ici, apprise d'un refus. Annoncer la valeur déclarée laisserait le client
    // se configurer sur une limite qui le refusera.
    let corrigees = fenetres_connues(state.backend.instantane_fenetres());
    exposer(modeles, &corrigees)
}

/// Ce que `/v1/models` annonce quand Albert ne répond pas.
fn repli_sur_echec(state: &AppState, erreur: &anyhow::Error) -> Vec<ModeleExpose> {
    // Repli sur le dernier chargement réussi : de vrais modèles, avec
    // leurs fenêtres. Couvre le hoquet réseau passager.
    let connus = state.backend.instantane_fenetres();
    if !connus.is_empty() {
        tracing::warn!(
            "Impossible de lister les modèles Albert ({:#}). \
             Dernier état connu servi ({} modèle(s)).",
            erreur,
            connus.len()
        );
        return repli_depuis_table(connus);
    }

    // Rien en cache : ne rien annoncer. Une liste inventée ferait démarrer une
    // session vouée à échouer au premier message, Albert étant le seul
    // backend ; mieux vaut que le client refuse tout de suite.
    tracing::warn!(
        "Impossible de lister les modèles Albert ({:#}), \
         et aucun chargement n'a abouti. Aucun modèle annoncé.",
        erreur
    );
    Vec::new()
}

/// Les modèles servis, sous leur alias court, fenêtre corrigée par la table.
fn exposer(modeles: Vec<ModelEntry>, corrigees: &HashMap<String, u32>) -> Vec<ModeleExpose> {
    let mut vus = HashSet::new();
    let mut liste = Vec::new();
    for modele in modeles {
        if !est_modele_servi(&modele.model_type) {
            continue;
        }
        let corrigee = std::iter::once(&modele.id)
            .chain(modele.aliases.iter())
            .find_map(|nom| corrigees.get(nom).copied());
        let alias = nom_affiche(&modele);
        // Déduplique au cas où deux entrées partageraient un alias.
        if vus.insert(alias.clone()) {
            liste.push(ModeleExpose {
                alias,
                fenetre: plafonner(modele.max_context_length, corrigee),
                model_type: modele.model_type.clone(),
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
        let Some(fenetre) = declare.fenetre else {
            continue;
        };
        for nom in declare.autres_noms {
            connues.insert(nom, fenetre);
        }
        connues.insert(declare.nom, fenetre);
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
/// Le type est celui qu'Albert a déclaré au dernier chargement : sans lui, un
/// client en coupure proposait embeddings, rerank et audio dans son menu.
fn repli_depuis_table(connus: Vec<ModeleDeclare>) -> Vec<ModeleExpose> {
    connus
        .into_iter()
        .map(|declare| ModeleExpose {
            alias: declare.nom,
            fenetre: declare.fenetre,
            model_type: declare.model_type,
            noms_amont: declare.autres_noms,
        })
        .collect()
}

/// Indique si un type de modèle Albert est utilisable en conversation.
///
/// On garde la génération de texte et les modèles multimodaux texte+image ;
/// on écarte les embeddings, le reclassement et la transcription audio.
pub(crate) fn est_modele_conversationnel(type_modele: &str) -> bool {
    matches!(type_modele, "text-generation" | "image-text-to-text")
}

/// Modèles d'Albert qui lisent une image, mesurés les 2026-11-10 et 2026-12-02.
///
/// Depuis septembre 2026, Albert les déclare tous `text-generation` : le type
/// ne dit plus rien. À retirer quand le proxy lira `input_modalities`
/// (OpenGateLLM, issue 641).
const MODELES_VISION: &[&str] = &[
    "gemma-4-31b-it",
    "mistral-small-3-2-24b-instruct-2506",
    "ministral-3-8b-instruct-2512",
    "lightonocr-3-4b",
];

/// Modèles dont la doc Albert annonce la capacité Reasoning (page
/// « Modèles disponibles »). Le type étant `text-generation` pour tous,
/// le matching se fait sur les noms uniquement, alias compris.
const MODELES_RAISONNEMENT: &[&str] = &[
    "gemma-4-31b-it",        // alias openweight-medium
    "deepseek-v4-flash",     // ids/alias : deepseek-v4-flash-0731, openweight-code
    "deepseek-v4-flash-0731",
    "gpt-oss-120b",          // alias openweight-large
    "mistral-medium-3-5",
];

/// Modèles dont la doc Albert annonce Function calling / Tool calling.
const MODELES_TOOL_CALL: &[&str] = &[
    "gemma-4-31b-it",
    "deepseek-v4-flash",
    "deepseek-v4-flash-0731",
    "gpt-oss-120b",
    "mistral-medium-3-5",
    "ministral-3-8b-instruct-2512", // alias openweight-small : tool call oui, reasoning non
];

/// Indique si un modèle Albert accepte une image en entrée, d'après son type
/// ou l'un de ses noms.
pub(crate) fn est_modele_vision(type_modele: &str, noms: &[String]) -> bool {
    type_modele == "image-text-to-text"
        || noms
            .iter()
            .any(|nom| MODELES_VISION.contains(&nom.as_str()))
}

/// Indique si un modèle Albert sait raisonner (thinking), d'après ses noms.
pub(crate) fn est_modele_raisonnement(noms: &[String]) -> bool {
    noms.iter()
        .any(|nom| MODELES_RAISONNEMENT.contains(&nom.as_str()))
}

/// Indique si un modèle Albert sait appeler des outils, d'après ses noms.
pub(crate) fn est_modele_outils(noms: &[String]) -> bool {
    noms.iter()
        .any(|nom| MODELES_TOOL_CALL.contains(&nom.as_str()))
}
/// Indique si un type de modèle Albert transcrit de l'audio.
pub(crate) fn est_modele_transcription(type_modele: &str) -> bool {
    type_modele == "automatic-speech-recognition"
}

/// Indique si le proxy sert ce type de modèle, sur une route ou une autre.
///
/// Embeddings et reclassement : types mesurés sur Albert le 13 septembre 2026.
fn est_modele_servi(type_modele: &str) -> bool {
    est_modele_conversationnel(type_modele)
        || est_modele_transcription(type_modele)
        || matches!(
            type_modele,
            "text-embeddings-inference" | "text-classification"
        )
}

/// Le préfixe à poser devant ce modèle : aucun s'il ne converse pas.
///
/// Le préfixe fait entrer le modèle dans le sélecteur de Claude Code. Servi nu,
/// un modèle de transcription en reste dehors, là où il n'a rien à faire.
fn prefixe_du_modele<'a>(prefixe: &'a str, modele: &ModeleExpose) -> &'a str {
    if est_modele_conversationnel(&modele.model_type) {
        prefixe
    } else {
        ""
    }
}

/// Construit une entrée de modèle pour `/v1/models` : id aliasé
/// (`anthropic-albert/<alias>`), `display_name` = le nom court et la fenêtre
/// de contexte quand Albert la déclare.
///
/// `aliases` annonce la forme nue de l'id, que `/v1/chat/completions` accepte
/// aussi. Un client écrit pour Albert reconnaît ses modèles par ce champ, le
/// `type` étant pris par le vocabulaire Anthropic.
///
/// `model_type` rend le type Albert, faute de pouvoir le mettre dans `type`.
/// Un client qui choisit son modèle par sa nature (OCR, transcription) le lit
/// là ; c'est le cas d'albert-atelier.
///
/// `max_context_length` reprend le nom du champ d'Albert plutôt que d'en
/// inventer un. Claude Code l'ignore, les champs inconnus ne le gênant pas,
/// mais un client qui découvre les modèles par cet endpoint en a besoin :
/// sans elle, il ne peut pas gérer le remplissage du contexte. C'est le cas du
/// plugin de découverte d'OpenCode (voir `docs/clients/opencode.md`).
fn entree_modele(prefixe: &str, modele: &ModeleExpose) -> serde_json::Value {
    let mut entree = json!({
        "type": "model",
        "id": format!("{}{}", prefixe, modele.alias),
        "display_name": modele.alias,
        "aliases": noms_annonces(modele),
    });

    // Champ omis plutôt que nul quand Albert ne déclare pas de fenêtre : un
    // consommateur distingue ainsi "inconnue" de "déclarée à zéro".
    if let Some(fenetre) = modele.fenetre {
        entree["max_context_length"] = json!(fenetre);
    }

    // Omis de même quand le type est inconnu, c'est-à-dire sur le repli.
    if !modele.model_type.is_empty() {
        entree["model_type"] = json!(modele.model_type);
    }

    // Capacités du modèle, d'après ses noms (id + alias) : un client qui
    // découvre les modèles ici sait s'il peut raisonner ou appeler des outils.
    entree["capabilities"] = json!({
        "vision": est_modele_vision(&modele.model_type, &modele.noms_amont),
        "reasoning": est_modele_raisonnement(&modele.noms_amont),
        "tool_call": est_modele_outils(&modele.noms_amont),
    });


    entree
}

/// L'alias d'abord, puis les noms d'Albert que la liste n'a pas déjà.
///
/// Un client qui filtre `/v1/usage`, où Albert n'accepte que le nom de
/// routeur, ne trouve ce nom que dans ce champ.
fn noms_annonces(modele: &ModeleExpose) -> Vec<String> {
    let mut noms = vec![modele.alias.clone()];
    for nom in &modele.noms_amont {
        if !noms.iter().any(|connu| connu.eq_ignore_ascii_case(nom)) {
            noms.push(nom.clone());
        }
    }
    noms
}

/// Construit une entrée au format LM Studio.
///
/// La clé reprend l'identifiant servi par `/v1/models`, préfixe compris :
/// l'enrichisseur de Crush apparie les deux listes sur cet identifiant exact
/// et une clé sans préfixe ne serait jamais reconnue.
fn entree_lmstudio(prefixe: &str, modele: &ModeleExpose) -> serde_json::Value {
    let mut entree = json!({
        "key": format!("{}{}", prefixe, modele.alias),
        "display_name": modele.alias,
        "capabilities": { 
            "vision": est_modele_vision(&modele.model_type, &modele.noms_amont),
            "reasoning": est_modele_raisonnement(&modele.noms_amont),
            "tool_call": est_modele_outils(&modele.noms_amont)
        },
    });

    if let Some(fenetre) = modele.fenetre {
        entree["max_context_length"] = json!(fenetre);
    }

    entree
}

#[cfg(test)]
mod tests;
