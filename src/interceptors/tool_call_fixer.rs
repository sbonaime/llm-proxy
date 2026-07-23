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

use crate::interceptors::traits::ResponseInterceptor;
use crate::models::openai::{ChatCompletionResponse, FunctionCall, MessageContent, ToolCall};
use crate::utils::bracket_tool_call::{contains_bracket_tool_calls, parse_bracket_tool_calls};
use crate::utils::xml_tool_call::{contains_xml_tool_calls, parameters_to_json, parse_xml_tool_calls};
use anyhow::Result;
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

/// Retire les segments entre backticks (` `...` ` et ` ```...``` `) du contenu.
///
/// Un vrai tool call peut être précédé d'un préambule textuel (ex: "Je vais
/// naviguer...\n<tool_call>..."), mais les citations markdown d'exemples de
/// tool calls (XML ou `[TOOL_CALLS]`) sont toujours encadrées par des
/// backticks. On les retire avant de tester la présence d'un tool call réel,
/// pour qu'un contenu qui ne fait que *citer* le format ne déclenche pas
/// l'intercepteur.
fn strip_backtick_segments(content: &str) -> String {
    // Retire d'abord les blocs à triple backtick, puis les spans à backtick simple.
    let mut stripped = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '`' {
            // Détecte un triple backtick.
            if chars.peek() == Some(&'`') {
                chars.next();
                if chars.peek() == Some(&'`') {
                    chars.next();
                    // Saute jusqu'au ``` de fermeture.
                    loop {
                        match chars.next() {
                            Some('`') if chars.peek() == Some(&'`') => {
                                chars.next();
                                if chars.peek() == Some(&'`') {
                                    chars.next();
                                    break;
                                }
                            }
                            None => break,
                            _ => {}
                        }
                    }
                    continue;
                }
                // Deux backticks (pas trois) : traité comme du code inline vide.
                continue;
            }
            // Backtick simple : saute jusqu'au backtick de fermeture.
            loop {
                match chars.next() {
                    Some('`') | None => break,
                    _ => {}
                }
            }
            continue;
        }
        stripped.push(c);
    }
    stripped
}

