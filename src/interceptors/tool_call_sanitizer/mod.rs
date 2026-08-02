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

use crate::interceptors::traits::{Interception, ResponseInterceptor};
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
    fn intercept(&self, mut response: ChatCompletionResponse) -> Result<Interception> {
        let mut corrections: Vec<&'static str> = Vec::new();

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
            if removed > 0 && !corrections.contains(&"noms_outils_ecartes") {
                corrections.push("noms_outils_ecartes");
            }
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
        Ok(Interception {
            reponse: response,
            corrections,
        })
    }

    fn name(&self) -> &str {
        "ToolCallSanitizerInterceptor"
    }
}

#[cfg(test)]
mod tests;
