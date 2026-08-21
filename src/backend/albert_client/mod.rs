//! # Backend Albert
//!
//! Client HTTP vers l'API Albert (Étalab). Ce module connaît uniquement
//! `reqwest` : il envoie la requête et rend la réponse. La logique d'adaptation
//! des messages aux contraintes d'Albert vit dans les sous-modules :
//! - [`message_sanitize`] : nettoyage des IDs, pontage des rôles, repli des
//!   messages `system` en cours de conversation ;
//! - [`context_log`] : construction du log d'usage du contexte et du coût de
//!   la génération (durée de l'appel, jetons de sortie).

mod context_log;
mod fenetres_contexte;
mod message_sanitize;
mod preparation;

/// Re-export : `instantane_fenetres` rend ce type, les appelants doivent
/// pouvoir le nommer.
pub(crate) use fenetres_contexte::ModeleDeclare;

use crate::backend::retry::{self, ThrottleState};
use crate::config::Config;
use crate::metriques::modeles::AppelAlbert;
use crate::metriques::Metriques;
use crate::models::openai::{ChatCompletionRequest, ChatCompletionResponse, ModelEntry, ModelList};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use context_log::journaliser_cout;
use fenetres_contexte::TableFenetres;
use preparation::{preparer_corps, Mode};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Délai de connexion des deux clients HTTP.
///
/// Séparé du délai de lecture : une machine injoignable doit être signalée en
/// quelques secondes, alors qu'un modèle qui réfléchit a droit à des minutes.
const CONNEXION_TIMEOUT_SECS: u64 = 10;

/// Attente maximale avant l'envoi quand la fenêtre TPM est pleine.
///
/// Au-delà, la requête part quand même : la saturation vient alors d'ailleurs
/// (un autre client sur la même clé) et attendre plus ne garantit rien.
const ATTENTE_TPM_MAX: Duration = Duration::from_secs(20);

/// Intervalle du relevé des plafonds sur le compte, en mode `auto`.
///
/// Albert change ses quotas sans préavis. Six heures suffisent : le proxy sert
/// une machine, pas une flotte, et un plafond faux ne coûte au pire qu'une
/// attente de [`ATTENTE_TPM_MAX`] par requête.
const RELEVE_PLAFONDS: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone)]
pub struct AlbertBackend {
    client: Client,
    /// Client réservé aux appels streamés.
    ///
    /// Distinct du précédent pour une seule raison : son délai porte sur les
    /// silences (`read_timeout`) et non sur l'appel entier. Un flux de dix
    /// minutes est légitime et ne doit pas être coupé, un flux muet pendant le
    /// délai imparti ne l'est pas et doit l'être.
    client_flux: Client,
    config: Config,
    throttle: ThrottleState,
    /// Fenêtres de contexte des modèles, préchargées au démarrage et
    /// rechargées en tâche de fond si le préchargement a échoué. Sert à
    /// afficher le pourcentage de contexte utilisé dans les logs.
    fenetres: TableFenetres,
    /// Compteurs d'activité, alimentés à chaque appel abouti et lus par la
    /// page d'état.
    metriques: Metriques,
    /// Plafond TPM relevé sur le compte, en mode `auto`. `None` tant qu'il n'a
    /// pas été relevé, ou quand le compte en déclare plusieurs.
    tpm_releve: Arc<Mutex<Option<u64>>>,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        // Délai réglable par `ALBERT_TIMEOUT_SECS` : le temps de lecture du
        // contexte par Albert croît très vite avec sa taille, et une valeur trop
        // basse coupe les conversations longues (voir `Config`).
        let client = Client::builder()
            .timeout(Duration::from_secs(config.albert_timeout_secs))
            .build()
            .context("Impossible de créer le client HTTP")?;

        let client_flux = Client::builder()
            .connect_timeout(Duration::from_secs(CONNEXION_TIMEOUT_SECS))
            .read_timeout(Duration::from_secs(config.albert_timeout_secs))
            .build()
            .context("Impossible de créer le client HTTP de streaming")?;

        tracing::info!(
            "⏱  Délai maximal d'un appel à Albert : {} s (en flux : {} s de silence)",
            config.albert_timeout_secs,
            config.albert_timeout_secs
        );

