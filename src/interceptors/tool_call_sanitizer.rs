//! # Intercepteur de sanitisation des tool_calls natifs Albert
//!
//! Certaines réponses d'Albert contiennent un tableau `tool_calls` natif déjà
//! peuplé (parser `qwen3_coder` activé côté vLLM). Mais à cause d'un parser
//! greedy en amont, ces tool_calls natifs peuvent contenir un `function.name`
//! corrompu : fragments de prose markdown, balises XML, retours à la ligne
//! ou backticks. OpenCode rejette alors ces tool_calls avec
//! `Model tried to call unavailable tool '<fragment>'`.
//!
//! Cet intercepteur valide chaque `function.name` selon la spec OpenAI
//! (`^[a-zA-Z0-9_-]{1,64}$`) et filtre ceux qui sortent de cette regex. Tout
//! nom invalide est forcément corrompu : la spec interdit les autres
//! caractères, donc aucun risque de faux positif sur un vrai outil.
//!
//! Si tous les `tool_calls` d'un choice sont filtrés et que le `content`
//! était null, on remet un `content` informatif et bascule `finish_reason`
//! à `stop` pour que le client ait une réponse cohérente.

use crate::interceptors::traits::ResponseInterceptor;
use crate::models::openai::{ChatCompletionResponse, MessageContent};
use anyhow::Result;

/// Longueur maximale d'un nom de fonction selon la spec OpenAI.
const MAX_FUNCTION_NAME_LEN: usize = 64;

pub struct ToolCallSanitizerInterceptor;

impl ToolCallSanitizerInterceptor {
    pub fn new() -> Self {
        Self
    }

    /// Valide un nom de fonction selon la spec OpenAI : caractères ASCII
    /// alphanumériques plus `_` et `-`, longueur 1 à 64. Tout nom qui sort
    /// de ce regex est forcément corrompu en amont (Albert/vLLM).
    fn is_valid_function_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= MAX_FUNCTION_NAME_LEN
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }

    /// Tronque proprement un nom corrompu pour le logging (préserve la
    /// frontière UTF-8 et limite à 40 caractères Unicode).
    fn truncate_for_log(name: &str) -> String {
        name.chars().take(40).collect()
    }
}

impl Default for ToolCallSanitizerInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl ResponseInterceptor for ToolCallSanitizerInterceptor {
    fn intercept(&self, mut response: ChatCompletionResponse) -> Result<ChatCompletionResponse> {
        for choice in &mut response.choices {
            let Some(tool_calls) = choice.message.tool_calls.take() else {
                continue;
            };

            let total_before = tool_calls.len();
            let valid: Vec<_> = tool_calls
                .into_iter()
                .filter(|tc| {
                    if Self::is_valid_function_name(&tc.function.name) {
                        true
                    } else {
                        tracing::warn!(
                            "Tool call natif rejeté (nom invalide) : id={}, name={:?}",
                            tc.id,
                            Self::truncate_for_log(&tc.function.name)
                        );
                        false
                    }
                })
                .collect();

            let removed = total_before - valid.len();
            if removed > 0 {
                tracing::warn!(
                    "ToolCallSanitizer : {} / {} tool_call(s) natif(s) filtré(s)",
                    removed,
                    total_before
                );
            }

            if valid.is_empty() {
                if removed > 0 && choice.message.content.is_none() {
                    choice.message.content = Some(MessageContent::Text(
                        "(réponse Albert filtrée : tool_calls natifs invalides)".to_string(),
                    ));
                    choice.finish_reason = Some("stop".to_string());
                }
                // sinon : pas de tool_calls à l'origine, on laisse tel quel
            } else {
                choice.message.tool_calls = Some(valid);
            }
        }
        Ok(response)
    }

