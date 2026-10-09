//! # Intercepteur de sanitisation des tool_calls natifs Albert
//!
//! Le parser de vLLM est glouton : les `tool_calls` natifs d'Albert arrivent
//! parfois avec un `function.name` fait de prose markdown, de balises ou de
//! backticks. OpenCode les rejette alors par
//! `Model tried to call unavailable tool '<fragment>'`.
//!
//! Chaque nom est validé contre `^[a-zA-Z0-9_-]{1,64}$`, la spécification
//! OpenAI. Un nom hors de cette forme est forcément corrompu, pas de faux
//! positif possible.
//!
//! Un appel vers un outil que la requête ne déclare pas est écarté aussi quand
//! il accompagne du texte : vLLM sort en appel natif un exemple que le modèle
//! ne faisait que citer. Seul dans la réponse, il passe : le client répond
//! que l'outil n'existe pas et le modèle se reprend.
//!
//! Si tous les appels d'un choix sont écartés, `finish_reason` passe à `stop` ;
//! sans texte, le proxy en remet un.

use crate::interceptors::tool_call_fixer::texte_du_message;
use crate::interceptors::traits::{Interception, ResponseInterceptor};
use crate::models::openai::{ChatCompletionResponse, Choice, MessageContent};
use anyhow::Result;

/// Longueur maximale d'un nom de fonction selon la spec OpenAI.
const MAX_FUNCTION_NAME_LEN: usize = 64;

#[derive(Default)]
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

impl ResponseInterceptor for ToolCallSanitizerInterceptor {
    fn intercept(&self, response: ChatCompletionResponse) -> Result<Interception> {
        Ok(Self::filtrer(response, None))
    }

    fn intercept_avec_outils(
        &self,
        response: ChatCompletionResponse,
        outils: &[String],
    ) -> Result<Interception> {
        Ok(Self::filtrer(response, Some(outils)))
    }

    fn name(&self) -> &str {
        "ToolCallSanitizerInterceptor"
    }
}

impl ToolCallSanitizerInterceptor {
    /// Écarte les appels natifs au nom corrompu et, quand `outils` est connu,
    /// ceux qui visent un outil que la requête ne déclare pas, sauf dans une
    /// réponse sans texte.
    fn filtrer(mut response: ChatCompletionResponse, outils: Option<&[String]>) -> Interception {
        let mut corrections: Vec<&'static str> = Vec::new();

        for choice in &mut response.choices {
            let Some(tool_calls) = choice.message.tool_calls.take() else {
                continue;
            };
            let a_du_texte = texte_du_message(&choice.message.content)
                .is_some_and(|texte| !texte.trim().is_empty());
            let outils = outils.filter(|_| a_du_texte);

            let total_before = tool_calls.len();
            let valid: Vec<_> = tool_calls
                .into_iter()
                .filter(|tc| {
                    let Some(motif) = Self::motif_de_rejet(&tc.function.name, outils) else {
                        return true;
                    };
                    tracing::warn!(
                        "Tool call natif rejeté ({motif}) : id={}, name={:?}",
                        tc.id,
                        Self::truncate_for_log(&tc.function.name)
                    );
                    false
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

            if !valid.is_empty() {
                choice.message.tool_calls = Some(valid);
            } else if removed > 0 {
                Self::finir_en_texte(choice);
            }
        }
        Interception {
            reponse: response,
            corrections,
        }
    }

    /// Pourquoi cet appel est écarté : nom corrompu, ou outil que la requête
    /// ne déclare pas. `None` quand il passe.
    fn motif_de_rejet(nom: &str, outils: Option<&[String]>) -> Option<&'static str> {
        if !Self::is_valid_function_name(nom) {
            return Some("nom invalide");
        }
        if outils.is_some_and(|declares| !declares.iter().any(|declare| declare == nom)) {
            return Some("outil non déclaré");
        }
        None
    }

    /// Plus aucun appel : la réponse finit en texte, sinon le client attend un
    /// outil qui ne viendra pas. Un autre motif de fin, `length` surtout,
    /// reste tel quel.
    fn finir_en_texte(choice: &mut Choice) {
        if choice.message.content.is_none() {
            choice.message.content = Some(MessageContent::Text(
                "(réponse Albert filtrée : tool_calls natifs invalides)".to_string(),
            ));
        }
        if choice.finish_reason.as_deref() == Some("tool_calls") {
            choice.finish_reason = Some("stop".to_string());
        }
    }
}

#[cfg(test)]
mod tests;
