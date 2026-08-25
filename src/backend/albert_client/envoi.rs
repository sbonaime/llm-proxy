//! # Les deux chemins d'appel à Albert
//!
//! Mode complet et mode flux. Ils préparent le corps de la même façon, passent
//! par le même contrôle de plafond et la même couche de reprise 429 : seul
//! diffère ce qu'ils rendent, une réponse désérialisée ou la réponse HTTP dont
//! le corps reste à lire.

use super::preparation::{preparer_corps, Mode};
use super::AlbertBackend;
use crate::backend::retry;
use crate::models::openai::{ChatCompletionRequest, ChatCompletionResponse};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use std::time::Instant;

impl AlbertBackend {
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
        client: &str,
    ) -> Result<ChatCompletionResponse> {
        let url = self.config.albert_completions_url();
        let prepare = preparer_corps(&mut request, &url, Mode::Complet)?;

        // Les corrections de requête sont comptées avant l'appel : elles ont
        // eu lieu, qu'Albert réponde ou non. La requête elle-même est comptée
        // ici, pour servir de dénominateur à leur taux : le compte des appels
        // aboutis, tenu par modèle, laissait le taux dépasser 100 % dès qu'une
        // requête corrigée n'aboutissait pas.
        self.metriques.enregistrer_requete_traitee();
        self.metriques
            .enregistrer_corrections(client, &prepare.corrections);

        // Chronomètre l'appel pour le journaliser plus bas. Sur ce chemin, la
        // réponse est demandée d'un bloc : cette durée est donc aussi celle que
        // le client passe à attendre son premier caractère.
        let debut_appel = Instant::now();

        let response_body = self
            .appeler_albert(&self.client, &url, prepare.corps, &request.model)
            .await?
            .text()
            .await
            .context("Impossible de lire le corps de la réponse")?;

        let duree_appel = debut_appel.elapsed();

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

        self.journaliser(&request.model, client, &completion_response, duree_appel);

        Ok(completion_response)
    }

    /// Demande la réponse à Albert en flux et rend la réponse HTTP, corps non
    /// lu, à charge de l'appelant de le décoder ([`crate::flux`]).
    ///
    /// Les mêmes compteurs qu'en mode complet sont alimentés avant l'appel : une
    /// requête streamée reste une requête traitée, et ses corrections ont eu
    /// lieu qu'Albert réponde ou non. Ce qui suit la réponse (log de contexte,
    /// jetons consommés) ne peut, lui, être connu qu'à la fin du flux : c'est
    /// l'appelant qui rappellera [`AlbertBackend::journaliser`] à ce moment.
    ///
    /// Toute la résilience 429 s'applique ici comme ailleurs : elle se joue sur
    /// les en-têtes de la réponse, donc avant le premier octet envoyé au client.
    #[tracing::instrument(
        name = "albert_send_stream",
        skip_all,
        fields(gen_ai.request.model = %request.model)
    )]
    pub async fn send_request_stream(
        &self,
        mut request: ChatCompletionRequest,
        client: &str,
    ) -> Result<reqwest::Response> {
        let url = self.config.albert_completions_url();
        let prepare = preparer_corps(&mut request, &url, Mode::Flux)?;

        self.metriques.enregistrer_requete_traitee();
        self.metriques
            .enregistrer_corrections(client, &prepare.corrections);

        self.appeler_albert(&self.client_flux, &url, prepare.corps, &request.model)
            .await
    }

    /// Envoie le corps à Albert, avec ou sans la couche de résilience 429.
    ///
    /// `RETRY_ENABLED=false` reproduit le comportement historique : une seule
    /// tentative, l'erreur remontant telle quelle au client.
    ///
    /// Le client HTTP est passé en paramètre parce que les deux modes n'ont pas
    /// le même réglage de délai : le mode complet borne l'appel entier, le mode
    /// flux ne borne que les silences (voir [`AlbertBackend::new`]).
    async fn appeler_albert(
        &self,
        client: &reqwest::Client,
        url: &str,
        body: bytes::Bytes,
        modele: &str,
    ) -> Result<reqwest::Response> {
        // Le garde tient la place dans la fenêtre jusqu'au retour d'Albert,
        // reprises comprises. Nommé, donc vivant jusqu'à la fin de la fonction.
        let _place = self.attendre_sa_place(modele, body.len()).await;

        let resultat = if self.config.retry_enabled {
            retry::execute_with_retry(
                client,
                url,
                &self.config.albert_api_key,
                body,
                modele,
                &self.throttle,
                &self.metriques,
            )
            .await
        } else {
            retry::execute_simple(client, url, &self.config.albert_api_key, body).await
        };

        // Les deux modes reprennent le corps du refus dans leur erreur : c'est
        // ici, et nulle part ailleurs, qu'une fenêtre plus étroite que celle
        // déclarée par Albert peut être apprise.
        if let Err(erreur) = &resultat {
            let libelle = format!("{:#}", erreur);
            self.corriger_fenetre_apres_refus(modele, &libelle);
            self.apprendre_rpm_apres_refus(modele, &libelle);
        }

        resultat
    }
}