    fn name(&self) -> &str {
        "ToolCallSanitizerInterceptor"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{
        ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent, ToolCall,
    };

    fn make_tool_call(id: &str, name: &str) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            tool_type: "function".to_string(),
            function: FunctionCall {
                name: name.to_string(),
                arguments: "{}".to_string(),
            },
        }
    }

    fn make_response(
        tool_calls: Option<Vec<ToolCall>>,
        content: Option<&str>,
    ) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "chatcmpl-test".to_string(),
            object: "chat.completion".to_string(),
            created: 0,
            model: "openweight-code".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: content.map(|t| MessageContent::Text(t.to_string())),
                    tool_calls,
                    tool_call_id: None,
                    name: None,
                },
                finish_reason: Some("tool_calls".to_string()),
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
            service_tier: None,
        }
    }

    #[test]
    fn valid_tool_call_passes_through() {
        let response = make_response(Some(vec![make_tool_call("call_abc", "write")]), None);
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        let tcs = result.choices[0].message.tool_calls.as_ref().unwrap();
        assert_eq!(tcs.len(), 1);
        assert_eq!(tcs[0].function.name, "write");
    }

    #[test]
    fn empty_name_is_filtered() {
        let response = make_response(Some(vec![make_tool_call("c1", "")]), Some("texte"));
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        // Tous filtrés ; content était présent, donc on ne le remplace pas.
        assert!(result.choices[0].message.tool_calls.is_none());
        assert!(result.choices[0].message.content.is_some());
    }

    #[test]
    fn name_with_xml_fragment_is_filtered() {
        let bad_name = "`\n\nThe module extracts function names and parameters from XML structures like:\n<function=write_file";
        let response = make_response(Some(vec![make_tool_call("c1", bad_name)]), None);
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        assert!(result.choices[0].message.tool_calls.is_none());
        // Tous filtrés et content était null : message informatif + stop.
        match &result.choices[0].message.content {
            Some(MessageContent::Text(t)) => assert!(t.contains("filtrée")),
            _ => panic!("content textuel attendu"),
        }
        assert_eq!(result.choices[0].finish_reason.as_deref(), Some("stop"));
    }

    #[test]
    fn name_with_newline_is_filtered() {
        let response = make_response(
            Some(vec![make_tool_call("c1", "valid_part\ngarbage")]),
            None,
        );
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        assert!(result.choices[0].message.tool_calls.is_none());
    }

    #[test]
    fn name_too_long_is_filtered() {
        let long_name = "a".repeat(65);
        let response = make_response(Some(vec![make_tool_call("c1", &long_name)]), None);
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        assert!(result.choices[0].message.tool_calls.is_none());
    }

    #[test]
    fn mix_valid_and_invalid_keeps_only_valid() {
        let response = make_response(
            Some(vec![
                make_tool_call("c1", "write"),
                make_tool_call("c2", "<bogus>"),
                make_tool_call("c3", "read_file"),
            ]),
            None,
        );
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        let tcs = result.choices[0].message.tool_calls.as_ref().unwrap();
        assert_eq!(tcs.len(), 2);
        assert_eq!(tcs[0].function.name, "write");
        assert_eq!(tcs[1].function.name, "read_file");
    }

    #[test]
    fn response_without_tool_calls_is_unchanged() {
        let response = make_response(None, Some("Bonjour"));
        let result = ToolCallSanitizerInterceptor::new()
            .intercept(response)
            .unwrap();
        assert!(result.choices[0].message.tool_calls.is_none());
        assert_eq!(
            result.choices[0].finish_reason.as_deref(),
            Some("tool_calls") // inchangé : on ne touche que si tool_calls existait
        );
    }

    #[test]
    fn standard_openai_names_accepted() {
        for name in ["bash", "read_file", "x", "tool-name-42", "A_b-9"] {
            assert!(
                ToolCallSanitizerInterceptor::is_valid_function_name(name),
                "{} devrait être valide",
                name
            );
        }
    }

    #[test]
    fn invalid_chars_rejected() {
        for name in ["", "a b", "<func>", "with.dot", "with/slash", "café"] {
            assert!(
                !ToolCallSanitizerInterceptor::is_valid_function_name(name),
                "{} devrait être invalide",
                name
            );
        }
    }
}
