//! # Intercepteur de réparation des arguments de tool call
//!
//! Les `tool_calls` reconstruits par [`super::tool_call_fixer`] portent des
//! arguments sérialisés par le proxy, donc toujours valides. Ceux qu'Albert
//! renvoie nativement, en revanche, traversaient le pipeline sans qu'on
//! regarde jamais leur champ `function.arguments` : un JSON tronqué ou
//! comportant une virgule surnuméraire arrivait tel quel chez le client, qui
//! ne pouvait qu'abandonner l'appel d'outil.
//!
//! Cet intercepteur passe chaque `arguments` par [`crate::utils::json_repair`].
//! Trois issues possibles :
//!
//! - déjà valide : rien n'est touché, cas de très loin le plus fréquent ;
//! - réparé : la chaîne corrigée remplace l'originale, avec un log `WARN` qui
//!   montre les deux versions ;
//! - irréparable : les arguments partent inchangés, avec un log `WARN`.
//!
//! Le choix de transmettre tels quels des arguments irréparables plutôt que
//! de les remplacer par `{}` est délibéré : un objet vide donnerait un appel
//! d'outil syntaxiquement correct mais dépourvu de ses paramètres, que le
//! client exécuterait pour de bon. Mieux vaut lui laisser voir l'erreur.

use crate::interceptors::traits::{Interception, ResponseInterceptor};
use crate::models::openai::ChatCompletionResponse;
use crate::utils::format_body_preview;
use crate::utils::json_repair::{reparer, Reparation};
use anyhow::Result;

/// Longueur maximale (en caractères) des arguments repris dans les logs.
const APERCU_ARGUMENTS_MAX_CHARS: usize = 160;

pub struct ToolCallArgsRepairInterceptor;

impl ToolCallArgsRepairInterceptor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ToolCallArgsRepairInterceptor {
    fn default() -> Self {
        Self::new()
    }
}

impl ResponseInterceptor for ToolCallArgsRepairInterceptor {
    fn intercept(&self, mut response: ChatCompletionResponse) -> Result<Interception> {
        let mut corrections: Vec<&'static str> = Vec::new();

        for choice in &mut response.choices {
            let Some(tool_calls) = choice.message.tool_calls.as_mut() else {
                continue;
            };

            for tool_call in tool_calls.iter_mut() {
                match reparer(&tool_call.function.arguments) {
                    Reparation::Inutile => {}
                    Reparation::Reussie(arguments) => {
                        tracing::warn!(
                            "🩹 Arguments JSON réparés pour {} (id={}) : {} -> {}",
                            tool_call.function.name,
                            tool_call.id,
                            format_body_preview(
                                &tool_call.function.arguments,
                                APERCU_ARGUMENTS_MAX_CHARS
                            ),
                            format_body_preview(&arguments, APERCU_ARGUMENTS_MAX_CHARS)
                        );
                        tool_call.function.arguments = arguments;
                        if !corrections.contains(&"arguments_json_repares") {
                            corrections.push("arguments_json_repares");
                        }
                    }
                    Reparation::Echouee => {
                        // Comptée aussi : un argument irréparable transmis tel
                        // quel est une anomalie qu'il faut pouvoir suivre.
                        if !corrections.contains(&"arguments_json_irreparables") {
                            corrections.push("arguments_json_irreparables");
                        }
                        tracing::warn!(
                            "⚠️ Arguments JSON irréparables pour {} (id={}), transmis tels quels : {}",
                            tool_call.function.name,
                            tool_call.id,
                            format_body_preview(
                                &tool_call.function.arguments,
                                APERCU_ARGUMENTS_MAX_CHARS
                            )
                        );
                    }
                }
            }
        }
        Ok(Interception {
            reponse: response,
            corrections,
        })
    }

    fn name(&self) -> &str {
        "ToolCallArgsRepairInterceptor"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Choice, FunctionCall, Message, MessageContent, ToolCall};

    fn tool_call_avec(arguments: &str) -> ToolCall {
        ToolCall {
            id: "call_abc".to_string(),
            tool_type: "function".to_string(),
            function: FunctionCall {
                name: "write_file".to_string(),
                arguments: arguments.to_string(),
            },
        }
    }

    fn reponse_avec(tool_calls: Option<Vec<ToolCall>>) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "chatcmpl-test".to_string(),
            object: "chat.completion".to_string(),
            created: 0,
            model: "openweight-code".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: None,
                    tool_calls,
                    tool_call_id: None,
                    name: None,
                    reasoning: None,
                    reasoning_content: None,
                },
                finish_reason: Some("tool_calls".to_string()),
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
            service_tier: None,
        }
    }

    /// Lit les arguments du premier tool call de la réponse.
    fn arguments(response: &ChatCompletionResponse) -> &str {
        &response.choices[0].message.tool_calls.as_ref().unwrap()[0]
            .function
            .arguments
    }

    #[test]
    fn arguments_valides_inchanges() {
        let attendu = r#"{"chemin": "toto.txt"}"#;
        let response = ToolCallArgsRepairInterceptor::new()
            .intercept(reponse_avec(Some(vec![tool_call_avec(attendu)])))
            .unwrap()
            .reponse;
        assert_eq!(arguments(&response), attendu);
    }

    #[test]
    fn accolade_manquante_reparee() {
        let response = ToolCallArgsRepairInterceptor::new()
            .intercept(reponse_avec(Some(vec![tool_call_avec(
                r#"{"chemin": "toto.txt""#,
            )])))
            .unwrap()
            .reponse;
        assert_eq!(arguments(&response), r#"{"chemin": "toto.txt"}"#);
    }

    #[test]
    fn arguments_vides_deviennent_objet_vide() {
        let response = ToolCallArgsRepairInterceptor::new()
            .intercept(reponse_avec(Some(vec![tool_call_avec("")])))
            .unwrap()
            .reponse;
        assert_eq!(arguments(&response), "{}");
    }

    /// Des arguments irréparables sont transmis intacts : le client doit voir
    /// l'erreur plutôt que d'exécuter un appel amputé de ses paramètres.
    #[test]
    fn arguments_irreparables_transmis_intacts() {
        let brut = r#"{"chemin":"#;
        let response = ToolCallArgsRepairInterceptor::new()
            .intercept(reponse_avec(Some(vec![tool_call_avec(brut)])))
            .unwrap()
            .reponse;
        assert_eq!(arguments(&response), brut);
    }

    #[test]
    fn reponse_sans_tool_calls_inchangee() {
        let mut entree = reponse_avec(None);
        entree.choices[0].message.content = Some(MessageContent::Text("bonjour".to_string()));
        let response = ToolCallArgsRepairInterceptor::new()
            .intercept(entree)
            .unwrap()
            .reponse;
        assert!(response.choices[0].message.tool_calls.is_none());
    }

    /// Chaque tool call est traité indépendamment : un argument cassé n'empêche
    /// pas la réparation des suivants.
    #[test]
    fn plusieurs_tool_calls_traites_independamment() {
        let response = ToolCallArgsRepairInterceptor::new()
            .intercept(reponse_avec(Some(vec![
                tool_call_avec(r#"{"a": 1,}"#),
                tool_call_avec(r#"{"b": 2}"#),
                tool_call_avec(r#"{"c": [3"#),
            ])))
            .unwrap()
            .reponse;

        let tool_calls = response.choices[0].message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls[0].function.arguments, r#"{"a": 1}"#);
        assert_eq!(tool_calls[1].function.arguments, r#"{"b": 2}"#);
        assert_eq!(tool_calls[2].function.arguments, r#"{"c": [3]}"#);
    }
}
