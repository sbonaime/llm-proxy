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
            .appeler_albert(&self.client, &url, prepare.corps, &request.model, client)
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

        self.appeler_albert(
            &self.client_flux,
            &url,
            prepare.corps,
            &request.model,
            client,
        )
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
        http: &reqwest::Client,
        url: &str,
        body: bytes::Bytes,
        modele: &str,
        client: &str,
    ) -> Result<reqwest::Response> {
        let user_agent = user_agent_sortant(client);

        // Le garde tient la place dans la fenêtre jusqu'au retour d'Albert,
        // reprises comprises. Nommé, donc vivant jusqu'à la fin de la fonction.
        let _place = self.attendre_sa_place(modele, body.len()).await;

        let en_tetes = retry::EnTetes {
            auth_token: &self.config.albert_api_key,
            user_agent: &user_agent,
        };

        // Chaque 429 vu par la reprise, y compris ceux qu'elle absorbe. Le
        // corps cite le plafond RPM, la seule source qui le nomme par modèle.
        let sur_refus = |corps: &str| {
            self.corriger_fenetre_apres_refus(modele, corps);
            self.apprendre_rpm_apres_refus(modele, corps);
        };

        let resultat = if self.config.retry_enabled {
            retry::execute_with_retry(
                http,
                url,
                en_tetes,
                body,
                retry::SuiviModele {
                    model: modele,
                    throttle: &self.throttle,
                    metriques: &self.metriques,
                    sur_refus: &sur_refus,
                },
            )
            .await
        } else {
            retry::execute_simple(http, url, en_tetes, body).await
        };

        // Le chemin sans reprise ne passe pas par `sur_refus`, et un refus de
        // fenêtre est un 400, jamais repris. `retenir` dédoublonne, un double
        // appel ne coûte rien.
        if let Err(erreur) = &resultat {
            let libelle = format!("{:#}", erreur);
            self.corriger_fenetre_apres_refus(modele, &libelle);
            self.apprendre_rpm_apres_refus(modele, &libelle);
        }

        resultat
    }
}

/// Étiquette annoncée à Albert : le client d'origine, puis le proxy.
///
/// Sans cet en-tête, Albert voyait passer des appels sans savoir de quel outil
/// ils venaient ni qu'un proxy s'interposait.
///
/// La valeur vient du client, donc elle est filtrée : seuls les caractères
/// ASCII imprimables passent, un en-tête n'en accepte pas d'autres. Ce qui
/// reste est vide, le proxy s'annonce seul.
fn user_agent_sortant(client: &str) -> String {
    const PROXY: &str = concat!("llm-proxy/", env!("CARGO_PKG_VERSION"));

    let origine: String = client
        .chars()
        .filter(|c| c.is_ascii_graphic())
        .take(crate::metriques::LONGUEUR_CLIENT_MAX)
        .collect();

    if origine.is_empty() || origine == crate::metriques::CLIENT_INCONNU {
        return PROXY.to_string();
    }
    format!("{} {}", origine, PROXY)
}

#[cfg(test)]
mod tests_user_agent {
    use super::user_agent_sortant;

    #[test]
    fn le_client_precede_le_proxy() {
        let ua = user_agent_sortant("claude-cli/2.0.1");
        assert!(
            ua.starts_with("claude-cli/2.0.1 llm-proxy/"),
            "reçu : {}",
            ua
        );
    }

    #[test]
    fn un_client_inconnu_laisse_le_proxy_seul() {
        assert!(!user_agent_sortant("inconnu").contains(' '));
        assert!(!user_agent_sortant("").contains(' '));
    }

    /// Le client choisit son `User-Agent` : un retour chariot y ajouterait un
    /// en-tête de son cru dans la requête vers Albert.
    #[test]
    fn les_caracteres_hors_ascii_imprimable_sont_retires() {
        let ua = user_agent_sortant("mon-agent\r\nAuthorization:\u{a0}Bearer vol\u{0}");
        assert_eq!(
            ua.split(' ').next(),
            Some("mon-agentAuthorization:Bearervol")
        );
        assert!(!ua.contains('\r') && !ua.contains('\n'));
    }
}
