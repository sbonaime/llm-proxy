//! # Les deux chemins d'appel à Albert
//!
//! Mode complet et mode flux. Ils préparent le corps de la même façon, passent
//! par le même contrôle de plafond et la même couche de reprise 429 : seul
//! diffère ce qu'ils rendent, une réponse désérialisée ou la réponse HTTP dont
//! le corps reste à lire.

use super::preparation::{preparer_corps, Mode};
use super::AlbertBackend;
use crate::backend::retry;
use crate::models::openai::{
    ChatCompletionRequest, ChatCompletionResponse, Message, MessageContent,
};
use crate::sluicer::{self, Reservation};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use std::time::Instant;

impl AlbertBackend {
    // Le span isole l'appel Albert, reprises comprises, dans la trace HTTP.
    // `gen_ai.request.model` suit la convention GenAI d'OpenTelemetry et
    // porte le modèle réellement demandé, alias et repli déjà résolus.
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
        self.efforts.ajuster(&mut request);
        let prepare = preparer_corps(
            &mut request,
            &url,
            Mode::Complet,
            self.config.max_tokens_plafond,
            self.config.retrait_tool_calls_vides,
        )?;

        // Corrections et requête sont comptées avant l'appel, qu'Albert
        // réponde ou non. Rapporté aux seuls appels aboutis, le taux de
        // correction dépassait 100 % dès qu'une requête corrigée échouait.
        self.metriques.enregistrer_requete_traitee();
        self.metriques
            .enregistrer_corrections(client, &prepare.corrections);

        // Chronomètre l'appel pour le journaliser plus bas. Sur ce chemin, la
        // réponse est demandée d'un bloc : cette durée est donc aussi celle que
        // le client passe à attendre son premier caractère.
        let debut_appel = Instant::now();

        // La place tenue dans la fenêtre voyage jusqu'à `journaliser` : c'est là
        // que l'estimation cède au compte réel d'Albert.
        let (reponse, place) = self
            .appeler_avec_effort(&self.client, &url, prepare.corps, &mut request, client)
            .await?;

        let completion_response = lire_reponse(reponse).await?;
        let duree_appel = debut_appel.elapsed();

        self.journaliser(
            &request.model,
            client,
            &completion_response,
            duree_appel,
            &place,
            None,
        );

        self.retenir_hors_flux(&request.model, &place, debut_appel)
            .await;

