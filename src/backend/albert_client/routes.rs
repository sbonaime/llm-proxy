//! Les appels à Albert qui ne sont pas de la conversation.
//!
//! Compte, transcription, collections et documents : relayés tels quels.
//! Embeddings et rerank : régulés comme le chat.

use super::{cache, AlbertBackend, TRANSCRIPTION_TIMEOUT_SECS};
use crate::models::openai::{ModelEntry, ModelList, Usage};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use bytes::Bytes;
use std::path::PathBuf;
use std::time::Duration;

impl AlbertBackend {
    /// Relaie une requête telle quelle, avec la clé du proxy.
    ///
    /// La réponse n'est pas lue : l'appelant la rend au client comme Albert l'a envoyée.
    pub async fn relayer_brut(
        &self,
        methode: reqwest::Method,
        chemin: &str,
        requete: Option<&str>,
        type_contenu: Option<&str>,
        corps: Bytes,
        timeout: Duration,
    ) -> Result<reqwest::Response> {
        let mut url = crate::utils::joindre_url(&self.config.albert_api_url, chemin);
        if let Some(parametres) = requete {
            url.push('?');
            url.push_str(parametres);
        }

        let mut envoi = self
            .client
            .request(methode, &url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(timeout);
        if let Some(type_contenu) = type_contenu {
            envoi = envoi.header(reqwest::header::CONTENT_TYPE, type_contenu);
        }
        if !corps.is_empty() {
            envoi = envoi.body(corps);
        }
        envoi
            .send()
            .await
            .with_context(|| format!("Appel de /{}", chemin))
    }

    /// Délai d'un relais : celui de la transcription pour un envoi multipart,
    /// celui du chat sinon.
    pub fn delai_relais(&self, multipart: bool) -> Duration {
        Duration::from_secs(if multipart {
            TRANSCRIPTION_TIMEOUT_SECS
        } else {
            self.config.albert_timeout_secs
        })
    }

    /// Appel `GET` brut sur une route du compte.
    pub async fn get_compte(
        &self,
        chemin: &str,
        requete: Option<&str>,
    ) -> Result<reqwest::Response> {
        let delai = Duration::from_secs(10);
        self.relayer_brut(
            reqwest::Method::GET,
            chemin,
            requete,
            None,
            Bytes::new(),
            delai,
        )
        .await
    }

    /// Relaie un formulaire multipart vers `POST /v1/audio/transcriptions`.
    pub async fn poster_transcription(
        &self,
        type_contenu: &str,
        corps: Bytes,
    ) -> Result<reqwest::Response> {
        let chemin = "audio/transcriptions";
        let delai = self.delai_relais(true);
        self.relayer_brut(
            reqwest::Method::POST,
            chemin,
            None,
            Some(type_contenu),
            corps,
            delai,
        )
        .await
    }

    /// Active le cache disque des embeddings et du rerank. Posé une fois.
    pub fn activer_cache(&self, dossier: PathBuf) {
        let _ = self.cache.set(dossier);
    }

    /// Relaie un POST JSON régulé (embeddings, rerank) par le chemin du chat :
    /// place dans la fenêtre, reprise 429, jetons confirmés sur l'usage rendu.
    /// Avec `avec_cache`, une requête déjà vue est servie du disque, sans place ni appel.
    pub async fn poster_regule(
        &self,
        chemin: &str,
        modele: &str,
        client: &str,
        corps: Bytes,
        avec_cache: bool,
    ) -> Result<Bytes> {
        #[derive(serde::Deserialize)]
        struct AvecUsage {
            usage: Option<Usage>,
        }

        let canonique = self.fenetres.nom_canonique(modele);
        let nom = canonique.as_deref().unwrap_or(modele);
        let dossier = self.cache.get().filter(|_| avec_cache);
        if let Some(dossier) = dossier {
            if let Some(entree) = cache::lire(dossier, chemin, &corps).await {
                self.metriques.enregistrer_cache(entree.jetons);
                tracing::info!(
                    "🧭 POST /v1/{} : {}, servi du cache, {} jeton(s) épargné(s)",
                    chemin,
                    nom,
                    entree.jetons
                );
                return Ok(Bytes::from(entree.reponse));
            }
        }

        let url = crate::utils::joindre_url(&self.config.albert_api_url, chemin);
        let debut = std::time::Instant::now();
        // Pas de conversation : la clé est celle d'une requête sans historique.
        let (reponse, place) = self
            .appeler_albert(&self.client, &url, corps.clone(), modele, client, &[])
            .await?;
        let octets = reponse
            .bytes()
            .await
            .with_context(|| format!("Lecture de /{}", chemin))?;

        let jetons = serde_json::from_slice::<AvecUsage>(&octets)
            .ok()
            .and_then(|corps| corps.usage)
            .map(|usage| usage.prompt_tokens);
        if let Some(jetons) = jetons {
            self.sluicer.confirmer(&place, jetons, 0, 0);
        }

        tracing::info!(
            "🧭 POST /v1/{} : {}, {} jeton(s) en {:.1} s",
            chemin,
            nom,
            jetons.unwrap_or(0),
            debut.elapsed().as_secs_f32()
        );

        // Écriture en tâche de fond : le client n'attend ni le disque ni l'élagage.
        if let Some(dossier) = dossier.cloned() {
            let (route, reponse) = (chemin.to_string(), octets.clone());
            let jetons = jetons.unwrap_or(0);
            tokio::task::spawn_blocking(move || {
                if let Err(erreur) = cache::ecrire(&dossier, &route, &corps, &reponse, jetons) {
                    tracing::warn!("🧭 Cache : écriture impossible : {}", erreur);
                }
            });
        }
        Ok(octets)
    }

    /// Récupère la liste des modèles (`GET /v1/models`).
    ///
    /// Délai court : le client abandonne la découverte en quelques secondes.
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
        // C'est le premier appel du démarrage : une clé refusée se voit ici
        // avant que le relevé du compte n'ait eu lieu.
        self.sluicer.noter_refus_cle(statut.as_u16());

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