impl ResponseInterceptor for ToolCallFixerInterceptor {
    fn intercept(&self, mut response: ChatCompletionResponse) -> Result<ChatCompletionResponse> {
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

                tracing::info!("✅ Réponse corrigée avec succès");
            }
        }

        Ok(response)
    }

    fn name(&self) -> &str {
        "ToolCallFixerInterceptor"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Choice, Message, MessageContent};

    fn create_malformed_response(content: &str) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "chatcmpl-test".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "openweight-code".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: Some(MessageContent::Text(content.to_string())),
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
                },
                finish_reason: Some("stop".to_string()),
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
            service_tier: None,
        }
    }

    #[test]
    fn test_fix_single_tool_call() {
        let xml_content = r#"<tool_call>
<function=write_file>
<parameter=filename>
toto.txt
</parameter>
<parameter=content>
toto
</parameter>
</function>
</tool_call>"#;

        let response = create_malformed_response(xml_content);
        let interceptor = ToolCallFixerInterceptor::new();
        
        let result = interceptor.intercept(response).unwrap();

        assert_eq!(result.choices.len(), 1);
        let choice = &result.choices[0];

        // Le contenu doit être vide
        assert!(choice.message.content.is_none());

        // finish_reason doit être "tool_calls"
        assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));

        // tool_calls doit être rempli
        assert!(choice.message.tool_calls.is_some());
        let tool_calls = choice.message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 1);

        // Vérifier le tool call : ID de 9 caractères hexadécimaux, conforme
        // à la contrainte de longueur imposée par l'API Albert (cf. shorten_id
        // dans albert_client.rs et generate_tool_call_id ci-dessus).
        let tool_call = &tool_calls[0];
        assert_eq!(tool_call.id.len(), 9);
        assert!(tool_call.id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(tool_call.tool_type, "function");
        assert_eq!(tool_call.function.name, "write_file");

        // Vérifier les arguments JSON
        let args: serde_json::Value = serde_json::from_str(&tool_call.function.arguments).unwrap();
        assert_eq!(args["filename"], "toto.txt");
        assert_eq!(args["content"], "toto");
    }

    #[test]
    fn test_fix_multiple_tool_calls() {
        let xml_content = r#"<tool_call>
<function=read_file>
<parameter=filename>input.txt</parameter>
</function>
</tool_call>
<tool_call>
<function=write_file>
<parameter=filename>output.txt</parameter>
<parameter=content>result</parameter>
</function>
</tool_call>"#;

        let response = create_malformed_response(xml_content);
        let interceptor = ToolCallFixerInterceptor::new();
        
        let result = interceptor.intercept(response).unwrap();

        let tool_calls = result.choices[0].message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 2);
        
        assert_eq!(tool_calls[0].function.name, "read_file");
        assert_eq!(tool_calls[1].function.name, "write_file");

        // Vérifier que les IDs sont uniques
        assert_ne!(tool_calls[0].id, tool_calls[1].id);
    }

    #[test]
    fn test_no_modification_for_normal_response() {
        let normal_content = "Ceci est une réponse textuelle normale sans tool calls.";
        let response = create_malformed_response(normal_content);
        let interceptor = ToolCallFixerInterceptor::new();
        
        let result = interceptor.intercept(response.clone()).unwrap();

        // Rien ne doit changer
        assert_eq!(
            result.choices[0].message.content,
            Some(MessageContent::Text(normal_content.to_string()))
        );
        assert!(result.choices[0].message.tool_calls.is_none());
        assert_eq!(result.choices[0].finish_reason.as_deref(), Some("stop"));
    }

    #[test]
    fn test_no_modification_for_empty_content() {
        let mut response = create_malformed_response("");
        response.choices[0].message.content = None;
        
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        assert!(result.choices[0].message.content.is_none());
        assert!(result.choices[0].message.tool_calls.is_none());
    }

    #[test]
    fn test_tool_call_id_generation() {
        let id1 = ToolCallFixerInterceptor::generate_tool_call_id();
        let id2 = ToolCallFixerInterceptor::generate_tool_call_id();

        assert!(id1.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(id2.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(id1, id2);
        assert_eq!(id1.len(), 9);
        assert_eq!(id2.len(), 9);
    }

    #[test]
    fn test_real_albert_malformed_response() {
        // Exemple réel de réponse Albert
        let xml_content = r#"<tool_call>
<function=write_file>
<parameter=filename>
toto.txt
</parameter>
<parameter=content>
toto
</parameter>
</function>
</tool_call>"#;

        let mut response = create_malformed_response(xml_content);
        response.id = "chatcmpl-9886eb55d592c8cb".to_string();
        
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        assert!(result.choices[0].message.content.is_none());
        assert_eq!(result.choices[0].finish_reason.as_deref(), Some("tool_calls"));
        
        let tool_calls = result.choices[0].message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 1);
        assert_eq!(tool_calls[0].function.name, "write_file");
    }

    /// Reproduit le bug observé le 2026-05-11 : Albert renvoie un préambule textuel
    /// suivi d'un vrai tool call XML. L'ancien garde `starts_with` ignorait ce cas
    /// car le content ne commençait pas par `<tool_call>`.
    #[test]
    fn test_fix_tool_call_with_text_preamble() {
        let content = "I'll navigate to the specified directory. Let me check if it exists and then change to that directory.\n\
                       <tool_call>\n\
                       <function=bash>\n\
                       <parameter=command>ls -la</parameter>\n\
                       </function>\n\
                       </tool_call>";

        let response = create_malformed_response(content);
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        let choice = &result.choices[0];
        assert!(
            choice.message.content.is_none(),
            "Le content doit être vidé quand un vrai tool call est présent après un préambule"
        );
        assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));
        let tool_calls = choice.message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 1);
        assert_eq!(tool_calls[0].function.name, "bash");
        let args: serde_json::Value =
            serde_json::from_str(&tool_calls[0].function.arguments).unwrap();
        assert_eq!(args["command"], "ls -la");
    }

    /// Reproduit le bug observé chez OpenCode le 2026-05-10 : quand l'utilisateur
    /// demande au modèle de décrire `xml_tool_call.rs`, Qwen3-Coder répond avec
    /// une prose qui *cite* du XML (typiquement dans des backticks markdown ou
    /// des blocs de code). Le parser glouton attrapait ces mentions textuelles
    /// et fabriquait des tool_calls invalides, faisant remonter à OpenCode
    /// l'erreur "Model tried to call unavailable tool '...'".
    ///
    /// L'intercepteur doit ignorer les contents qui ne *commencent pas* par
    /// `<tool_call>` ou `<function=` (après trim_start).
    #[test]
    fn test_skip_when_content_is_prose_mentioning_xml() {
        // Reproduit fidèlement le bug observé chez OpenCode le 2026-05-10.
        // Quand l'utilisateur demande de décrire xml_tool_call.rs, Qwen3-Coder
        // écrit une prose qui *cite* des balises complètes XML dans des
        // backticks markdown :
        //   - `<function=...></function>`
        //   - `<tool_call><function=...></function></tool_call>`
        // Le parser glouton attrapait ces blocs et fabriquait des tool_calls
        // invalides (avec `name=...`), faisant remonter à OpenCode l'erreur
        // "Model tried to call unavailable tool '...'".
        //
        // L'intercepteur doit ignorer les contents qui ne commencent pas par
        // `<tool_call>` ou `<function=` (après trim_start).
        let prose_with_xml_examples = "Voici les deux formats supportés :\n\
- avec wrapper : `<tool_call><function=foo></function></tool_call>`\n\
- sans wrapper : `<function=bar></function>`";

        let response = create_malformed_response(prose_with_xml_examples);
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        let choice = &result.choices[0];
        assert!(
            choice.message.content.is_some(),
            "Le content ne doit pas avoir été vidé : aucun vrai tool call dans une prose"
        );
        assert!(
            choice.message.tool_calls.is_none(),
            "Aucun tool_call ne doit être fabriqué à partir de mentions textuelles"
        );
        assert_eq!(
            choice.finish_reason.as_deref(),
            Some("stop"),
            "finish_reason ne doit pas avoir été modifié vers tool_calls"
        );
    }

    /// Reproduit le bug observé le 2026-07-19 sur WhatsApp (self-chat, modèle
    /// `openweight-medium` / Mistral-Small-3.2-24B) : Albert répond avec le
    /// jeton `[TOOL_CALLS]` suivi directement du nom de fonction et d'un objet
    /// JSON, sans le wrapper XML `<tool_call>`. Le message brut non corrigé
    /// était livré tel quel à l'utilisateur au lieu d'exécuter l'outil.
    #[test]
    fn test_fix_bracket_tool_call_format() {
        let content = r#"[TOOL_CALLS]terminal{"command": "date"}"#;

        let response = create_malformed_response(content);
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        let choice = &result.choices[0];
        assert!(choice.message.content.is_none());
        assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));

        let tool_calls = choice.message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 1);
        assert_eq!(tool_calls[0].function.name, "terminal");
        assert_eq!(tool_calls[0].id.len(), 9);

        let args: serde_json::Value =
            serde_json::from_str(&tool_calls[0].function.arguments).unwrap();
        assert_eq!(args["command"], "date");
    }

    #[test]
    fn test_fix_bracket_tool_call_with_text_preamble() {
        let content = "Je vérifie l'heure du système.\n[TOOL_CALLS]terminal{\"command\": \"date\"}";

        let response = create_malformed_response(content);
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        let choice = &result.choices[0];
        assert!(choice.message.content.is_none());
        assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(choice.message.tool_calls.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn test_skip_when_bracket_format_only_in_backticks() {
        let prose = "Le format ressemble à `[TOOL_CALLS]terminal{\"command\": \"date\"}`, \
                      c'est un exemple cité, pas un vrai appel.";

        let response = create_malformed_response(prose);
        let interceptor = ToolCallFixerInterceptor::new();
        let result = interceptor.intercept(response).unwrap();

        let choice = &result.choices[0];
        assert!(choice.message.content.is_some());
        assert!(choice.message.tool_calls.is_none());
        assert_eq!(choice.finish_reason.as_deref(), Some("stop"));
    }
}