        Ok(completion_response)
    }

    /// Demande la réponse à Albert en flux et rend la réponse HTTP, corps non
    /// lu, à charge de l'appelant de le décoder ([`crate::flux`]).
    ///
    /// Les mêmes compteurs qu'en mode complet sont alimentés avant l'appel : une
    /// requête streamée reste une requête traitée et ses corrections ont eu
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
    ) -> Result<(reqwest::Response, Reservation)> {
        let url = self.config.albert_completions_url();
        self.efforts.ajuster(&mut request);
        let prepare = preparer_corps(
            &mut request,
            &url,
            Mode::Flux,
            self.config.max_tokens_plafond,
            self.config.retrait_tool_calls_vides,
        )?;

        self.metriques.enregistrer_requete_traitee();
        self.metriques
            .enregistrer_corrections(client, &prepare.corrections);

        self.appeler_avec_effort(&self.client_flux, &url, prepare.corps, &mut request, client)
            .await
    }

    /// Appelle Albert et, si le modèle refuse le `reasoning_effort` demandé,
    /// relance une fois avec la valeur admise la plus proche.
    async fn appeler_avec_effort(
        &self,
        http: &reqwest::Client,
        url: &str,
        corps: bytes::Bytes,
        request: &mut ChatCompletionRequest,
        client: &str,
    ) -> Result<(reqwest::Response, Reservation)> {
        let resultat = self
            .appeler_albert(http, url, corps, &request.model, client, &request.messages)
            .await;
        let Err(erreur) = &resultat else {
            return resultat;
        };
        let refus = format!("{:#}", erreur);
        if !self.efforts.apprendre(&request.model, &refus) || !self.efforts.ajuster(request) {
            return resultat;
        }

        // Le corps est déjà préparé : seule la valeur de l'effort a changé.
        let corps = bytes::Bytes::from(
            serde_json::to_vec(request).context("Impossible de sérialiser la requête")?,
        );
        self.appeler_albert(http, url, corps, &request.model, client, &request.messages)
            .await
    }

    /// Retient la réponse complète le temps que la fenêtre rouvre pour la
    /// requête suivante.
    ///
    /// Sans flux, aucun ping n'est possible : la connexion reste muette et le
    /// client coupe vers 300 s. La retenue est donc bornée par ce qui reste du
    /// budget, l'appel lui-même en ayant déjà consommé une part.
    async fn retenir_hors_flux(&self, modele: &str, place: &Reservation, debut_appel: Instant) {
        let Some((retenue, cause)) = self.sluicer.retenue(place) else {
            return;
        };
        let Some(attente) = sluicer::retenue_bornee(retenue, debut_appel.elapsed()) else {
            return;
        };

        tracing::info!(
            "🪣 [spreader] réponse de {} retenue {:.0} s, {} pour la requête suivante",
            modele,
            attente.as_secs_f32(),
            cause
        );
        let _garde = self
            .sluicer
            .retenir_spreader(place.modele(), cause, attente);
        tokio::time::sleep(attente).await;
    }

    /// Envoie le corps à Albert, avec ou sans la couche de résilience 429.
    ///
    /// `RETRY_ENABLED=false` reproduit le comportement historique : une seule
    /// tentative, l'erreur remontant telle quelle au client.
    ///
    /// Le client HTTP est passé en paramètre parce que les deux modes n'ont pas
    /// le même réglage de délai : le mode complet borne l'appel entier, le mode
    /// flux ne borne que les silences (voir [`AlbertBackend::new`]).
    pub(super) async fn appeler_albert(
        &self,
        http: &reqwest::Client,
        url: &str,
        body: bytes::Bytes,
        modele: &str,
        client: &str,
        messages: &[Message],
    ) -> Result<(reqwest::Response, Reservation)> {
        let user_agent = user_agent_sortant(client);
        let octets = body.len();

        // Le portillon range ses fenêtres sous le nom canonique, comme les
        // compteurs : deux alias du même modèle partagent un seul quota.
        let canonique = self.fenetres.nom_canonique(modele);
        let canonique = canonique.as_deref().unwrap_or(modele);

        // Le coût de cette requête se déduit du tour précédent de la même
        // conversation, mieux que d'une division de la taille du corps.
        let cle = sluicer::empreinte_conversation(canonique, client, messages);

        // Plancher et prédiction ignorent le poids des images base64 : Albert
        // ne les compte pas (mesuré le 2026-10-12).
        let octets_nets = octets.saturating_sub(octets_binaires(messages));
        if let Some((plancher, limite)) = self.sluicer.depassement_du_quota(canonique, octets_nets)
        {
            tracing::warn!(
                "🚫 {} : requête refusée localement, {} octets nets, plancher {} jetons, quota d'une minute {}",
                canonique,
                octets_nets,
                plancher,
                limite
            );
            return Err(
                anyhow::Error::new(crate::backend::StatusHint::finalise(400, None)).context(
                    format!(
                        "Requête de {} octets, soit au moins {} jetons : plus que le quota d'une \
                     minute ({}). Réduire le contexte envoyé.",
                        octets_nets, plancher, limite
                    ),
                ),
            );
        }

        // La place est prise dans la fenêtre avant l'envoi et n'en sort qu'à la
        // purge, une minute plus tard : une requête perdue en route a pu
        // arriver chez Albert, une requête refusée la garde pour sa reprise.
        let place = self
            .sluicer
            .attendre_sa_place(canonique, client, octets_nets, cle)
            .await;

        let resultat = self
            .envoyer(http, url, body, &user_agent, modele, canonique, &place)
            .await;

        // Le chemin sans reprise ne passe pas par `sur_refus` et un refus de
        // fenêtre est un 400, jamais repris. `retenir` dédoublonne, un double
        // appel ne coûte rien.
        match &resultat {
            Ok(reponse) => self
                .sluicer
                .apprendre_des_entetes(canonique, reponse.headers()),
            Err(erreur) => {
                let libelle = format!("{:#}", erreur);
                self.corriger_fenetre_apres_refus(modele, &libelle);
                self.sluicer.apprendre_du_refus(canonique, &libelle);
            }
        }

        resultat.map(|reponse| (reponse, place))
    }

    /// L'envoi lui-même, avec ou sans la couche de résilience 429.
    #[allow(clippy::too_many_arguments)]
    async fn envoyer(
        &self,
        http: &reqwest::Client,
        url: &str,
        body: bytes::Bytes,
        user_agent: &str,
        modele: &str,
        canonique: &str,
        place: &Reservation,
    ) -> Result<reqwest::Response> {
        let en_tetes = retry::EnTetes {
            auth_token: &self.config.albert_api_key,
            user_agent,
        };

        if !self.config.retry_enabled {
            return retry::execute_simple(http, url, en_tetes, body).await;
        }

        // Chaque 429 vu par la reprise, y compris ceux qu'elle absorbe. Les
        // anciens corps citaient les plafonds ; le refus ne coûte plus rien
        // chez Albert depuis sa 0.9.1, sauf `REFUS_DANS_FENETRE=true`.
        let sur_refus = |corps: &str| {
            self.corriger_fenetre_apres_refus(modele, corps);
            self.sluicer.apprendre_du_refus(canonique, corps);
            self.sluicer.noter_refus(place, corps);
            if self.config.refus_dans_fenetre {
                self.sluicer.compter_refus(place);
            }
            self.sluicer.sans_espoir(place, corps)
        };

        // La reprise attend la fenêtre plutôt qu'un backoff aveugle quand
        // celle-ci est plus longue. La place déjà posée est exclue du calcul :
        // c'est celle de la requête qu'on s'apprête à renvoyer.
        let attente = || self.sluicer.attente_reprise(place);
        let retenir = |prevue| self.sluicer.retenir_reprise(canonique, prevue);
        let retenir_panne = |prevue| self.sluicer.retenir_panne(canonique, prevue);
        let renvoyer = || self.sluicer.redater(place);

        retry::execute_with_retry(
            http,
            url,
            en_tetes,
            body,
            retry::SuiviModele {
                // Le nom canonique : refus, pannes et cooldowns rejoignent la
                // ligne où les réussites sont comptées.
                model: canonique,
                throttle: &self.throttle,
                metriques: &self.metriques,
                sante: &self.sante,
                sur_refus: &sur_refus,
                attente: &attente,
                retenir: &retenir,
                retenir_panne: &retenir_panne,
                renvoyer: &renvoyer,
                intervalle_panne: std::time::Duration::from_secs(
                    self.config.retry_panne_intervalle_secs,
                ),
            },
        )
        .await
    }
}

