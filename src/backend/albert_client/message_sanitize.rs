//! Adaptation des messages aux contraintes de l'API Albert : raccourcissement
//! des IDs de tool calls, pontage d'un tour `tool` -> `user`, et repli des
//! messages `system` insérés en cours de conversation.

use crate::models::openai::{Message, MessageContent};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Réduit un ID de tool call à 9 caractères de façon déterministe.
///
/// L'API Albert impose une limite de longueur sur les IDs de tool calls.
/// Cette fonction produit toujours la même sortie pour une même entrée,
/// ce qui garantit la cohérence dans les conversations multi-tours.
pub(super) fn shorten_id(id: &str) -> String {
    if id.len() <= 9 {
        return id.to_string();
    }
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    format!("{:09x}", hasher.finish() % 0x0010_0000_0000u64)
}

/// Vrai si ce message porte un identifiant de tool call qui sera raccourci.
///
/// Sert au seul comptage des corrections, avant que `sanitize_message` ne les
/// applique : la transformation elle-même n'a pas à savoir qu'on l'observe.
pub(super) fn a_des_identifiants_longs(msg: &Message) -> bool {
    let dans_les_appels = msg
        .tool_calls
        .iter()
        .flatten()
        .any(|appel| appel.id != shorten_id(&appel.id));
    let dans_la_reference = msg
        .tool_call_id
        .as_ref()
        .is_some_and(|id| *id != shorten_id(id));

    dans_les_appels || dans_la_reference
}

/// Vrai si ce message porte un `tool_calls` vide, qu'Albert refuse.
pub(super) fn a_des_tool_calls_vides(msg: &Message) -> bool {
    msg.tool_calls
        .as_ref()
        .is_some_and(|appels| appels.is_empty())
}

/// Nettoie un message avant envoi à l'API Albert.
///
/// Corrections appliquées :
/// - `tool_calls: []` vide → supprimé (champ absent)
/// - `tool_calls[].id` trop long → tronqué à 9 caractères
/// - `tool_call_id` trop long → tronqué à 9 caractères
pub(super) fn sanitize_message(mut msg: Message) -> Message {
    // Supprimer tool_calls vide
    if let Some(ref tcs) = msg.tool_calls {
        if tcs.is_empty() {
            msg.tool_calls = None;
        }
    }

    // Raccourcir les IDs de tool calls individuels
    if let Some(ref mut tcs) = msg.tool_calls {
        for tc in tcs.iter_mut() {
            tc.id = shorten_id(&tc.id);
        }
    }

    // Raccourcir le tool_call_id de référence (messages role: "tool")
    if let Some(ref id) = msg.tool_call_id.clone() {
        msg.tool_call_id = Some(shorten_id(id));
    }

    msg
}

/// Insère un tour assistant minimal entre un message `tool` et un message
/// suivant qui n'est ni `tool` ni `assistant`.
///
/// L'API Albert valide l'ordre des rôles plus strictement que la spec OpenAI :
/// un message `tool` ne peut être suivi que d'un autre `tool` ou d'un
/// `assistant`, jamais directement d'un `user` (ou `system`). Les clients en
/// mode agent (OpenCode, Claude Code via `/v1/messages`...) produisent pourtant
/// une séquence `tool` -> `user` dès que l'utilisateur enchaîne une nouvelle
/// instruction juste après un tour d'outil, ce qu'Albert rejette avec
/// `400 Unexpected role 'user' after role 'tool'`.
///
/// Le message pont a un contenu non vide (Albert refuse aussi un `content: ""`) :
/// une simple espace est la plus petite valeur acceptée et reste invisible pour
/// le modèle, donc elle ne change pas la réponse.
pub(super) fn bridge_tool_to_user(messages: Vec<Message>) -> Vec<Message> {
    let mut result: Vec<Message> = Vec::with_capacity(messages.len());
    for msg in messages {
        if let Some(prev) = result.last() {
            if prev.role == "tool" && msg.role != "tool" && msg.role != "assistant" {
                result.push(bridge_message());
            }
        }
        result.push(msg);
    }
    result
}

