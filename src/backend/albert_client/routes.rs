//! Les appels à Albert qui ne sont pas de la conversation.
//!
//! Compte, transcription audio et liste des modèles : relayés tels quels,
//! sans régulateur ni reprise.

use super::{AlbertBackend, TRANSCRIPTION_TIMEOUT_SECS};
use crate::models::openai::{ModelEntry, ModelList};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use std::time::Duration;

impl AlbertBackend {
    /// Appel `GET` brut sur une route du compte Albert, chaîne de requête
    /// comprise, avec la clé du proxy.
    ///
    /// Rend la réponse `reqwest` sans la lire : l'appelant la relaie telle
    /// quelle, statut compris. Le corps n'est pas interprété ici, la parité
    /// avec l'accès direct à Albert étant le but.
    pub async fn get_compte(
        &self,
        chemin: &str,
        requete: Option<&str>,
    ) -> Result<reqwest::Response> {
        let mut url = crate::utils::joindre_url(&self.config.albert_api_url, chemin);
        if let Some(parametres) = requete {
            url.push('?');
            url.push_str(parametres);
        }

        self.client
            .get(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .with_context(|| format!("Appel de /{}", chemin))
    }

    /// Relaie un formulaire multipart vers `POST /v1/audio/transcriptions`.
    ///
    /// Le corps repart intact, frontière comprise : le proxy ne démonte pas le
    /// formulaire, il pose seulement la clé du compte. Ni sluicer ni reprise,
    /// cet endpoint ayant son propre routeur chez Albert.
    pub async fn poster_transcription(
        &self,
        type_contenu: &str,
        corps: bytes::Bytes,
    ) -> Result<reqwest::Response> {
        let url = crate::utils::joindre_url(&self.config.albert_api_url, "audio/transcriptions");

        self.client
            .post(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .header(reqwest::header::CONTENT_TYPE, type_contenu)
            .timeout(Duration::from_secs(TRANSCRIPTION_TIMEOUT_SECS))
            .body(corps)
            .send()
            .await
            .context("Appel de /audio/transcriptions")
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