/// Poids des charges base64 (`image_url` en data URI) portées par les
/// messages. Une URL externe ne pèse rien.
fn octets_binaires(messages: &[Message]) -> usize {
    messages
        .iter()
        .filter_map(|message| message.content.as_ref())
        .filter_map(|contenu| match contenu {
            MessageContent::Parts(parties) => Some(parties.as_slice()),
            MessageContent::Text(_) => None,
        })
        .flatten()
        .filter_map(|partie| partie.image_url.as_ref())
        .map(|image| &image.url)
        .filter(|url| url.starts_with("data:"))
        .map(|url| url.len())
        .sum()
}

/// Lit et désérialise la réponse complète d'Albert.
async fn lire_reponse(reponse: reqwest::Response) -> Result<ChatCompletionResponse> {
    let corps = reponse
        .text()
        .await
        .context("Impossible de lire le corps de la réponse")?;
    tracing::trace!("Réponse brute: {}", corps);

    let completion: ChatCompletionResponse = serde_json::from_str(&corps).with_context(|| {
        format!(
            "Impossible de désérialiser la réponse d'Albert. Corps: {}",
            format_body_preview(&corps, 200)
        )
    })?;

    tracing::debug!(
        "Réponse reçue: id={}, model={}, choices={}",
        completion.id,
        completion.model,
        completion.choices.len()
    );
    Ok(completion)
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
