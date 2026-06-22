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
        let mut builder = Client::builder()
            .timeout(std::time::Duration::from_secs(120));

        // Proxy sortant (réseau filtré), si configuré.
        if let Some(url) = &config.upstream_proxy {
            let mut proxy = reqwest::Proxy::all(url)
                .context("UPSTREAM_PROXY n'est pas une URL de proxy valide")?;

            // Authentification basique, uniquement si un identifiant est fourni.
            if let Some(user) = &config.upstream_proxy_user {
                let password = config.upstream_proxy_password.as_deref().unwrap_or("");
                proxy = proxy.basic_auth(user, password);
                tracing::info!("🌐 Proxy sortant actif (avec authentification) : {}", url);
            } else {
                tracing::info!("🌐 Proxy sortant actif : {}", url);
            }

            builder = builder.proxy(proxy);
        } else {
            tracing::info!("🌐 Pas de proxy sortant (connexion directe)");
        }

        let client = builder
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
                format!(
                    "Impossible de désérialiser la réponse d'Albert. Corps: {}",
                    format_body_preview(&response_body, 200)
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

/// Formate un corps de réponse pour l'inclusion dans un message d'erreur,
/// en tronquant sur frontière de **caractère Unicode** plutôt que d'octet.
///
/// Le slicing par octets `&body[..N]` panique si l'octet `N` tombe au
/// milieu d'un caractère UTF-8 multi-octets (situation très probable sur
/// des réponses Albert en français : `é`, `è`, `à`, `ç`…). Cette fonction
/// utilise `chars().take()` pour découper sur frontière de caractère, ce
/// qui rend l'opération sûre quel que soit l'encodage du corps.
fn format_body_preview(body: &str, max_chars: usize) -> String {
    let preview: String = body.chars().take(max_chars).collect();
    if preview.len() < body.len() {
        format!("{}...", preview)
    } else {
        preview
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
            upstream_proxy: None,
            upstream_proxy_user: None,
            upstream_proxy_password: None,
        };

        let backend = AlbertBackend::new(config);
        assert!(backend.is_ok());
    }

    #[test]
    fn test_backend_creation_avec_proxy_authentifie() {
        // Un proxy sortant valide, avec identifiants, ne doit pas empêcher
        // la création du backend.
        let config = Config {
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: 8080,
            albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
            albert_api_key: "test_key".to_string(),
            retry_enabled: false,
            upstream_proxy: Some("http://proxy.etab.fr:3128".to_string()),
            upstream_proxy_user: Some("eleve".to_string()),
            upstream_proxy_password: Some("secret".to_string()),
        };

        let backend = AlbertBackend::new(config);
        assert!(backend.is_ok());
    }

    #[test]
    fn test_backend_creation_proxy_url_invalide() {
        // Une URL de proxy invalide doit produire une erreur claire plutôt
        // qu'un panic.
        let config = Config {
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: 8080,
            albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
            albert_api_key: "test_key".to_string(),
            retry_enabled: false,
            upstream_proxy: Some("ce n'est pas une url".to_string()),
            upstream_proxy_user: None,
            upstream_proxy_password: None,
        };

        let backend = AlbertBackend::new(config);
        assert!(backend.is_err());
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

    #[test]
    fn format_body_preview_short_body_unchanged() {
        let preview = format_body_preview("hello", 200);
        assert_eq!(preview, "hello");
    }

    #[test]
    fn format_body_preview_long_ascii_truncated() {
        let body: String = "a".repeat(300);
        let preview = format_body_preview(&body, 200);
        assert_eq!(preview.len(), 203); // 200 chars + "..."
        assert!(preview.ends_with("..."));
        assert!(preview.starts_with(&"a".repeat(200)));
    }

    /// Régression du panic UTF-8 : `&body[..200]` paniquait quand l'octet
    /// 200 tombait au milieu d'un caractère UTF-8 multi-octets. Avec
    /// `chars().take(200)`, le découpage se fait sur frontière de caractère
    /// et l'opération est sûre.
    #[test]
    fn format_body_preview_handles_utf8_boundary() {
        // 199 octets ASCII, puis un 'é' (2 octets en UTF-8). Avec un
        // slicing `&body[..200]`, l'octet 200 tomberait au milieu du 'é'
        // → panic. Cette fonction doit retourner sans paniquer.
        let body = format!("{}{}", "x".repeat(199), "é et plus de texte invalide");
        let preview = format_body_preview(&body, 200);
        assert!(preview.starts_with(&"x".repeat(199)));
        assert!(preview.contains('é'));
        assert!(preview.ends_with("..."));
    }

    #[test]
    fn format_body_preview_exactly_at_limit() {
        let body: String = "b".repeat(200);
        let preview = format_body_preview(&body, 200);
        assert_eq!(preview.len(), 200);
        assert!(!preview.ends_with("..."));
    }
}
