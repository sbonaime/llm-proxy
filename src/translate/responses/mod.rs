//! Traduction Responses <-> OpenAI.
//!
//! À l'aller, la requête devient une requête `/v1/chat/completions` ordinaire.
//! Au retour, la réponse OpenAI est écrite en JSON directement : le proxy la
//! produit une fois et ne la relit jamais.

use crate::models::openai::{
    ChatCompletionRequest, ChatCompletionResponse, FunctionCall, FunctionDefinition, Message,
    MessageContent, Tool, ToolCall, Usage,
};
use crate::models::responses::{Entree, ItemEntree, OutilResponses, ResponsesRequest};
use serde_json::{json, Map, Value};
use tracing::warn;

/// Convertit une requête Responses en requête `chat/completions`.
pub fn responses_to_openai(requete: ResponsesRequest) -> ChatCompletionRequest {
    let mut messages = Vec::new();

    if let Some(consignes) = requete.instructions.filter(|s| !s.trim().is_empty()) {
        messages.push(message_texte("system", consignes));
    }

    match requete.input {
        Some(Entree::Texte(texte)) => messages.push(message_texte("user", texte)),
        Some(Entree::Items(items)) => {
            for item in items {
                ajouter_item(&mut messages, item);
            }
        }
        None => {}
    }

    // Un tableau `tools` vide est refusé par le backend, le champ absent passe.
    let outils = requete.tools.and_then(|outils| {
        let gardes: Vec<Tool> = outils.into_iter().filter_map(en_outil_openai).collect();
        (!gardes.is_empty()).then_some(gardes)
    });

    // Un tool_choice sans aucun outil déclaré est un 400 côté backend.
    let choix_outil = outils.as_ref().and(requete.tool_choice);

    ChatCompletionRequest {
        model: requete.model,
        messages,
        tools: outils,
        tool_choice: choix_outil,
        temperature: requete.temperature,
        max_tokens: requete.max_output_tokens,
        stream: requete.stream,
        extra: Map::new(),
    }
}

/// Traduit un élément de la conversation d'entrée en messages OpenAI.
///
/// Un appel d'outil donne son propre message `assistant` plutôt que d'être
/// groupé avec ses voisins : l'ordre suffit à apparier chaque résultat.
fn ajouter_item(messages: &mut Vec<Message>, item: ItemEntree) {
    match item.item_type.as_deref().unwrap_or("message") {
        "function_call" => {
            let Some(nom) = item.name else { return };
            messages.push(Message {
                tool_calls: Some(vec![ToolCall {
                    id: item.call_id.unwrap_or_default(),
                    tool_type: "function".to_string(),
                    function: FunctionCall {
                        name: nom,
                        arguments: item.arguments.unwrap_or_else(|| "{}".to_string()),
                    },
                }]),
                ..message_vide("assistant")
            });
        }
        "function_call_output" => {
            messages.push(Message {
                content: Some(MessageContent::Text(item.output.unwrap_or_default())),
                tool_call_id: item.call_id,
                ..message_vide("tool")
            });
        }
        // Pas d'équivalent en chat/completions.
        "reasoning" => {}
        _ => {
            let role = match item.role.as_deref() {
                // `developer` est le nom Responses du message système.
                Some("system") | Some("developer") => "system",
                Some("assistant") => "assistant",
                _ => "user",
            };
            let texte = item.content.map(|c| c.en_texte()).unwrap_or_default();
            messages.push(message_texte(role, texte));
        }
    }
}

/// Réimbrique un outil Responses sous `function`, comme chat/completions.
///
/// Écarte les outils intégrés d'OpenAI (`web_search`, le `namespace` de Codex),
/// qu'Albert ne sait pas servir.
fn en_outil_openai(outil: OutilResponses) -> Option<Tool> {
    // DBeaver envoie l'outil sans type ; Codex le type explicitement.
    let type_declare = outil.tool_type.as_deref().unwrap_or("function");
    let Some(nom) = outil.name.filter(|_| type_declare == "function") else {
        warn!("🧰 Outil intégré \"{type_declare}\" écarté : pas d'équivalent Albert");
        return None;
    };

    Some(Tool {
        tool_type: "function".to_string(),
        function: FunctionDefinition {
            name: nom,
            description: outil.description.unwrap_or_default(),
            parameters: outil
                .parameters
                .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
        },
    })
}

/// Message sans contenu ni appel d'outil, base des messages partiels.
fn message_vide(role: &str) -> Message {
    Message {
        role: role.to_string(),
        content: None,
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Message ne portant que du texte.
fn message_texte(role: &str, texte: String) -> Message {
    Message {
        content: Some(MessageContent::Text(texte)),
        ..message_vide(role)
    }
}

/// Rend la réponse OpenAI sous la forme d'un objet `response`.
pub fn openai_to_responses(reponse: &ChatCompletionResponse) -> Value {
    let mut corps = json!({
        "id": identifiant_reponse(&reponse.id),
        "object": "response",
        "created_at": reponse.created,
        "status": "completed",
        "model": reponse.model,
        "output": items_sortie(reponse),
    });

    if let Some(usage) = &reponse.usage {
        corps["usage"] = usage_json(usage);
    }

    corps
}

/// Identifiant de la réponse, avec le préfixe de l'API Responses.
pub fn identifiant_reponse(id: &str) -> String {
    format!("resp_{}", id)
}

/// Identifiant du message de sortie, distinct de celui de la réponse.
pub fn identifiant_message(id: &str) -> String {
    format!("msg_{}", id)
}

/// Construit la liste `output` de la réponse.
///
/// Les appels d'outils passent devant le message, contrairement à la
/// spécification : DBeaver ne regarde que le premier élément.
pub fn items_sortie(reponse: &ChatCompletionResponse) -> Vec<Value> {
    let Some(choix) = reponse.choices.first() else {
        return Vec::new();
    };

    let mut items: Vec<Value> = choix
        .message
        .tool_calls
        .iter()
        .flatten()
        .map(|appel| {
            json!({
                "type": "function_call",
                "id": format!("fc_{}", appel.id),
                "status": "completed",
                "name": appel.function.name,
                "arguments": appel.function.arguments,
                // La spécification écrit `call_id` ; DBeaver lit `callId`.
                "call_id": appel.id,
                "callId": appel.id,
            })
        })
        .collect();

    let texte = texte_du_message(&choix.message);
    if !texte.is_empty() {
        items.push(json!({
            "type": "message",
            "id": identifiant_message(&reponse.id),
            "status": "completed",
            "role": "assistant",
            "content": [{"type": "output_text", "text": texte, "annotations": []}],
        }));
    }

    items
}

/// Consommation de jetons, sous les deux graphies rencontrées.
pub fn usage_json(usage: &Usage) -> Value {
    json!({
        "input_tokens": usage.prompt_tokens,
        "output_tokens": usage.completion_tokens,
        "total_tokens": usage.total_tokens,
        "inputTokens": usage.prompt_tokens,
        "outputTokens": usage.completion_tokens,
    })
}

/// Texte d'un message OpenAI, parties concaténées.
pub fn texte_du_message(message: &Message) -> String {
    match &message.content {
        Some(MessageContent::Text(texte)) => texte.clone(),
        Some(MessageContent::Parts(parties)) => parties
            .iter()
            .filter_map(|partie| partie.text.as_deref())
            .collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
