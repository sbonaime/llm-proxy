//! # Conversion au format SSE (Server-Sent Events)
//!
//! Ce module contient la logique de conversion d'une réponse complète
//! (`ChatCompletionResponse`) en format de streaming SSE compatible avec
//! l'API OpenAI.
//!
//! ## Format SSE
//!
//! Le format SSE est un flux de texte où chaque événement est préfixé par
//! `data: ` :
//! ```text
//! data: {"id":"...", "object":"chat.completion.chunk", ...}
//!
//! data: {"id":"...", ...}
//!
//! data: [DONE]
//!
//! ```
//!
//! ## Structure des chunks
//!
//! 1. **Chunk initial** : Contient uniquement le rôle de l'assistant
//! 2. **Chunks de contenu** : Contiennent le texte ou les tool_calls
//! 3. **Chunk final** : Contient le `finish_reason` et les métadonnées d'usage
//! 4. **Marqueur de fin** : Message `[DONE]` signalant la fin du flux

use crate::models::openai::{
    ChatCompletionChunk, ChatCompletionResponse, ChunkChoice, Delta, MessageContent, ToolCallDelta,
};

/// Convertit une ChatCompletionResponse en format SSE (Server-Sent Events)
///
/// Cette fonction transforme une réponse complète en un flux SSE compatible avec l'API OpenAI.
/// Chaque événement est formaté selon le protocole SSE avec le préfixe `data: `.
///
/// # Arguments
/// * `reponse` - La réponse complète à convertir en flux SSE
///
/// # Retour
/// Une chaîne de caractères contenant tous les événements SSE formatés
///
/// # Format généré
/// - Un chunk initial avec le rôle
/// - Un ou plusieurs chunks avec le contenu/tool_calls
/// - Un chunk final avec `finish_reason` et statistiques d'usage
/// - Un marqueur `[DONE]` de fin de flux
pub fn convert_to_sse(reponse: ChatCompletionResponse) -> Result<String, anyhow::Error> {
    let mut sortie_sse = String::new();

    for choix in &reponse.choices {
        // Premier chunk : rôle uniquement.
        let chunk_role = ChatCompletionChunk {
            id: reponse.id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: reponse.created,
            model: reponse.model.clone(),
            choices: vec![ChunkChoice {
                index: choix.index,
                delta: Delta {
                    role: Some(choix.message.role.clone()),
                    content: None,
                    tool_calls: None,
                },
                finish_reason: None,
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
        };

        sortie_sse.push_str("data: ");
        sortie_sse.push_str(&serde_json::to_string(&chunk_role)?);
        sortie_sse.push_str("\n\n");

        // Le texte du message. Albert renvoie toujours du Text en réponse ; le
        // format Parts (multimodal) n'apparaît qu'en entrée et n'a pas de
        // représentation SSE, on le convertit donc en None.
        let texte_contenu = choix
            .message
            .content
            .as_ref()
            .and_then(|contenu| match contenu {
                MessageContent::Text(texte) => Some(texte.clone()),
                MessageContent::Parts(_) => None,
            });

        // On n'émet le chunk de contenu que s'il y a réellement du texte ou des
        // tool_calls. Se fier à `content.is_some()` émettrait un chunk vide, donc
        // un message perdu, quand le contenu est en Parts sans tool_calls.
        if texte_contenu.is_some() || choix.message.tool_calls.is_some() {
            let deltas_outils = choix.message.tool_calls.as_ref().map(|appels| {
                appels
                    .iter()
                    .enumerate()
                    .map(|(i, appel)| ToolCallDelta {
                        index: i as u32,
                        id: Some(appel.id.clone()),
                        tool_type: Some(appel.tool_type.clone()),
                        function: Some(crate::models::openai::FunctionCallDelta {
                            name: Some(appel.function.name.clone()),
                            arguments: Some(appel.function.arguments.clone()),
                        }),
                    })
                    .collect()
            });

            let chunk_contenu = ChatCompletionChunk {
                id: reponse.id.clone(),
                object: "chat.completion.chunk".to_string(),
                created: reponse.created,
                model: reponse.model.clone(),
                choices: vec![ChunkChoice {
                    index: choix.index,
                    delta: Delta {
                        role: None,
                        content: texte_contenu,
                        tool_calls: deltas_outils,
                    },
                    finish_reason: None,
                    logprobs: None,
                }],
                usage: None,
                system_fingerprint: None,
            };

            sortie_sse.push_str("data: ");
            sortie_sse.push_str(&serde_json::to_string(&chunk_contenu)?);
            sortie_sse.push_str("\n\n");
        }

        // Chunk final avec finish_reason.
        let chunk_final = ChatCompletionChunk {
            id: reponse.id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: reponse.created,
            model: reponse.model.clone(),
            choices: vec![ChunkChoice {
                index: choix.index,
                delta: Delta {
                    role: None,
                    content: None,
                    tool_calls: None,
                },
                finish_reason: choix.finish_reason.clone(),
                logprobs: None,
            }],
            usage: reponse.usage.clone(),
            system_fingerprint: reponse.system_fingerprint.clone(),
        };

        sortie_sse.push_str("data: ");
        sortie_sse.push_str(&serde_json::to_string(&chunk_final)?);
        sortie_sse.push_str("\n\n");
    }

    // Message de terminaison SSE.
    sortie_sse.push_str("data: [DONE]\n\n");

    Ok(sortie_sse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{
        ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent, ToolCall, Usage,
    };

    #[test]
    fn test_convert_simple_text_response() {
        let response = ChatCompletionResponse {
            id: "test-123".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "test-model".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: Some(MessageContent::Text("Hello!".to_string())),
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
                },
                finish_reason: Some("stop".to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 10,
                completion_tokens: 5,
                total_tokens: 15,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
            service_tier: None,
        };

        let sse = convert_to_sse(response).unwrap();

        // Vérifier la présence des éléments clés
        assert!(sse.contains("data: "));
        assert!(sse.contains("\"object\":\"chat.completion.chunk\""));
        assert!(sse.contains("\"role\":\"assistant\""));
        assert!(sse.contains("Hello!"));
        assert!(sse.contains("\"finish_reason\":\"stop\""));
        assert!(sse.ends_with("data: [DONE]\n\n"));

        // Vérifier qu'il y a bien 3 chunks + [DONE] (4 "data:" au total)
        assert_eq!(sse.matches("data: ").count(), 4);
    }

    #[test]
    fn test_convert_tool_calls_response() {
        let response = ChatCompletionResponse {
            id: "test-456".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "test-model".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: None,
                    tool_calls: Some(vec![ToolCall {
                        id: "call_123".to_string(),
                        tool_type: "function".to_string(),
                        function: FunctionCall {
                            name: "get_weather".to_string(),
                            arguments: r#"{"city":"Paris"}"#.to_string(),
                        },
                    }]),
                    tool_call_id: None,
                    name: None,
                },
                finish_reason: Some("tool_calls".to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 20,
                completion_tokens: 10,
                total_tokens: 30,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
            service_tier: None,
        };

        let sse = convert_to_sse(response).unwrap();

        // Vérifier la présence des tool_calls
        assert!(sse.contains("\"tool_calls\""));
        assert!(sse.contains("\"name\":\"get_weather\""));
        assert!(sse.contains("\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\""));
        assert!(sse.contains("\"finish_reason\":\"tool_calls\""));
        assert!(sse.ends_with("data: [DONE]\n\n"));
    }
}
