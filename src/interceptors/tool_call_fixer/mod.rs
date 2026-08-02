//! # Intercepteur de correction des tool calls mal formés
//!
//! Ce module contient l'intercepteur principal qui détecte et corrige les tool calls
//! mal formés en les convertissant au format JSON standard d'OpenAI.
//!
//! ## Formats supportés
//!
//! ### Format XML, avec wrapper `<tool_call>`
//! ```xml
//! <tool_call>
//! <function=write_file>
//! <parameter=filename>toto.txt</parameter>
//! <parameter=content>Hello</parameter>
//! </function>
//! </tool_call>
//! ```
//!
//! ### Format XML, sans wrapper (format OpenCode)
//! ```xml
//! <function=write_file>
//! <parameter=filename>toto.txt</parameter>
//! <parameter=content>Hello</parameter>
//! </function>
//! ```
//!
//! ### Format `[TOOL_CALLS]` (observé avec `openweight-medium` / Mistral-Small)
//! ```text
//! [TOOL_CALLS]terminal{"command": "date"}
//! ```
//!
//! Ces formats sont automatiquement détectés et convertis en format JSON OpenAI standard.
//!
//! La garde anti-faux-positif (ne pas se déclencher sur un format seulement
//! *cité* entre backticks) vit dans le sous-module [`backtick`].

mod backtick;

use crate::interceptors::traits::{Interception, ResponseInterceptor};
use crate::models::openai::{ChatCompletionResponse, FunctionCall, MessageContent, ToolCall};
use crate::utils::bracket_tool_call::{contains_bracket_tool_calls, parse_bracket_tool_calls};
use crate::utils::xml_tool_call::{
    contains_xml_tool_calls, parameters_to_json, parse_xml_tool_calls,
};
use anyhow::Result;
use backtick::strip_backtick_segments;
use uuid::Uuid;

/// Intercepteur qui corrige les tool calls au format XML en les convertissant au format JSON OpenAI
///
/// Cet intercepteur analyse le contenu textuel de chaque réponse et :
/// 1. Détecte la présence de tool calls XML (avec ou sans wrapper)
/// 2. Parse les tool calls XML pour extraire fonction et paramètres
/// 3. Convertit en format JSON OpenAI standard avec génération d'ID unique
/// 4. Nettoie le message (supprime le contenu, ajoute les tool_calls, change finish_reason)
pub struct ToolCallFixerInterceptor;

impl ToolCallFixerInterceptor {
    pub fn new() -> Self {
        Self
    }

    /// Génère un ID court pour un tool call (9 caractères hexadécimaux)
    ///
    /// L'API Albert rejette les IDs de tool calls trop longs.
    /// On génère directement un ID court et unique.
    fn generate_tool_call_id() -> String {
        let uuid_str = Uuid::new_v4().simple().to_string();
        uuid_str[..9].to_string()
    }
}

impl Default for ToolCallFixerInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl ResponseInterceptor for ToolCallFixerInterceptor {
    fn intercept(&self, mut response: ChatCompletionResponse) -> Result<Interception> {
        let mut corrections: Vec<&'static str> = Vec::new();

        for choice in &mut response.choices {
            // Extraire le contenu textuel du message
            let content = match &choice.message.content {
                Some(MessageContent::Text(text)) if !text.is_empty() => text,
                Some(MessageContent::Parts(parts)) => {
                    // Chercher la première partie texte dans les parties multimodales
                    match parts.iter().find_map(|p| p.text.as_ref()) {
                        Some(text) if !text.is_empty() => text,
                        _ => continue,
                    }
                }
                None => continue,
                _ => continue,
            };

            // Garde anti-faux-positif : ignorer les contenus où un format de
            // tool call n'apparaît QUE dans des segments entre backticks
            // (citations markdown, ex: la docstring de ce module lui-même
            // citée en exemple). On retire tous les segments `...` du contenu
            // puis on détecte le format sur le texte nettoyé.
            let stripped = strip_backtick_segments(content);
            let is_xml = contains_xml_tool_calls(&stripped);
            let is_bracket = !is_xml && contains_bracket_tool_calls(&stripped);

            if !is_xml && !is_bracket {
                continue;
            }

            // Parser selon le format détecté. Le parsing s'effectue sur
            // `content` (non tronqué) : le garde ci-dessus ne sert qu'à
            // décider *si* on corrige, pas à fournir le texte à parser.
            let parsed_tool_calls = if is_xml {
                tracing::debug!("Tool calls XML détectés dans la réponse, correction en cours...");
                match parse_xml_tool_calls(content) {
                    Ok(calls) => calls,
                    Err(e) => {
                        tracing::warn!("Erreur lors du parsing des tool calls XML: {}", e);
                        continue;
                    }
                }
            } else {
                tracing::debug!(
                    "Tool calls [TOOL_CALLS] détectés dans la réponse, correction en cours..."
                );
                match parse_bracket_tool_calls(content) {
                    Ok(calls) => calls,
                    Err(e) => {
                        tracing::warn!("Erreur lors du parsing des tool calls [TOOL_CALLS]: {}", e);
                        continue;
                    }
                }
            };

            if parsed_tool_calls.is_empty() {
                continue;
            }

            tracing::info!("🔧 Correction de {} tool call(s)", parsed_tool_calls.len());

            // Convertir les tool calls parsés en format OpenAI
            let mut tool_calls = Vec::new();
            for parsed in parsed_tool_calls {
                let arguments = match parameters_to_json(&parsed.parameters) {
                    Ok(json) => json,
                    Err(e) => {
                        tracing::warn!(
                            "Erreur lors de la conversion des paramètres en JSON pour {}: {}",
                            parsed.function_name,
                            e
                        );
                        continue;
                    }
                };

                tool_calls.push(ToolCall {
                    id: Self::generate_tool_call_id(),
                    tool_type: "function".to_string(),
                    function: FunctionCall {
                        name: parsed.function_name.clone(),
                        arguments,
                    },
                });

                tracing::debug!("Tool call corrigé: {}", parsed.function_name);
            }

            // Appliquer les corrections au message
            if !tool_calls.is_empty() {
                choice.message.tool_calls = Some(tool_calls);
                choice.message.content = None;
                choice.finish_reason = Some("tool_calls".to_string());

                // Deux étiquettes distinctes : savoir lequel des deux formats
                // mal formés Albert produit encore oriente le diagnostic.
                let etiquette = if is_xml {
                    "tool_calls_xml"
                } else {
                    "tool_calls_crochets"
                };
                if !corrections.contains(&etiquette) {
                    corrections.push(etiquette);
                }

                tracing::info!("✅ Réponse corrigée avec succès");
            }
        }

        Ok(Interception {
            reponse: response,
            corrections,
        })
    }

    fn name(&self) -> &str {
        "ToolCallFixerInterceptor"
    }
}

#[cfg(test)]
mod tests;
