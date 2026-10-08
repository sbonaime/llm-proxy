//! # Contrat des intercepteurs et enchaînement
//!
//! Un intercepteur reçoit une réponse OpenAI et en rend une autre, corrigée ou
//! inchangée. Le trait [`ResponseInterceptor`] tient en deux méthodes,
//! `intercept` et `name`, ce dernier ne servant qu'aux logs.
//!
//! [`InterceptorPipeline`] les enchaîne dans l'ordre où ils ont été ajoutés,
//! la sortie de l'un devenant l'entrée du suivant. Un maillon qui échoue
//! interrompt la chaîne : mieux vaut remonter l'erreur que livrer au client
//! une réponse à demi corrigée.

use crate::models::openai::ChatCompletionResponse;
use anyhow::Result;

/// Ce qu'un intercepteur rend : la réponse et ce qu'il y a corrigé.
///
/// Les étiquettes sont des chaînes statiques nommant le type de correction
/// (`tool_calls_xml`, `arguments_json_repares`...) et non le nombre d'éléments
/// touchés : ce qui se suit dans le temps est la proportion de réponses ayant
/// demandé une réparation, pas le volume réparé. Une liste vide signifie que
/// l'intercepteur a laissé la réponse intacte, ce qui est le cas courant.
///
/// Rendre ces étiquettes plutôt que d'enregistrer une métrique sur place garde
/// les intercepteurs ignorants des compteurs, donc testables tels quels.
pub struct Interception {
    pub reponse: ChatCompletionResponse,
    pub corrections: Vec<&'static str>,
}

/// Trait pour les intercepteurs de réponse
/// Chaque intercepteur peut transformer une réponse avant qu'elle soit renvoyée au client
pub trait ResponseInterceptor: Send + Sync {
    /// Applique une transformation sur la réponse
    fn intercept(&self, response: ChatCompletionResponse) -> Result<Interception>;

    /// La même, en connaissant les outils que la requête déclare.
    fn intercept_avec_outils(
        &self,
        response: ChatCompletionResponse,
        _outils: &[String],
    ) -> Result<Interception> {
        self.intercept(response)
    }

    /// Nom de l'intercepteur pour le logging
    fn name(&self) -> &str;
}

/// Pipeline d'intercepteurs qui applique les transformations séquentiellement
#[derive(Default)]
pub struct InterceptorPipeline {
    interceptors: Vec<Box<dyn ResponseInterceptor>>,
}

impl InterceptorPipeline {
    /// Crée un nouveau pipeline vide
    pub fn new() -> Self {
        Self {
            interceptors: Vec::new(),
        }
    }

    /// Ajoute un intercepteur au pipeline
    pub fn add<I: ResponseInterceptor + 'static>(mut self, interceptor: I) -> Self {
        self.interceptors.push(Box::new(interceptor));
        self
    }

    /// Applique tous les intercepteurs séquentiellement sur la réponse, en
    /// rassemblant les étiquettes des corrections faites par chacun. `outils`
    /// nomme les outils déclarés par la requête.
    pub fn apply(
        &self,
        mut response: ChatCompletionResponse,
        outils: &[String],
    ) -> Result<Interception> {
        tracing::debug!(
            "Application du pipeline ({} intercepteurs)",
            self.interceptors.len()
        );

        let mut corrections: Vec<&'static str> = Vec::new();
        for interceptor in &self.interceptors {
            tracing::trace!("Application de l'intercepteur: {}", interceptor.name());
            let interception = interceptor.intercept_avec_outils(response, outils)?;
            response = interception.reponse;
            corrections.extend(interception.corrections);
        }

        tracing::debug!("Pipeline appliqué avec succès");
        Ok(Interception {
            reponse: response,
            corrections,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Choice, Message, MessageContent};

    /// Intercepteur de test qui préfixe le contenu et signale une correction.
    struct PrefixInterceptor {
        prefix: String,
    }

    impl ResponseInterceptor for PrefixInterceptor {
        fn intercept(&self, mut response: ChatCompletionResponse) -> Result<Interception> {
            for choice in &mut response.choices {
                if let Some(MessageContent::Text(text)) = &choice.message.content {
                    choice.message.content =
                        Some(MessageContent::Text(format!("{}{}", self.prefix, text)));
                }
            }
            Ok(Interception {
                reponse: response,
                corrections: vec!["prefixe"],
            })
        }

        fn name(&self) -> &str {
            "PrefixInterceptor"
        }
    }

    fn create_test_response(content: &str) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "test-123".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "test-model".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: Some(MessageContent::Text(content.to_string())),
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
                    reasoning: None,
                    reasoning_content: None,
                },
                finish_reason: Some("stop".to_string()),
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
            service_tier: None,
        }
    }

    /// Le contrat du pipeline : la sortie de chaque maillon alimente le
    /// suivant, dans l'ordre d'ajout et les étiquettes de correction de tous
    /// les maillons se cumulent. Le comportement de chaque intercepteur réel
    /// est vérifié dans son propre module.
    #[test]
    fn les_maillons_s_enchainent_dans_l_ordre_en_cumulant_leurs_etiquettes() {
        let pipeline = InterceptorPipeline::new()
            .add(PrefixInterceptor {
                prefix: "[A] ".to_string(),
            })
            .add(PrefixInterceptor {
                prefix: "[B] ".to_string(),
            });

        let result = pipeline.apply(create_test_response("Hello"), &[]).unwrap();

        assert_eq!(
            result.reponse.choices[0].message.content,
            Some(MessageContent::Text("[B] [A] Hello".to_string()))
        );
        assert_eq!(result.corrections, vec!["prefixe", "prefixe"]);
    }
}