/// Construit le tour assistant pont inséré par `bridge_tool_to_user`.
fn bridge_message() -> Message {
    Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text(" ".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Replie tout message `system` situé en cours de conversation (hors en-tête)
/// dans un message voisin, car l'API Albert n'accepte le rôle `system` qu'en
/// tête de la conversation.
///
/// Cette version de Claude Code insère certains rappels système
/// (`<system-reminder>`) comme messages `system` distincts au milieu des tours.
/// Albert, plus strict que la spec OpenAI, rejette alors la requête avec
/// `400 Unexpected role 'system' after role 'assistant'`. Plutôt que de
/// rétrograder ces messages en `user` -- ce qui créerait deux tours `user`
/// consécutifs, autre motif de rejet d'Albert -- on fusionne leur texte dans
/// le message suivant (typiquement le tour utilisateur auquel le rappel se
/// rattache), ou, faute de suivant, dans le message précédent. La séquence ne
/// fait que rétrécir : aucune nouvelle adjacence de rôles n'est introduite.
pub(super) fn fold_inline_system(messages: Vec<Message>) -> Vec<Message> {
    let mut result: Vec<Message> = Vec::with_capacity(messages.len());
    let mut seen_non_system = false;
    // Textes des messages `system` en attente de rattachement au message suivant.
    let mut pending: Vec<String> = Vec::new();
    let mut folded = 0usize;

    for msg in messages {
        // Un `system` en tête (avant tout autre rôle) est légitime : on le garde.
        if msg.role == "system" && seen_non_system {
            if let Some(texte) = message_text(&msg) {
                if !texte.is_empty() {
                    pending.push(texte);
                }
            }
            folded += 1;
            continue;
        }

        if msg.role != "system" {
            seen_non_system = true;
        }

        let mut msg = msg;
        if !pending.is_empty() {
            prepend_text(&mut msg, &pending.join("\n"));
            pending.clear();
        }
        result.push(msg);
    }

    // Rappels résiduels (aucun message suivant) : rattachés au dernier message.
    if !pending.is_empty() {
        if let Some(dernier) = result.last_mut() {
            append_text(dernier, &pending.join("\n"));
        }
    }

    if folded > 0 {
        tracing::info!(
            "🩹 {} message(s) système en cours de conversation fusionné(s) dans le message voisin (compat. Albert)",
            folded
        );
    }

    result
}

/// Extrait le texte d'un message OpenAI (contenu chaîne, ou parties `text`
/// concaténées). `None` si le message n'a pas de contenu textuel.
fn message_text(msg: &Message) -> Option<String> {
    match &msg.content {
        Some(MessageContent::Text(texte)) => Some(texte.clone()),
        Some(MessageContent::Parts(parties)) => {
            let textes: Vec<String> = parties.iter().filter_map(|p| p.text.clone()).collect();
            Some(textes.join("\n"))
        }
        None => None,
    }
}

/// Préfixe le contenu textuel d'un message par `texte` (suivi d'un saut de
/// ligne). Préserve un contenu multimodal en insérant une partie `text` en tête.
fn prepend_text(msg: &mut Message, texte: &str) {
    match msg.content.take() {
        Some(MessageContent::Text(existant)) => {
            msg.content = Some(MessageContent::Text(format!("{}\n{}", texte, existant)));
        }
        Some(MessageContent::Parts(mut parties)) => {
            parties.insert(0, partie_texte(texte));
            msg.content = Some(MessageContent::Parts(parties));
        }
        None => {
            msg.content = Some(MessageContent::Text(texte.to_string()));
        }
    }
}

/// Ajoute `texte` (précédé d'un saut de ligne) à la fin du contenu textuel d'un
/// message. Préserve un contenu multimodal en ajoutant une partie `text`.
fn append_text(msg: &mut Message, texte: &str) {
    match msg.content.take() {
        Some(MessageContent::Text(existant)) => {
            msg.content = Some(MessageContent::Text(format!("{}\n{}", existant, texte)));
        }
        Some(MessageContent::Parts(mut parties)) => {
            parties.push(partie_texte(texte));
            msg.content = Some(MessageContent::Parts(parties));
        }
        None => {
            msg.content = Some(MessageContent::Text(texte.to_string()));
        }
    }
}

/// Construit une partie de contenu OpenAI de type `text`.
fn partie_texte(texte: &str) -> crate::models::openai::ContentPart {
    crate::models::openai::ContentPart {
        part_type: "text".to_string(),
        text: Some(texte.to_string()),
        image_url: None,
    }
}
