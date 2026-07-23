//! # Conversion au format SSE (Server-Sent Events)
//!
//! Ce module contient la logique de conversion d'une réponse complète (`ChatCompletionResponse`)
//! en format de streaming SSE compatible avec l'API OpenAI.
//!
//! ## Format SSE
//!
//! Le format SSE est un flux de texte où chaque événement est préfixé par `data: ` :
//! ```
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
    ChatCompletionChunk, ChatCompletionResponse, ChunkChoice, Delta, MessageContent,
    ToolCallDelta,
};

/// Convertit une ChatCompletionResponse en format SSE (Server-Sent Events)
///
/// Cette fonction transforme une réponse complète en un flux SSE compatible avec l'API OpenAI.
/// Chaque événement est formaté selon le protocole SSE avec le préfixe `data: `.
///
/// # Arguments
/// * `response` - La réponse complète à convertir en flux SSE
///
/// # Retour
/// Une chaîne de caractères contenant tous les événements SSE formatés
///
/// # Format généré
/// - Un chunk initial avec le rôle
/// - Un ou plusieurs chunks avec le contenu/tool_calls
/// - Un chunk final avec `finish_reason` et statistiques d'usage
/// - Un marqueur `[DONE]` de fin de flux
pub fn convert_to_sse(response: ChatCompletionResponse) -> Result<String, anyhow::Error> {
    let mut sse_output = String::new();

    for choice in &response.choices {
        // Premier chunk: rôle uniquement
        let role_chunk = ChatCompletionChunk {
            id: response.id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: response.created,
            model: response.model.clone(),
            choices: vec![ChunkChoice {
                index: choice.index,
                delta: Delta {
                    role: Some(choice.message.role.clone()),
                    content: None,
                    tool_calls: None,
                },
                finish_reason: None,
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
        };

        sse_output.push_str("data: ");
        sse_output.push_str(&serde_json::to_string(&role_chunk)?);
        sse_output.push_str("\n\n");

        // Le texte du message. Albert renvoie toujours du Text en réponse ; le
        // format Parts (multimodal) n'apparaît qu'en entrée et n'a pas de
        // représentation SSE, on le convertit donc en None.
        let content_str = choice.message.content.as_ref().and_then(|c| match c {
            MessageContent::Text(text) => Some(text.clone()),
            MessageContent::Parts(_) => None,
        });

        // On n'émet le chunk de contenu que s'il y a réellement du texte ou des
        // tool_calls. Se fier à `content.is_some()` émettrait un chunk vide, donc
        // un message perdu, quand le contenu est en Parts sans tool_calls.
        if content_str.is_some() || choice.message.tool_calls.is_some() {
            let tool_call_deltas = choice.message.tool_calls.as_ref().map(|calls| {
                calls
                    .iter()
                    .enumerate()
                    .map(|(i, tc)| ToolCallDelta {
                        index: i as u32,
                        id: Some(tc.id.clone()),
                        tool_type: Some(tc.tool_type.clone()),
                        function: Some(crate::models::openai::FunctionCallDelta {
                            name: Some(tc.function.name.clone()),
                            arguments: Some(tc.function.arguments.clone()),
                        }),
                    })
                    .collect()
            });

            let content_chunk = ChatCompletionChunk {
                id: response.id.clone(),
                object: "chat.completion.chunk".to_string(),
                created: response.created,
                model: response.model.clone(),
                choices: vec![ChunkChoice {
                    index: choice.index,
                    delta: Delta {
                        role: None,
                        content: content_str,
                        tool_calls: tool_call_deltas,
                    },
                    finish_reason: None,
                    logprobs: None,
                }],
                usage: None,
                system_fingerprint: None,
            };

            sse_output.push_str("data: ");
            sse_output.push_str(&serde_json::to_string(&content_chunk)?);
            sse_output.push_str("\n\n");
        }

        // Chunk final avec finish_reason
        let final_chunk = ChatCompletionChunk {
            id: response.id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: response.created,
            model: response.model.clone(),
            choices: vec![ChunkChoice {
                index: choice.index,
                delta: Delta {
                    role: None,
                    content: None,
                    tool_calls: None,
                },
                finish_reason: choice.finish_reason.clone(),
                logprobs: None,
            }],
            usage: response.usage.clone(),
            system_fingerprint: response.system_fingerprint.clone(),
        };

        sse_output.push_str("data: ");
        sse_output.push_str(&serde_json::to_string(&final_chunk)?);
        sse_output.push_str("\n\n");
    }

    // Message de terminaison SSE
    sse_output.push_str("data: [DONE]\n\n");

    Ok(sse_output)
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
