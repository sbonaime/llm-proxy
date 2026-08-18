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

    ChatCompletionRequest {
        model: requete.model,
        messages,
        tools: requete
            .tools
            .map(|outils| outils.into_iter().map(en_outil_openai).collect()),
        tool_choice: requete.tool_choice,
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
fn en_outil_openai(outil: OutilResponses) -> Tool {
    Tool {
        tool_type: "function".to_string(),
        function: FunctionDefinition {
            name: outil.name,
            description: outil.description.unwrap_or_default(),
            parameters: outil
                .parameters
                .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
        },
    }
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
mod tests {
    use super::*;
    use crate::models::openai::Choice;

    fn requete(json: Value) -> ChatCompletionRequest {
        responses_to_openai(serde_json::from_value(json).expect("requête Responses valide"))
    }

    /// Le cas courant de DBeaver : `input` en liste, contenu en parties.
    #[test]
    fn une_conversation_en_parties_devient_des_messages_openai() {
        let requete = requete(json!({
            "model": "openweight-medium",
            "input": [
                {"type": "message", "role": "system",
                 "content": [{"type": "input_text", "text": "Tu es concis."}]},
                {"type": "message", "role": "user",
                 "content": [{"type": "input_text", "text": "Explique "},
                             {"type": "input_text", "text": "cette table"}]}
            ]
        }));

        assert_eq!(requete.messages.len(), 2);
        assert_eq!(requete.messages[0].role, "system");
        assert_eq!(
            texte_du_message(&requete.messages[1]),
            "Explique cette table"
        );
    }

    /// `input` peut aussi être une simple chaîne.
    #[test]
    fn une_entree_en_chaine_devient_un_message_utilisateur() {
        let requete = requete(json!({"model": "m", "input": "bonjour"}));

        assert_eq!(requete.messages.len(), 1);
        assert_eq!(requete.messages[0].role, "user");
        assert_eq!(texte_du_message(&requete.messages[0]), "bonjour");
    }

    /// Un appel d'outil et son résultat doivent se retrouver sous la forme
    /// qu'attend Albert : un message assistant porteur du `tool_call`, puis un
    /// message `tool` qui le référence.
    #[test]
    fn un_appel_d_outil_et_son_resultat_sont_appaires() {
        let requete = requete(json!({
            "model": "m",
            "input": [
                {"type": "function_call", "name": "lire", "arguments": "{\"a\":1}",
                 "callId": "call_1"},
                {"type": "function_call_output", "callId": "call_1", "output": "ok"}
            ]
        }));

        assert_eq!(requete.messages.len(), 2);
        let appel = requete.messages[0].tool_calls.as_ref().expect("tool_calls");
        assert_eq!(appel[0].id, "call_1");
        assert_eq!(appel[0].function.name, "lire");
        assert_eq!(requete.messages[1].role, "tool");
        assert_eq!(requete.messages[1].tool_call_id.as_deref(), Some("call_1"));
    }

    /// Les deux graphies du plafond de jetons doivent être acceptées.
    #[test]
    fn le_plafond_de_jetons_est_lu_dans_les_deux_graphies() {
        assert_eq!(
            requete(json!({"model": "m", "maxOutputTokens": 128})).max_tokens,
            Some(128)
        );
        assert_eq!(
            requete(json!({"model": "m", "max_output_tokens": 256})).max_tokens,
            Some(256)
        );
    }

    /// Un outil Responses est plat ; il doit ressortir imbriqué sous `function`.
    #[test]
    fn un_outil_plat_est_reimbrique() {
        let requete = requete(json!({
            "model": "m",
            "tools": [{"type": "function", "name": "compter",
                       "description": "compte", "parameters": {"type": "object"}}]
        }));

        let outils = requete.tools.expect("outils");
        assert_eq!(outils[0].tool_type, "function");
        assert_eq!(outils[0].function.name, "compter");
    }

    fn reponse(message: Message, id: &str) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: id.to_string(),
            object: "chat.completion".to_string(),
            created: 1234,
            model: "openweight-medium".to_string(),
            choices: vec![Choice {
                index: 0,
                message,
                finish_reason: Some("stop".to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 7,
                completion_tokens: 4,
                total_tokens: 11,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
            service_tier: None,
        }
    }

    #[test]
    fn une_reponse_texte_rend_un_item_message() {
        let corps = openai_to_responses(&reponse(
            message_texte("assistant", "Bonjour".to_string()),
            "abc",
        ));

        assert_eq!(corps["id"], "resp_abc");
        assert_eq!(corps["object"], "response");
        assert_eq!(corps["output"][0]["type"], "message");
        assert_eq!(corps["output"][0]["content"][0]["text"], "Bonjour");
        assert_eq!(corps["usage"]["input_tokens"], 7);
        assert_eq!(corps["usage"]["inputTokens"], 7);
    }

    /// L'appel d'outil doit précéder le message : DBeaver ne lit que le
    /// premier élément de `output`.
    #[test]
    fn un_appel_d_outil_passe_devant_le_message() {
        let message = Message {
            content: Some(MessageContent::Text("Je regarde".to_string())),
            tool_calls: Some(vec![ToolCall {
                id: "call_9".to_string(),
                tool_type: "function".to_string(),
                function: FunctionCall {
                    name: "lire".to_string(),
                    arguments: "{}".to_string(),
                },
            }]),
            ..message_vide("assistant")
        };

        let corps = openai_to_responses(&reponse(message, "abc"));

        assert_eq!(corps["output"][0]["type"], "function_call");
        assert_eq!(corps["output"][0]["call_id"], "call_9");
        assert_eq!(corps["output"][0]["callId"], "call_9");
        assert_eq!(corps["output"][1]["type"], "message");
    }
}
