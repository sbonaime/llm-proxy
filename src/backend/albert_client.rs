use crate::backend::retry::{self, ThrottleState};
use crate::config::Config;
use crate::models::openai::{ChatCompletionRequest, ChatCompletionResponse, Message};
use anyhow::{Context, Result};
use reqwest::Client;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Clone)]
pub struct AlbertBackend {
    client: Client,
    config: Config,
    throttle: ThrottleState,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .context("Impossible de créer le client HTTP")?;

        if config.retry_enabled {
            tracing::info!("🛡  Résilience 429 activée (RETRY_ENABLED=true)");
        } else {
            tracing::info!(
                "🚫 Résilience 429 désactivée (RETRY_ENABLED=false ou non défini)"
            );
        }

        Ok(Self {
            client,
            config,
            throttle: ThrottleState::new(),
        })
    }

    pub async fn send_request(
        &self,
        mut request: ChatCompletionRequest,
    ) -> Result<ChatCompletionResponse> {
        let url = self.config.albert_completions_url();

        // Forcer stream: false — le proxy gère lui-même la conversion SSE
        request.stream = Some(false);

        // Nettoyer les champs incompatibles avec l'API Albert
        request.messages = request.messages.into_iter().map(sanitize_message).collect();

        tracing::debug!("Envoi requête vers Albert: {}", url);
        tracing::trace!("Requête: {:?}", request);

        let body = bytes::Bytes::from(
            serde_json::to_vec(&request).context("Impossible de sérialiser la requête")?,
        );

        let response_body = if self.config.retry_enabled {
            retry::execute_with_retry(
                &self.client,
                &url,
                &self.config.albert_api_key,
                body,
                &self.throttle,
            )
            .await?
        } else {
            retry::execute_simple(
                &self.client,
                &url,
                &self.config.albert_api_key,
                body,
            )
            .await?
        };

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

/// Réduit un ID de tool call à 9 caractères de façon déterministe.
///
/// L'API Albert impose une limite de longueur sur les IDs de tool calls.
/// Cette fonction produit toujours la même sortie pour une même entrée,
/// ce qui garantit la cohérence dans les conversations multi-tours.
fn shorten_id(id: &str) -> String {
    if id.len() <= 9 {
        return id.to_string();
    }
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    format!("{:09x}", hasher.finish() % 0x1_0000_0000_0u64)
}

/// Nettoie un message avant envoi à l'API Albert.
///
/// Corrections appliquées :
/// - `tool_calls: []` vide → supprimé (champ absent)
/// - `tool_calls[].id` trop long → tronqué à 9 caractères
/// - `tool_call_id` trop long → tronqué à 9 caractères
fn sanitize_message(mut msg: Message) -> Message {
    // Supprimer tool_calls vide
    if let Some(ref tcs) = msg.tool_calls {
        if tcs.is_empty() {
            msg.tool_calls = None;
        }
    }

    // Raccourcir les IDs de tool calls individuels
    if let Some(ref mut tcs) = msg.tool_calls {
        for tc in tcs.iter_mut() {
            tc.id = shorten_id(&tc.id);
        }
    }

    // Raccourcir le tool_call_id de référence (messages role: "tool")
    if let Some(ref id) = msg.tool_call_id.clone() {
        msg.tool_call_id = Some(shorten_id(id));
    }

    msg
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
            retry_enabled: true,
        };

        let backend = AlbertBackend::new(config);
        assert!(backend.is_ok());
    }

    #[test]
    fn test_shorten_id_short_unchanged() {
        assert_eq!(shorten_id("abc123"), "abc123");
        assert_eq!(shorten_id("123456789"), "123456789"); // exactement 9 chars
    }

    #[test]
    fn test_shorten_id_long_truncated() {
        let long_id = "call_550e8400e29b41d4a716446655440000";
        let short = shorten_id(long_id);
        assert_eq!(short.len(), 9);
        // Déterministe : même entrée → même sortie
        assert_eq!(shorten_id(long_id), short);
    }

    #[test]
    fn test_sanitize_message_empty_tool_calls() {
        let msg = Message {
            role: "assistant".to_string(),
            content: None,
            tool_calls: Some(vec![]),
            tool_call_id: None,
            name: None,
        };
        let sanitized = sanitize_message(msg);
        assert!(sanitized.tool_calls.is_none());
    }

    #[test]
    fn test_sanitize_message_long_tool_call_id() {
        let msg = Message {
            role: "tool".to_string(),
            content: Some(MessageContent::Text("résultat".to_string())),
            tool_calls: None,
            tool_call_id: Some("call_550e8400e29b41d4a716446655440000".to_string()),
            name: None,
        };
        let sanitized = sanitize_message(msg);
        assert_eq!(sanitized.tool_call_id.unwrap().len(), 9);
    }
}
