use crate::models::openai::ChatCompletionResponse;
use anyhow::Result;

/// Trait pour les intercepteurs de réponse
/// Chaque intercepteur peut transformer une réponse avant qu'elle soit renvoyée au client
pub trait ResponseInterceptor: Send + Sync {
    /// Applique une transformation sur la réponse
    fn intercept(&self, response: ChatCompletionResponse) -> Result<ChatCompletionResponse>;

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

    /// Applique tous les intercepteurs séquentiellement sur la réponse
    pub fn apply(&self, mut response: ChatCompletionResponse) -> Result<ChatCompletionResponse> {
        tracing::debug!("Application du pipeline ({} intercepteurs)", self.interceptors.len());

        for interceptor in &self.interceptors {
            tracing::trace!("Application de l'intercepteur: {}", interceptor.name());
            response = interceptor.intercept(response)?;
        }

        tracing::debug!("Pipeline appliqué avec succès");
        Ok(response)
    }

    /// Retourne le nombre d'intercepteurs dans le pipeline
    pub fn len(&self) -> usize {
        self.interceptors.len()
    }

    /// Vérifie si le pipeline est vide
    pub fn is_empty(&self) -> bool {
        self.interceptors.is_empty()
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
    use crate::models::openai::{Choice, Message};

    /// Intercepteur de test qui ajoute un préfixe au contenu du message
    struct PrefixInterceptor {
        prefix: String,
    }

    impl ResponseInterceptor for PrefixInterceptor {
        fn intercept(&self, mut response: ChatCompletionResponse) -> Result<ChatCompletionResponse> {
            for choice in &mut response.choices {
                if let Some(content) = &choice.message.content {
                    choice.message.content = Some(format!("{}{}", self.prefix, content));
                }
            }
            Ok(response)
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
        fn intercept(&self, mut response: ChatCompletionResponse) -> Result<ChatCompletionResponse> {
            for choice in &mut response.choices {
                choice.finish_reason = Some(self.new_reason.clone());
            }
            Ok(response)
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
                    content: Some(content.to_string()),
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
    fn test_empty_pipeline() {
        let pipeline = InterceptorPipeline::new();
        assert_eq!(pipeline.len(), 0);
        assert!(pipeline.is_empty());

        let response = create_test_response("Hello");
        let result = pipeline.apply(response.clone()).unwrap();

        assert_eq!(result.id, response.id);
        assert_eq!(result.choices[0].message.content, response.choices[0].message.content);
    }

    #[test]
    fn test_single_interceptor() {
        let pipeline = InterceptorPipeline::new()
            .add(PrefixInterceptor {
                prefix: "[PREFIX] ".to_string(),
            });

        assert_eq!(pipeline.len(), 1);

        let response = create_test_response("Hello");
        let result = pipeline.apply(response).unwrap();

        assert_eq!(
            result.choices[0].message.content.as_deref(),
            Some("[PREFIX] Hello")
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

        assert_eq!(pipeline.len(), 2);

        let response = create_test_response("Hello");
        let result = pipeline.apply(response).unwrap();

        // Les intercepteurs s'appliquent dans l'ordre
        assert_eq!(
            result.choices[0].message.content.as_deref(),
            Some("[B] [A] Hello")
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
            result.choices[0].message.content.as_deref(),
            Some(">> Test")
        );
        assert_eq!(
            result.choices[0].finish_reason.as_deref(),
            Some("modified")
        );
    }

    #[test]
    fn test_pipeline_with_no_content() {
        let pipeline = InterceptorPipeline::new()
            .add(PrefixInterceptor {
                prefix: "TEST ".to_string(),
            });

        let mut response = create_test_response("Hello");
        response.choices[0].message.content = None;

        let result = pipeline.apply(response).unwrap();
        assert!(result.choices[0].message.content.is_none());
    }
}
