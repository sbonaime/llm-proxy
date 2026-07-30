//! # Préparation d'une requête pour Albert
//!
//! Deux étapes séparent la requête reçue du client de celle qu'Albert accepte :
//! la normalisation du couple `tools` / `tool_choice`, dont Albert a une lecture
//! plus stricte que la spécification OpenAI, et la mise en forme du corps, qui
//! coupe le flux et sérialise le tout.
//!
//! Les adaptations de messages, elles, vivent dans
//! [`super::message_sanitize`] : ce module ne fait que les enchaîner.

use super::message_sanitize::{bridge_tool_to_user, fold_inline_system, sanitize_message};
use crate::models::openai::{ChatCompletionRequest, ToolChoice};
use anyhow::{Context, Result};

/// Applique à la requête les adaptations exigées par Albert, puis la sérialise.
///
/// Le flux est coupé ici : le proxy interroge Albert en une seule réponse, dont
/// il a besoin entière pour corriger les appels d'outils avant de la reconvertir
/// en SSE pour le client.
pub(super) fn preparer_corps(
    request: &mut ChatCompletionRequest,
    url: &str,
) -> Result<bytes::Bytes> {
    request.stream = Some(false);

    // `stream_options` n'a de sens qu'avec `stream: true`, et la spécification
    // OpenAI la refuse dans le cas contraire. Le champ traverse le proxy par le
    // fourre-tout des champs inconnus, alors que le flux vers Albert vient
    // d'être coupé juste au-dessus : on l'écarte par précaution, sans attendre
    // de savoir si Albert la tolère, un client qui demande `include_usage`
    // n'ayant de toute façon aucun flux à recevoir de ce côté.
    if request.extra.remove("stream_options").is_some() {
        tracing::debug!("stream_options retiré (le proxy interroge Albert en non-streamé)");
    }

    if !request.extra.is_empty() {
        let noms: Vec<&str> = request.extra.keys().map(String::as_str).collect();
        tracing::debug!(
            "Champs de requête transmis tels quels : {}",
            noms.join(", ")
        );
    }

    // Nettoyer les champs incompatibles avec l'API Albert, replier les messages
    // `system` insérés en cours de conversation, puis insérer un tour assistant
    // entre un message `tool` et un message qui n'est ni `tool` ni `assistant`.
    let messages = std::mem::take(&mut request.messages);
    request.messages = bridge_tool_to_user(fold_inline_system(
        messages.into_iter().map(sanitize_message).collect(),
    ));

    ajuster_outils(request);

    tracing::debug!("Envoi requête vers Albert: {}", url);
    tracing::trace!("Requête: {:?}", request);

    Ok(bytes::Bytes::from(
        serde_json::to_vec(request).context("Impossible de sérialiser la requête")?,
    ))
}

/// Met le couple `tools` / `tool_choice` en conformité avec ce qu'attend Albert.
///
/// Trois ajustements, exclusifs les uns des autres :
///
/// - **liste vide** : `tools: []` fait rejeter la requête entière en 400
///   ("`tools` must not be an empty array"). Claude Code envoie ce tableau vide
///   sur ses requêtes auxiliaires (génération du titre de session, par
///   exemple), qui échouaient donc toutes. Le champ est retiré, et
///   `tool_choice` part avec, n'ayant plus d'objet ;
/// - **liste non vide sans `tool_choice`** : le modèle répond alors par du
///   texte là où il aurait dû appeler un outil, et Claude Code reçoit un tour
///   sans action. Quatre des cinq modèles de conversation d'Albert n'appellent
///   aucun outil sans ce champ, y compris sur une consigne impérative triviale
///   à outil unique. Le cinquième, `openweight-large`, y résiste mais échoue à
///   son tour sur une demande ouverte du genre "crée un programme qui...",
///   c'est-à-dire exactement ce qu'un utilisateur de Claude Code écrit. Le
///   symptôme varie : `openweight-code-2` s'arrête après une phrase d'annonce,
///   les autres rédigent une longue réponse texte à la place de l'appel. Le
///   mécanisme exact n'est pas déterminé et les mesures ne sont pas stables
///   dans le temps, d'où l'absence de chiffres ici ; le constat, lui, se
///   revérifie en une minute. La valeur `"auto"` rend l'appel possible sans le
///   forcer : c'est la sémantique voulue, et c'est aussi le défaut que la
///   spécification OpenAI prévoit déjà en présence d'outils. L'expliciter ne
///   change donc pas la requête du client, elle la fait seulement respecter
///   par Albert ;
/// - **`tool_choice` sans `tools`** : Albert rejette là aussi la requête en 400
///   ("When using `tool_choice`, `tools` must be set"), symétriquement du cas
///   de la liste vide. Le champ resté seul est donc retiré.
pub(super) fn ajuster_outils(request: &mut ChatCompletionRequest) {
    let Some(outils) = &request.tools else {
        if request.tool_choice.is_some() {
            tracing::debug!("🧹 `tool_choice` orphelin retiré (aucun outil transmis)");
            request.tool_choice = None;
        }
        return;
    };

    if outils.is_empty() {
        tracing::debug!("🧹 `tools: []` retiré de la requête (incompatible Albert)");
        request.tools = None;
        request.tool_choice = None;
    } else if request.tool_choice.is_none() {
        tracing::debug!(
            "🔧 `tool_choice: \"auto\"` ajouté ({} outil(s) sans stratégie explicite)",
            outils.len()
        );
        request.tool_choice = Some(ToolChoice::String("auto".to_string()));
    }
}
