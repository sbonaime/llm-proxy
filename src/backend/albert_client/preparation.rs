//! # Préparation d'une requête pour Albert
//!
//! Deux étapes séparent la requête reçue du client de celle qu'Albert accepte :
//! la normalisation du couple `tools` / `tool_choice`, que les clients envoient
//! mal formé et la mise en forme du corps, qui coupe le flux et sérialise le
//! tout.
//!
//! Les adaptations de messages, elles, vivent dans
//! [`super::message_sanitize`] : ce module ne fait que les enchaîner.

use super::message_sanitize::{
    a_des_identifiants_a_conformer, a_des_tool_calls_vides, bridge_tool_to_user,
    fold_inline_system, sanitize_message,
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
    plafond_max_tokens: u32,
    retirer_tool_calls_vides: bool,
) -> Result<CorpsPrepare> {
    request.stream = Some(mode == Mode::Flux);
    regler_stream_options(request, mode);

    let mut corrections = adapter_messages(request, retirer_tool_calls_vides);
    corrections.extend(ajuster_outils(request));
    corrections.extend(activer_raisonnement_modele(request));
    corrections.extend(borner_max_tokens(request, plafond_max_tokens));

    tracing::debug!("Envoi requête vers Albert: {}", url);
    tracing::trace!("Requête: {:?}", request);

    Ok(CorpsPrepare {
        corps: bytes::Bytes::from(
            serde_json::to_vec(request).context("Impossible de sérialiser la requête")?,
        ),
        corrections,
    })
}

/// Impose `stream_options` en mode flux, l'écarte en mode complet : la
/// spécification OpenAI la refuse sans `stream: true` et l'usage qu'elle
/// rapporte alimente les métriques et le log de contexte.
fn regler_stream_options(request: &mut ChatCompletionRequest, mode: Mode) {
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
}

/// Nettoie les champs qu'Albert refuse, replie les `system` en cours de
/// conversation et pontifie les enchaînements `tool` interdits. Rend les
/// étiquettes de correction, observées autour de chaque étape.
fn adapter_messages(
    request: &mut ChatCompletionRequest,
    retirer_tool_calls_vides: bool,
) -> Vec<&'static str> {
    let mut corrections: Vec<&'static str> = Vec::new();
    let messages = std::mem::take(&mut request.messages);

    if retirer_tool_calls_vides && messages.iter().any(a_des_tool_calls_vides) {
        corrections.push("tool_calls_vides_retires");
    }
    if messages.iter().any(a_des_identifiants_a_conformer) {
        corrections.push("identifiants_conformes");
    }

    let nettoyes: Vec<_> = messages
        .into_iter()
        .map(|message| sanitize_message(message, retirer_tool_calls_vides))
        .collect();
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

    corrections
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
/// - **liste non vide sans `tool_choice`** : le modèle répond par du texte au
///   lieu d'appeler un outil. Quatre des cinq modèles de conversation le font
///   même sur une consigne triviale à outil unique ; `openweight-large` y
///   résiste sauf sur une demande ouverte, celle qu'un utilisateur écrit. La
///   valeur `"auto"` rend l'appel possible sans le forcer, ce que la
///   spécification OpenAI prévoit déjà par défaut en présence d'outils :
///   l'expliciter ne change pas la requête du client, elle la fait respecter ;
/// - **`tool_choice` sans `tools`** : refusé là aussi en 400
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

/// Active le raisonnement des modèles qui l'exigent par chat_template_kwargs.
fn activer_raisonnement_modele(request: &mut ChatCompletionRequest) -> Vec<&'static str> {
    let m = &request.model; // alias déjà résolu (src/http/openai.rs ligne 41)
    let cle = if m.contains("gemma-4-31b") || m == "openweight-medium" {
        Some("enable_thinking")   // clé Gemma 4 (doc Albert)
    } else if m.contains("deepseek-v4-flash") || m == "openweight-code" {
        Some("thinking")          // clé DeepSeek-V4-Flash (config OpenCode équipe Albert)
    } else { None };
    let Some(cle) = cle else { return Vec::new() };
    let kw = request.extra.entry("chat_template_kwargs".to_string())
        .or_insert_with(|| serde_json::json!({}));
    if kw.get(cle).is_none() {
        kw[cle] = serde_json::json!(true);
        tracing::debug!("🧠 chat_template_kwargs.{cle}=true ajouté pour {m}");
        return vec!["raisonnement_actif"];
    }
    Vec::new()
}

/// Ramène la sortie demandée au plafond quand le client demande plus.
///
/// Albert compte la sortie demandée dans la fenêtre du modèle : les 32000 ou
/// 64000 jetons que réclame Claude Code ne laissent plus de place à l'entrée,
/// d'où un 400 `maximum context length`. Sans `max_tokens`, rien à borner :
/// Albert ne réserve alors aucune sortie (mesuré le 16 septembre 2026).
///
/// `max_completion_tokens`, le nom qu'envoie OpenCode 2, est compté de la
/// même façon (mesuré le 13 octobre 2026).
fn borner_max_tokens(request: &mut ChatCompletionRequest, plafond: u32) -> Vec<&'static str> {
    let mut rabote = false;

    if let Some(demande) = request.max_tokens.filter(|demande| *demande > plafond) {
        tracing::debug!("✂  max_tokens ramené de {} à {}", demande, plafond);
        request.max_tokens = Some(plafond);
        rabote = true;
    }

    // Le type ne déclare pas ce champ : il arrive dans `extra`.
    if let Some(valeur) = request.extra.get_mut("max_completion_tokens") {
        if valeur
            .as_u64()
            .is_some_and(|demande| demande > u64::from(plafond))
        {
            tracing::debug!(
                "✂  max_completion_tokens ramené de {} à {}",
                valeur,
                plafond
            );
            *valeur = plafond.into();
            rabote = true;
        }
    }

    if rabote {
        vec!["max_tokens_rabote"]
    } else {
        Vec::new()
    }
}