        if config.retry_enabled {
            tracing::info!("🛡  Résilience 429 activée (RETRY_ENABLED=true)");
        } else {
            tracing::info!("🚫 Résilience 429 désactivée (RETRY_ENABLED=false)");
        }

        Ok(Self {
            client,
            client_flux,
            config,
            throttle: ThrottleState::new(),
            fenetres: TableFenetres::default(),
            metriques: Metriques::new(),
            tpm_releve: Arc::new(Mutex::new(None)),
        })
    }

    /// Compteurs d'activité, pour la page d'état.
    pub fn metriques(&self) -> &Metriques {
        &self.metriques
    }

    /// État de résilience 429, modèle par modèle, pour la page d'état.
    pub fn instantane_throttle(&self) -> Vec<crate::backend::retry::InstantaneThrottle> {
        self.throttle.instantane()
    }

    /// Modèles connus et leur fenêtre de contexte, pour la page d'état.
    pub fn instantane_fenetres(&self) -> Vec<ModeleDeclare> {
        self.fenetres.instantane()
    }

    /// Racine de l'API Albert visée, pour la page d'état.
    pub fn url_backend(&self) -> &str {
        &self.config.albert_api_url
    }

    /// Vrai si la résilience 429 est active.
    pub fn retry_actif(&self) -> bool {
        self.config.retry_enabled
    }

    /// Délai maximal d'un appel à Albert, en secondes.
    pub fn timeout_secs(&self) -> u64 {
        self.config.albert_timeout_secs
    }

    /// Précharge la table des fenêtres de contexte depuis `/v1/models` d'Albert.
    ///
    /// Appelé une fois au démarrage. En cas d'échec (Albert injoignable), la
    /// table reste vide et les logs d'usage omettent simplement le pourcentage :
    /// la fonction ne fait jamais échouer le démarrage.
    ///
    /// L'échec arme une reprise périodique en tâche de fond, qui s'arrête au
    /// premier succès. Sans elle, un Albert indisponible au démarrage laissait
    /// la table vide indéfiniment : la seule autre reprise part du chemin d'une
    /// requête de conversation *aboutie*, or tant qu'Albert est down aucune
    /// requête n'aboutit, et le proxy devait être relancé à la main.
    pub async fn warm_context_lengths(&self) {
        if self.fenetres.reclamer_chargement() {
            self.charger_fenetres().await;
        }
        if self.fenetres.chargee() {
            return;
        }

        tracing::warn!(
            "Fenêtres de contexte indisponibles au démarrage, reprise toutes les {} s.",
            fenetres_contexte::DELAI_ENTRE_TENTATIVES.as_secs()
        );
        let backend = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(fenetres_contexte::DELAI_ENTRE_TENTATIVES).await;
                if backend.fenetres.chargee() {
                    return;
                }
                if backend.fenetres.reclamer_chargement() {
                    backend.charger_fenetres().await;
                }
            }
        });
    }

    /// Relève les plafonds TPM sur le compte, puis recommence toutes les
    /// [`RELEVE_PLAFONDS`]. Ne fait rien hors du mode `auto`.
    ///
    /// Le relevé remplace la table écrite à la main : Albert change ses quotas
    /// sans préavis, un chiffre recopié dans un `.env` vieillit sans le dire.
    pub fn surveiller_plafonds(&self) {
        if !self.config.tpm_auto {
            return;
        }

        let backend = self.clone();
        tokio::spawn(async move {
            loop {
                backend.resoudre_plafonds().await;
                tokio::time::sleep(RELEVE_PLAFONDS).await;
            }
        });
    }

    /// Un relevé : lit `/v1/me/info` et retient le plafond s'il est unique.
    ///
    /// ponytail: le compte rend ses limites par `router_id`, sans nom de
    /// modèle. Tant qu'il n'en déclare qu'une, la correspondance est inutile.
    /// Plusieurs valeurs, le proxy s'abstient plutôt que d'en attribuer une au
    /// hasard : c'est alors à `TPM_LIMITES` de trancher, modèle par modèle.
    async fn resoudre_plafonds(&self) {
        let declares = match self.lire_limites_compte().await {
            Ok(valeurs) => valeurs,
            Err(e) => {
                tracing::warn!("⚠  Plafonds TPM du compte illisibles : {:#}", e);
                return;
            }
        };

        let retenu = plafond_unique(&declares);
        if retenu.is_none() && declares.len() > 1 {
            tracing::warn!(
                "⚠  Le compte déclare plusieurs plafonds TPM {:?} sans nommer les modèles : renseignez TPM_LIMITES au format modele:jetons",
                declares
            );
        }

        let Ok(mut courant) = self.tpm_releve.lock() else {
            return;
        };
        if *courant != retenu {
            match retenu {
                Some(valeur) => tracing::info!(
                    "📉 Plafond TPM relevé sur le compte : {} jetons/min pour tous les modèles",
                    valeur
                ),
                None => tracing::warn!("⚠  Aucun plafond TPM applicable, contrôle suspendu"),
            }
            *courant = retenu;
        }
    }

    /// Plafond applicable à un modèle : la table à la main d'abord, le relevé
    /// du compte ensuite.
    fn plafond_de(&self, nom: &str, demande: &str) -> Option<u64> {
        self.config
            .tpm_limites
            .get(nom)
            .or_else(|| self.config.tpm_limites.get(demande))
            .copied()
            .or_else(|| *self.tpm_releve.lock().ok()?)
    }

    /// Plafonds écrits à la main, pour la page d'état.
    pub fn tpm_limites(&self) -> &HashMap<String, u64> {
        &self.config.tpm_limites
    }

    /// Plafond relevé sur le compte, appliqué à défaut d'entrée nommée.
    ///
    /// Rendu à part de la table : le compte donne une valeur, pas la liste des
    /// modèles auxquels elle s'applique. L'étendre à tous les modèles déclarés
    /// afficherait un plafond sur les embeddings et le rerank, dont les
    /// routeurs n'en ont aucun.
    pub fn tpm_defaut(&self) -> Option<u64> {
        self.tpm_releve.lock().ok().and_then(|v| *v)
    }

    /// Plafonds TPM appliqués au compte, lus sur `/v1/me/info`.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let url = crate::utils::joindre_url(&self.config.albert_api_url, "me/info");

        let corps = self
            .client
            .get(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .context("Appel de /me/info")?
            .error_for_status()
            .context("Statut de /me/info")?
            .text()
            .await
            .context("Lecture de /me/info")?;

        tpm_declares(&corps)
    }

    /// Interroge `/v1/models` et remplace la table des fenêtres de contexte.
    ///
    /// N'échoue jamais : un appel infructueux laisse la table en l'état et se
    /// contente d'un avertissement, la table vide étant déjà gérée à
    /// l'affichage.
    async fn charger_fenetres(&self) {
        match self.list_models().await {
            Ok(modeles) => self.fenetres.remplir(modeles),
            Err(e) => tracing::warn!("Impossible de charger les fenêtres de contexte : {:#}", e),
        }
    }

    /// Lance un rechargement de la table en tâche de fond, si les conditions
    /// sont réunies.
    ///
    /// Volontairement détaché : la réponse d'Albert est déjà construite quand
    /// cet appel a lieu, et attendre `/v1/models` ici retarderait le client
    /// pour une information qui ne sert qu'aux logs. Le pourcentage réapparaît
    /// donc à la requête suivante, pas à celle-ci.
    fn relancer_chargement_fenetres(&self) {
        if !self.fenetres.reclamer_chargement() {
            return;
        }
        let backend = self.clone();
        tokio::spawn(async move {
            backend.charger_fenetres().await;
        });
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
        self.attendre_place_tpm(modele).await;

        if self.config.retry_enabled {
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
        }
    }

    /// Retient la requête tant que la fenêtre TPM du modèle est pleine.
    ///
    /// Un 429 coûte un aller-retour et un backoff plus long que l'attente
    /// réelle. Sans plafond connu, la méthode ne fait rien.
    async fn attendre_place_tpm(&self, modele: &str) {
        // Compteurs rangés sous le nom canonique, comme dans `journaliser`.
        let nom = self.fenetres.nom_canonique(modele);
        let nom = nom.as_deref().unwrap_or(modele);

        let Some(limite) = self.plafond_de(nom, modele) else {
            return;
        };
        let Some(attente) = self.metriques.attente_tpm(nom, limite) else {
            return;
        };

        if attente > ATTENTE_TPM_MAX {
            tracing::warn!(
                "⚠  Fenêtre TPM de {} pleine ({} jetons/min) pour encore {:.1} s, requête envoyée sans attendre",
                nom,
                limite,
                attente.as_secs_f32()
            );
            return;
        }

        tracing::info!(
            "⏳ Fenêtre TPM de {} pleine ({} jetons/min), attente de {:.1} s avant envoi",
            nom,
            limite,
            attente.as_secs_f32()
        );
        tokio::time::sleep(attente).await;
    }

    /// Résout la fenêtre de contexte du modèle et journalise le coût de l'appel.
    ///
    /// Une fenêtre introuvable alors qu'Albert vient manifestement de répondre
    /// signale un préchargement raté au démarrage : on relance le chargement en
    /// tâche de fond pour que le pourcentage revienne de lui-même.
    ///
    /// Publique parce que le chemin streamé ne connaît la réponse complète qu'à
    /// la fin du flux : il assemble les deltas puis appelle cette méthode, pour
    /// que les deux chemins produisent la même ligne de journal et les mêmes
    /// compteurs.
    pub fn journaliser(
        &self,
        modele_demande: &str,
        client: &str,
        reponse: &ChatCompletionResponse,
        duree: Duration,
    ) {
        let fenetre = self
            .fenetres
            .fenetre_de(modele_demande)
            .or_else(|| self.fenetres.fenetre_de(&reponse.model));

        if fenetre.is_none() {
            self.relancer_chargement_fenetres();
        }

        // Compté sous le nom stable du modèle, pas sous celui demandé : deux
        // clients visant le même modèle par deux alias différents doivent
        // alimenter une seule ligne. Table pas encore chargée, on garde le nom
        // demandé.
        let nom_compte = self
            .fenetres
            .nom_canonique(modele_demande)
            .or_else(|| self.fenetres.nom_canonique(&reponse.model));
        let nom_compte = nom_compte.as_deref().unwrap_or(modele_demande);

        // Les compteurs sont alimentés ici, au même endroit que la ligne de
        // journal : les deux décrivent le même appel et ne peuvent donc pas
        // raconter deux histoires différentes.
        if let Some(usage) = &reponse.usage {
            self.metriques.enregistrer_appel(AppelAlbert {
                modele: nom_compte,
                client,
                jetons_entree: usage.prompt_tokens,
                jetons_sortie: usage.completion_tokens,
                duree,
                occupation_contexte_pct: occupation_contexte(usage.prompt_tokens, fenetre),
            });
        }

        journaliser_cout(modele_demande, reponse, duree, fenetre);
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

/// Ce que `/v1/me/info` dit du compte : seules ses limites nous intéressent.
#[derive(serde::Deserialize)]
struct InfoCompte {
    limits: Vec<LimiteCompte>,
}

/// Une limite du compte. `value` est nul quand la limite n'est pas appliquée.
#[derive(serde::Deserialize)]
struct LimiteCompte {
    #[serde(rename = "type")]
    genre: String,
    value: Option<u64>,
}

/// Le plafond applicable à tous les modèles, s'il n'y en a qu'un.
///
/// Deux valeurs ou plus, aucune attribution n'est possible : le compte ne dit
/// pas quel routeur sert quel modèle.
fn plafond_unique(declares: &[u64]) -> Option<u64> {
    match declares {
        [unique] => Some(*unique),
        _ => None,
    }
}

/// Les plafonds TPM distincts déclarés par le compte, triés.
fn tpm_declares(corps: &str) -> Result<Vec<u64>> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps de /me/info")?;

    let mut valeurs: Vec<u64> = info
        .limits
        .into_iter()
        .filter(|limite| limite.genre == "tpm")
        .filter_map(|limite| limite.value)
        .collect();
    valeurs.sort_unstable();
    valeurs.dedup();
    Ok(valeurs)
}

#[cfg(test)]
mod tests;

/// Part de la fenêtre de contexte occupée par le prompt, en pourcent.
///
/// `None` quand la fenêtre est inconnue : mieux vaut ne rien afficher qu'un
/// pourcentage calculé sur une valeur inventée.
fn occupation_contexte(jetons_entree: u32, fenetre: Option<u32>) -> Option<u32> {
    let fenetre = fenetre.filter(|taille| *taille > 0)?;
    Some((jetons_entree as u64 * 100 / fenetre as u64) as u32)
}
