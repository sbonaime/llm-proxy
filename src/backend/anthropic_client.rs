//! # Backend de passthrough vers l'API Anthropic
//!
//! Quand le passthrough est activé, une requête `/v1/messages` dont le modèle
//! commence par un préfixe donné (par défaut `claude`) n'est pas traduite vers
//! Albert : elle est relayée telle quelle vers l'API Anthropic réelle. Les
//! modèles Claude renvoient déjà des tool calls propres, il n'y a donc rien à
//! corriger et on transmet la réponse octet pour octet.
//!
//! Ce module ne connaît que reqwest : il envoie la requête et rend la réponse
//! brute. Le relais vers le client, en flux SSE ou en JSON selon ce qu'a
//! demandé le client, est fait dans `crate::http::anthropic`.

use crate::config::Config;
use anyhow::{Context, Result};
use bytes::Bytes;
use reqwest::Client;

/// Client HTTP vers l'API Anthropic, avec la clé et le routage par préfixe.
#[derive(Clone)]
pub struct AnthropicBackend {
    client: Client,
    /// Racine de l'API (sans `/v1/messages`).
    api_url: String,
    /// Clé transmise dans l'en-tête `x-api-key`.
    api_key: String,
    /// Préfixe de modèle (en minuscules) qui déclenche le passthrough.
    prefix: String,
    /// Version d'API par défaut si le client n'envoie pas `anthropic-version`.
    default_version: String,
}

impl AnthropicBackend {
    /// Construit le backend si le passthrough est activé ET qu'une clé est
    /// disponible. Renvoie `Ok(None)` sinon : dans ce cas le proxy ne fait que
    /// de la traduction Albert, comme avant.
    pub fn new(config: &Config) -> Result<Option<Self>> {
        if !config.passthrough_enabled {
            return Ok(None);
        }

        let api_key = match &config.anthropic_api_key {
            Some(cle) if !cle.is_empty() => cle.clone(),
            _ => {
                tracing::warn!(
                    "PASSTHROUGH_ENABLED=true mais ANTHROPIC_API_KEY absente : \
                     passthrough désactivé, tout passe par Albert."
                );
                return Ok(None);
            }
        };

        // Pas de timeout global : une réponse streamée peut durer longtemps.
        // On se contente d'un délai de connexion pour ne pas rester bloqué si
        // l'API est injoignable.
        let client = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .context("Impossible de créer le client HTTP Anthropic")?;

        Ok(Some(Self {
            client,
            api_url: config.anthropic_api_url.clone(),
            api_key,
            prefix: config.passthrough_prefix.to_lowercase(),
            default_version: config.anthropic_version.clone(),
        }))
    }

    /// Indique si ce modèle doit être relayé vers Anthropic plutôt que traduit
    /// vers Albert.
    pub fn should_handle(&self, model: &str) -> bool {
        model.to_lowercase().starts_with(&self.prefix)
    }

    /// Relaie la requête brute vers `POST {api_url}/v1/messages` et renvoie la
    /// réponse reqwest sans la lire (le corps sera streamé vers le client).
    ///
    /// Les en-têtes `anthropic-version` et `anthropic-beta` du client sont
    /// transmis s'ils sont présents, pour préserver les fonctionnalités que
    /// Claude Code active par ce biais.
    pub async fn forward(
        &self,
        body: Bytes,
        version: Option<String>,
        beta: Option<String>,
    ) -> Result<reqwest::Response> {
        let url = format!("{}/v1/messages", self.api_url.trim_end_matches('/'));
        let version = version.unwrap_or_else(|| self.default_version.clone());

        let mut requete = self
            .client
            .post(&url)
            .header("content-type", "application/json")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", version)
            .body(body);

        if let Some(beta) = beta {
            requete = requete.header("anthropic-beta", beta);
        }

        requete
            .send()
            .await
            .context("Erreur lors du passthrough vers l'API Anthropic")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fabrique une config avec le passthrough activé et une clé factice.
    fn config_passthrough(prefix: &str) -> Config {
        Config {
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: 8080,
            proxy_api_key: None,
            albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
            albert_api_key: "cle_albert".to_string(),
            retry_enabled: false,
            retry_panne_intervalle_secs: 60,
            passthrough_enabled: true,
            anthropic_api_url: "https://api.anthropic.com".to_string(),
            anthropic_api_key: Some("cle_anthropic".to_string()),
            passthrough_prefix: prefix.to_string(),
            anthropic_version: "2023-06-01".to_string(),
            paliers: crate::paliers::PaliersRepli::from_env(),
            albert_timeout_secs: 300,
            status_enabled: false,
            anthropic_modeles_prefixe: true,
            alias_modeles: std::collections::HashMap::new(),
            stream_enabled: true,
            albert_rpm: std::collections::HashMap::new(),
            spreader_enabled: false,
            spreader_message: false,
            spreader_lissage: 0,
            tpm_remise_cache: 80,
            proxy_nom: String::new(),
            max_tokens_plafond: 16_384,
            etat_persistant: false,
            retrait_tool_calls_vides: false,
            tool_call_id_rewrite: false,
            tool_user_bridge: false,
            correction_appels_texte: true,
            refus_dans_fenetre: false,
        }
    }

    #[test]
    fn desactive_si_passthrough_off() {
        let mut config = config_passthrough("claude");
        config.passthrough_enabled = false;
        assert!(AnthropicBackend::new(&config).unwrap().is_none());
    }

    #[test]
    fn desactive_si_cle_absente() {
        let mut config = config_passthrough("claude");
        config.anthropic_api_key = None;
        assert!(AnthropicBackend::new(&config).unwrap().is_none());
    }

    #[test]
    fn actif_avec_cle_et_flag() {
        let config = config_passthrough("claude");
        assert!(AnthropicBackend::new(&config).unwrap().is_some());
    }

    #[test]
    fn routage_par_prefixe() {
        let backend = AnthropicBackend::new(&config_passthrough("claude"))
            .unwrap()
            .unwrap();

        // Modèles Claude : relayés.
        assert!(backend.should_handle("claude-opus-4-8"));
        assert!(backend.should_handle("Claude-Sonnet-5")); // insensible à la casse

        // Modèles Albert : non relayés (chemin traduction).
        assert!(!backend.should_handle("openweight-large"));
        assert!(!backend.should_handle("openweight-code"));
    }
}
