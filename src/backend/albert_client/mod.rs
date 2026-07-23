//! # Backend Albert
//!
//! Client HTTP vers l'API Albert (Étalab). Ce module connaît uniquement
//! `reqwest` : il envoie la requête et rend la réponse. La logique d'adaptation
//! des messages aux contraintes d'Albert vit dans les sous-modules :
//! - [`message_sanitize`] : nettoyage des IDs, pontage des rôles, repli des
//!   messages `system` en cours de conversation ;
//! - [`context_log`] : construction du log d'usage du contexte et aperçu tronqué
//!   des corps de réponse pour les messages d'erreur.

mod context_log;
mod message_sanitize;

use crate::backend::retry::{self, ThrottleState};
use crate::config::Config;
use crate::models::openai::{
    ChatCompletionRequest, ChatCompletionResponse, ModelEntry, ModelList,
};
use anyhow::{Context, Result};
use context_log::{context_usage_message, format_body_preview};
use message_sanitize::{bridge_tool_to_user, fold_inline_system, sanitize_message};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Délai maximal (en secondes) d'une requête vers Albert.
///
/// Généreux, car un modèle lent ou un contexte très long peut légitimement
/// mettre plus d'une minute à répondre. Au-delà, la requête est abandonnée avec
/// une erreur de timeout plutôt que de rester pendante indéfiniment.
const ALBERT_TIMEOUT_SECS: u64 = 120;

#[derive(Clone)]
pub struct AlbertBackend {
    client: Client,
    config: Config,
    throttle: ThrottleState,
    /// Table `alias|id de modèle -> fenêtre de contexte (max_context_length)`,
    /// préchargée depuis `/v1/models` d'Albert. Sert à afficher le pourcentage
    /// de contexte utilisé dans les logs. Partagée entre les clones du backend.
    context_lengths: Arc<Mutex<HashMap<String, u32>>>,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(ALBERT_TIMEOUT_SECS))
            .build()
            .context("Impossible de créer le client HTTP")?;

        if config.retry_enabled {
            tracing::info!("🛡  Résilience 429 activée (RETRY_ENABLED=true)");
        } else {
            tracing::info!("🚫 Résilience 429 désactivée (RETRY_ENABLED=false ou non défini)");
        }

        Ok(Self {
            client,
            config,
            throttle: ThrottleState::new(),
            context_lengths: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Précharge la table des fenêtres de contexte depuis `/v1/models` d'Albert.
    ///
    /// Appelé une fois au démarrage. En cas d'échec (Albert injoignable), la
    /// table reste vide et les logs d'usage omettent simplement le pourcentage :
    /// la fonction ne fait jamais échouer le démarrage.
    pub async fn warm_context_lengths(&self) {
        match self.list_models().await {
            Ok(models) => {
                let Ok(mut map) = self.context_lengths.lock() else {
                    return;
                };
                for m in models {
                    if let Some(max) = m.max_context_length {
                        for alias in &m.aliases {
                            map.insert(alias.clone(), max);
                        }
                        map.insert(m.id.clone(), max);
                    }
                }
                tracing::info!("📊 Fenêtres de contexte chargées ({} entrée(s))", map.len());
            }
            Err(e) => {
                tracing::warn!(
                    "Impossible de précharger les fenêtres de contexte : {:#}",
                    e
                );
            }
        }
    }

    /// Renvoie la fenêtre de contexte connue pour un modèle (alias ou id), si
    /// elle a été préchargée.
    fn context_length_for(&self, model: &str) -> Option<u32> {
        let map = self.context_lengths.lock().ok()?;
        map.get(model).copied()
    }

    // Le span isole la partie "appel Albert" (retries compris) dans la trace
    // de la requête HTTP. L'attribut suit la convention sémantique GenAI
    // d'OpenTelemetry (`gen_ai.request.model`) ; l'alias et le repli étant
    // résolus par les handlers avant cet appel, il reflète le modèle
    // réellement demandé à Albert.
    #[tracing::instrument(
        name = "albert_send",
        skip_all,
        fields(gen_ai.request.model = %request.model)
    )]
    pub async fn send_request(
        &self,
        mut request: ChatCompletionRequest,
    ) -> Result<ChatCompletionResponse> {
        let url = self.config.albert_completions_url();

        // Forcer stream: false -- le proxy gère lui-même la conversion SSE
        request.stream = Some(false);

        // Nettoyer les champs incompatibles avec l'API Albert
        request.messages = request.messages.into_iter().map(sanitize_message).collect();

        // Replier les messages `system` insérés en cours de conversation dans
        // le message voisin (Albert n'accepte le rôle `system` qu'en tête).
        request.messages = fold_inline_system(request.messages);

        // Insérer un tour assistant entre un message `tool` et un message
        // suivant qui n'est ni `tool` ni `assistant` (Albert refuse un `user`
        // ou `system` juste après un `tool`).
        request.messages = bridge_tool_to_user(request.messages);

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
            retry::execute_simple(&self.client, &url, &self.config.albert_api_key, body).await?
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

        // Log d'usage du contexte : Albert renvoie le compte exact de tokens
        // d'entrée (usage.prompt_tokens). Rapporté à la fenêtre du modèle, il
        // donne le pourcentage de contexte utilisé, et passe en WARN au-delà
        // du seuil pour signaler qu'une compaction (/compact, /new) approche.
        if let Some(usage) = completion_response.usage.as_ref() {
            let max = self
                .context_length_for(&request.model)
                .or_else(|| self.context_length_for(&completion_response.model));
            let (message, depasse_seuil) =
                context_usage_message(&request.model, usage.prompt_tokens, max);
            if depasse_seuil {
                tracing::warn!(
                    "{} -- proche de la limite, pensez à /compact ou /new",
                    message
                );
            } else {
                tracing::info!("{}", message);
            }
        }

        Ok(completion_response)
    }

    /// Récupère la liste des modèles exposés par Albert (`GET /v1/models`).
    ///
    /// Sert à alimenter la découverte de modèles de Claude Code. Un délai court
    /// est appliqué car cette requête doit répondre vite (le client abandonne
    /// la découverte au bout de quelques secondes).
    pub async fn list_models(&self) -> Result<Vec<ModelEntry>> {
        let url = crate::utils::joindre_url(&self.config.albert_api_url, "models");

        let response = self
            .client
            .get(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .context("Erreur lors de la récupération des modèles Albert")?;

        let statut = response.status();
        let corps = response
            .text()
            .await
            .context("Lecture de la réponse /models d'Albert")?;

        if !statut.is_success() {
            anyhow::bail!(
                "Erreur HTTP {} depuis Albert /models: {}",
                statut,
                format_body_preview(&corps, 200)
            );
        }

        let liste: ModelList = serde_json::from_str(&corps).with_context(|| {
            format!(
                "Impossible de désérialiser /models d'Albert. Corps: {}",
                format_body_preview(&corps, 200)
            )
        })?;

        Ok(liste.data)
    }
}

#[cfg(test)]
mod tests;
