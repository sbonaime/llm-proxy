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

/// Ce qu'un intercepteur rend : la réponse, et ce qu'il y a corrigé.
///
/// Les étiquettes sont des chaînes statiques nommant le type de correction
/// (`tool_calls_xml`, `arguments_json_repares`...), et non le nombre d'éléments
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

    /// Nom de l'intercepteur pour le logging
    fn name(&self) -> &str;
}

/// Pipeline d'intercepteurs qui applique les transformations séquentiellement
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
    /// rassemblant les étiquettes des corrections faites par chacun.
    pub fn apply(&self, mut response: ChatCompletionResponse) -> Result<Interception> {
        tracing::debug!(
            "Application du pipeline ({} intercepteurs)",
            self.interceptors.len()
        );

        let mut corrections: Vec<&'static str> = Vec::new();
        for interceptor in &self.interceptors {
            tracing::trace!("Application de l'intercepteur: {}", interceptor.name());
            let interception = interceptor.intercept(response)?;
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

impl Default for InterceptorPipeline {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Choice, Message, MessageContent};

    /// Intercepteur de test qui ajoute un préfixe au contenu du message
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

    /// Intercepteur de test qui change le finish_reason
    struct FinishReasonInterceptor {
        new_reason: String,
    }

    impl ResponseInterceptor for FinishReasonInterceptor {
        fn intercept(&self, mut response: ChatCompletionResponse) -> Result<Interception> {
            for choice in &mut response.choices {
                choice.finish_reason = Some(self.new_reason.clone());
            }
            Ok(Interception {
                reponse: response,
                corrections: Vec::new(),
            })
        }

        fn name(&self) -> &str {
            "FinishReasonInterceptor"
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

    #[test]
    fn test_empty_pipeline() {
        let pipeline = InterceptorPipeline::new();
        assert_eq!(pipeline.interceptors.len(), 0);
        assert!(pipeline.interceptors.is_empty());

        let response = create_test_response("Hello");
        let result = pipeline.apply(response.clone()).unwrap();

        assert_eq!(result.reponse.id, response.id);
        assert_eq!(
            result.reponse.choices[0].message.content,
            response.choices[0].message.content
        );
    }

    #[test]
    fn test_single_interceptor() {
        let pipeline = InterceptorPipeline::new().add(PrefixInterceptor {
            prefix: "[PREFIX] ".to_string(),
        });

        assert_eq!(pipeline.interceptors.len(), 1);

        let response = create_test_response("Hello");
        let result = pipeline.apply(response).unwrap();

        assert_eq!(
            result.reponse.choices[0].message.content,
            Some(MessageContent::Text("[PREFIX] Hello".to_string()))
        );
    }

    #[test]
    fn test_multiple_interceptors() {
        let pipeline = InterceptorPipeline::new()
            .add(PrefixInterceptor {
                prefix: "[A] ".to_string(),
            })
            .add(PrefixInterceptor {
                prefix: "[B] ".to_string(),
            });

        assert_eq!(pipeline.interceptors.len(), 2);

        let response = create_test_response("Hello");
        let result = pipeline.apply(response).unwrap();

        // Les intercepteurs s'appliquent dans l'ordre
        assert_eq!(
            result.reponse.choices[0].message.content,
            Some(MessageContent::Text("[B] [A] Hello".to_string()))
        );
    }

    #[test]
    fn test_different_interceptor_types() {
        let pipeline = InterceptorPipeline::new()
            .add(PrefixInterceptor {
                prefix: ">> ".to_string(),
            })
            .add(FinishReasonInterceptor {
                new_reason: "modified".to_string(),
            });

        let response = create_test_response("Test");
        let result = pipeline.apply(response).unwrap();

        assert_eq!(
            result.reponse.choices[0].message.content,
            Some(MessageContent::Text(">> Test".to_string()))
        );
        assert_eq!(
            result.reponse.choices[0].finish_reason.as_deref(),
            Some("modified")
        );
    }

    #[test]
    fn test_pipeline_with_no_content() {
        let pipeline = InterceptorPipeline::new().add(PrefixInterceptor {
            prefix: "TEST ".to_string(),
        });

        let mut response = create_test_response("Hello");
        response.choices[0].message.content = None;

        let result = pipeline.apply(response).unwrap();
        assert!(result.reponse.choices[0].message.content.is_none());
    }
}
