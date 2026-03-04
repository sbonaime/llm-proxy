use crate::config::Config;
use crate::models::openai::{ChatCompletionRequest, ChatCompletionResponse};
use anyhow::{Context, Result};
use reqwest::Client;

#[derive(Clone)]
pub struct AlbertBackend {
    client: Client,
    config: Config,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .context("Impossible de créer le client HTTP")?;

        Ok(Self { client, config })
    }

    pub async fn send_request(
        &self,
        mut request: ChatCompletionRequest,
    ) -> Result<ChatCompletionResponse> {
        let url = self.config.albert_completions_url();

        // Forcer stream: false pour éviter les réponses SSE
        // Le proxy ne gère pas encore le streaming
        request.stream = Some(false);

        tracing::debug!("Envoi requête vers Albert: {}", url);
        tracing::trace!("Requête: {:?}", request);

        let response = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .json(&request)
            .send()
            .await
            .context("Erreur lors de l'envoi de la requête vers Albert")?;

        let status = response.status();
        
        if !status.is_success() {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|e| {
                    tracing::warn!("Impossible de lire le corps de l'erreur HTTP: {}", e);
                    "Corps d'erreur illisible".to_string()
                });
            anyhow::bail!(
                "Erreur HTTP {} depuis Albert API: {}",
                status,
                error_text
            );
        }

        let response_body = response
            .text()
            .await
            .context("Impossible de lire le corps de la réponse")?;

        tracing::trace!("Réponse brute: {}", response_body);

        let completion_response: ChatCompletionResponse = serde_json::from_str(&response_body)
            .with_context(|| {
                format!("Impossible de désérialiser la réponse d'Albert. Corps: {}", 
                    if response_body.len() > 200 { 
                        format!("{}...", &response_body[..200])
                    } else {
                        response_body.clone()
                    }
                )
            })?;

        tracing::debug!(
            "Réponse reçue: id={}, model={}, choices={}",
            completion_response.id,
            completion_response.model,
            completion_response.choices.len()
        );

        Ok(completion_response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Message, MessageContent};

    #[tokio::test]
    #[ignore] // Test d'intégration, nécessite ALBERT_API_KEY
    async fn test_real_request_to_albert() {
        dotenvy::dotenv().ok();
        
        // Ce test peut panic car il nécessite ALBERT_API_KEY
        let config = Config::from_env().expect("Config invalide");
        let backend = AlbertBackend::new(config).expect("Impossible de créer le backend");

        let request = ChatCompletionRequest {
            model: "openweight-code".to_string(),
            messages: vec![Message {
                role: "user".to_string(),
                content: Some(MessageContent::Text("Dis bonjour".to_string())),
                tool_calls: None,
                tool_call_id: None,
                name: None,
            }],
            tools: None,
            tool_choice: None,
            temperature: None,
            max_tokens: Some(50),
            stream: Some(false),
        };

        let response = backend
            .send_request(request)
            .await
            .expect("Erreur lors de la requête");

        assert!(!response.id.is_empty());
        assert_eq!(response.model, "openweight-code");
        assert!(!response.choices.is_empty());
        assert!(response.choices[0].message.content.is_some());
    }

    #[test]
    fn test_backend_creation() {
        // Test que le backend se crée correctement avec une config valide
        let config = Config {
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: 8080,
            albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
            albert_api_key: "test_key".to_string(),
        };

        let backend = AlbertBackend::new(config);
        assert!(backend.is_ok());
    }
}
