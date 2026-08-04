//! # Préparation d'une requête pour Albert
//!
//! Deux étapes séparent la requête reçue du client de celle qu'Albert accepte :
//! la normalisation du couple `tools` / `tool_choice`, dont Albert a une lecture
//! plus stricte que la spécification OpenAI, et la mise en forme du corps, qui
//! coupe le flux et sérialise le tout.
//!
//! Les adaptations de messages, elles, vivent dans
//! [`super::message_sanitize`] : ce module ne fait que les enchaîner.

use super::message_sanitize::{
    a_des_identifiants_longs, a_des_tool_calls_vides, bridge_tool_to_user, fold_inline_system,
    sanitize_message,
};
use crate::models::openai::{ChatCompletionRequest, ToolChoice};
use anyhow::{Context, Result};

/// Ce que la préparation a rendu : le corps sérialisé et les corrections
/// qu'elle a dû appliquer pour qu'Albert accepte la requête.
pub(super) struct CorpsPrepare {
    pub corps: bytes::Bytes,
    pub corrections: Vec<&'static str>,
}

/// Comment le proxy veut la réponse d'Albert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Une seule réponse, entière. Le pipeline de correction des appels
    /// d'outils travaille dessus avant que le client ne voie quoi que ce soit.
    Complet,
    /// Un flux de deltas, relayé au client au fil de l'eau.
    Flux,
}

/// Applique à la requête les adaptations exigées par Albert, puis la sérialise.
///
/// Le mode gouverne le seul champ que le proxy impose : `stream`. La requête du
/// client ne le décide pas, c'est le chemin choisi par le handler qui le décide,
/// un client peut donc demander un flux que le proxy ira chercher d'un bloc.
pub(super) fn preparer_corps(
    request: &mut ChatCompletionRequest,
    url: &str,
    mode: Mode,
) -> Result<CorpsPrepare> {
    let mut corrections: Vec<&'static str> = Vec::new();
    request.stream = Some(mode == Mode::Flux);

    // `stream_options` n'a de sens qu'avec `stream: true`, et la spécification
    // OpenAI la refuse dans le cas contraire. Le champ traverse le proxy par le
    // fourre-tout des champs inconnus : en mode complet on l'écarte (un client
    // qui demande `include_usage` n'a de toute façon aucun flux à recevoir de ce
    // côté), en mode flux on impose le nôtre, l'usage étant ce qui alimente les
    // métriques et le log de contexte.
    match mode {
        Mode::Complet => {
            if request.extra.remove("stream_options").is_some() {
                tracing::debug!("stream_options retiré (le proxy interroge Albert en non-streamé)");
            }
        }
        Mode::Flux => {
            request.extra.insert(
                "stream_options".to_string(),
                serde_json::json!({ "include_usage": true }),
            );
        }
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
    //
    // Les corrections sont observées avant ou après chaque étape, sans que les
    // transformations aient à en rendre compte : elles restent ainsi de simples
    // fonctions de messages vers messages, testables telles quelles.
    let messages = std::mem::take(&mut request.messages);

    if messages.iter().any(a_des_tool_calls_vides) {
        corrections.push("tool_calls_vides_retires");
    }
    if messages.iter().any(a_des_identifiants_longs) {
        corrections.push("identifiants_raccourcis");
    }

    let nettoyes: Vec<_> = messages.into_iter().map(sanitize_message).collect();
    let avant_repli = nettoyes.len();

    let replies = fold_inline_system(nettoyes);
    if replies.len() != avant_repli {
        corrections.push("system_replie");
    }
    let avant_pont = replies.len();

    request.messages = bridge_tool_to_user(replies);
    if request.messages.len() != avant_pont {
        corrections.push("tour_assistant_insere");
    }

    corrections.extend(ajuster_outils(request));

    tracing::debug!("Envoi requête vers Albert: {}", url);
    tracing::trace!("Requête: {:?}", request);

    Ok(CorpsPrepare {
        corps: bytes::Bytes::from(
            serde_json::to_vec(request).context("Impossible de sérialiser la requête")?,
        ),
        corrections,
    })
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
pub(super) fn ajuster_outils(request: &mut ChatCompletionRequest) -> Vec<&'static str> {
    let Some(outils) = &request.tools else {
        if request.tool_choice.is_some() {
            tracing::debug!("🧹 `tool_choice` orphelin retiré (aucun outil transmis)");
            request.tool_choice = None;
            return vec!["tool_choice_orphelin_retire"];
        }
        return Vec::new();
    };

    if outils.is_empty() {
        tracing::debug!("🧹 `tools: []` retiré de la requête (incompatible Albert)");
        request.tools = None;
        request.tool_choice = None;
        return vec!["outils_vides_retires"];
    }

    if request.tool_choice.is_none() {
        tracing::debug!(
            "🔧 `tool_choice: \"auto\"` ajouté ({} outil(s) sans stratégie explicite)",
            outils.len()
        );
        request.tool_choice = Some(ToolChoice::String("auto".to_string()));
        return vec!["tool_choice_auto_ajoute"];
    }

    Vec::new()
}
