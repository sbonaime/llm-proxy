//! # Correction des tool calls écrits dans le texte
//!
//! Quatre formats rencontrés, convertis en JSON OpenAI :
//!
//! ```text
//! <tool_call><function=write_file><parameter=filename>toto.txt</parameter></function></tool_call>
//! <function=write_file><parameter=filename>toto.txt</parameter></function>
//! [TOOL_CALLS]terminal{"command": "date"}
//! <｜DSML｜invoke name="bash"><｜DSML｜parameter name="command" string="true">ls</｜DSML｜parameter></｜DSML｜invoke>
//! ```
//!
//! Le deuxième vient d'OpenCode, le troisième d'`openweight-medium`, le
//! quatrième de `deepseek-v4-flash`.
//!
//! La garde qui évite de se déclencher sur un format seulement cité entre
//! backticks vit dans [`backtick`].

mod backtick;

use crate::interceptors::traits::{Interception, ResponseInterceptor};
use crate::models::openai::{ChatCompletionResponse, FunctionCall, MessageContent, ToolCall};
use crate::utils::bracket_tool_call::{contains_bracket_tool_calls, parse_bracket_tool_calls};
use crate::utils::dsml_tool_call::{contains_dsml_tool_calls, parse_dsml_tool_calls};
use crate::utils::xml_tool_call::{
    contains_xml_tool_calls, parameters_to_json, parse_xml_tool_calls, ParsedToolCall,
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
#[derive(Default)]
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

impl ResponseInterceptor for ToolCallFixerInterceptor {
    fn intercept(&self, response: ChatCompletionResponse) -> Result<Interception> {
        Ok(corriger(response, None))
    }

    fn intercept_avec_outils(
        &self,
        response: ChatCompletionResponse,
        outils: &[String],
    ) -> Result<Interception> {
        Ok(corriger(response, Some(outils)))
    }

    fn name(&self) -> &str {
        "ToolCallFixerInterceptor"
    }
}

/// Convertit les appels écrits dans le texte. Avec `outils`, seuls ceux qui
/// visent un outil déclaré comptent : un exemple cité reste du texte.
fn corriger(mut response: ChatCompletionResponse, outils: Option<&[String]>) -> Interception {
    let mut corrections: Vec<&'static str> = Vec::new();
    for choice in &mut response.choices {
        let Some(content) = texte_du_message(&choice.message.content) else {
            continue;
        };

        let Some((mut parsed_tool_calls, etiquette)) = analyser(content) else {
            continue;
        };
        if let Some(outils) = outils {
            parsed_tool_calls.retain(|appel| outils.contains(&appel.function_name));
            if parsed_tool_calls.is_empty() {
                tracing::info!("🔧 Appel d'outil cité hors des outils déclarés, laissé en texte");
                continue;
            }
        }

        tracing::info!("🔧 Correction de {} tool call(s)", parsed_tool_calls.len());
        let tool_calls = en_tool_calls(parsed_tool_calls);

        // Appliquer les corrections au message
        if !tool_calls.is_empty() {
            choice.message.tool_calls = Some(tool_calls);
            choice.message.content = None;
            choice.finish_reason = Some("tool_calls".to_string());

            // Une étiquette par format : savoir lequel Albert produit encore
            // oriente le diagnostic.
            if !corrections.contains(&etiquette) {
                corrections.push(etiquette);
            }

            tracing::info!("✅ Réponse corrigée avec succès");
        }
    }

    Interception {
        reponse: response,
        corrections,
    }
}

/// Le texte d'un message, quelle que soit sa forme, `None` s'il est vide.
fn texte_du_message(contenu: &Option<MessageContent>) -> Option<&str> {
    let texte = match contenu.as_ref()? {
        MessageContent::Text(texte) => texte.as_str(),
        MessageContent::Parts(parts) => parts.iter().find_map(|p| p.text.as_deref())?,
    };
    (!texte.is_empty()).then_some(texte)
}

/// Signature commune des parseurs de format.
type Parseur = fn(&str) -> Result<Vec<ParsedToolCall>>;

/// Reconnaît le format des tool calls écrits dans le texte et les parse ; rend
/// aussi l'étiquette de correction du format. La détection ignore les
/// segments entre backticks, un format cité en markdown ne doit rien déclencher.
fn analyser(content: &str) -> Option<(Vec<ParsedToolCall>, &'static str)> {
    let stripped = strip_backtick_segments(content);
    let (format, etiquette, parser): (&str, &'static str, Parseur) =
        if contains_xml_tool_calls(&stripped) {
            ("XML", "tool_calls_xml", parse_xml_tool_calls)
        } else if contains_bracket_tool_calls(&stripped) {
            (
                "[TOOL_CALLS]",
                "tool_calls_crochets",
                parse_bracket_tool_calls,
            )
        } else if contains_dsml_tool_calls(&stripped) {
            ("DSML", "tool_calls_dsml", parse_dsml_tool_calls)
        } else {
            return None;
        };

    tracing::debug!("Tool calls {format} détectés dans la réponse, correction en cours...");

    let calls = match parser(content) {
        Ok(calls) => calls,
        Err(e) => {
            tracing::warn!("Erreur lors du parsing des tool calls {format}: {e}");
            return None;
        }
    };

    (!calls.is_empty()).then_some((calls, etiquette))
}

/// Convertit les tool calls parsés au format OpenAI, en écartant ceux dont les
/// paramètres ne se sérialisent pas.
fn en_tool_calls(parses: Vec<ParsedToolCall>) -> Vec<ToolCall> {
    let mut tool_calls = Vec::new();
    for parsed in parses {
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
            id: ToolCallFixerInterceptor::generate_tool_call_id(),
            tool_type: "function".to_string(),
            function: FunctionCall {
                name: parsed.function_name.clone(),
                arguments,
            },
        });

        tracing::debug!("Tool call corrigé: {}", parsed.function_name);
    }
    tool_calls
}

#[cfg(test)]
mod tests;
