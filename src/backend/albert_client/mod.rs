//! # Backend Albert
//!
//! Client HTTP vers l'API Albert (Étalab). Ce module connaît uniquement
//! `reqwest` : il envoie la requête et rend la réponse. La logique d'adaptation
//! des messages aux contraintes d'Albert vit dans les sous-modules :
//! - [`message_sanitize`] : nettoyage des IDs, pontage des rôles, repli des
//!   messages `system` en cours de conversation ;
//! - [`context_log`] : construction du log d'usage du contexte et du coût de
//!   la génération (durée de l'appel, jetons de sortie) ;
//! - [`envoi`] : les deux chemins d'appel, complet et streamé et la couche de
//!   résilience 429 qu'ils partagent.
//!
//! Le débit vers Albert, lui, est réglé par [`crate::sluicer`] : plafonds,
//! fenêtre glissante et attente avant l'envoi.

mod context_log;
mod envoi;
mod fenetres_contexte;
mod message_sanitize;
mod preparation;

/// Re-export : `instantane_fenetres` rend ce type, les appelants doivent
/// pouvoir le nommer.
pub(crate) use fenetres_contexte::ModeleDeclare;

use crate::backend::retry::ThrottleState;
use crate::config::Config;
use crate::metriques::modeles::AppelAlbert;
use crate::metriques::Metriques;
use crate::models::openai::{ChatCompletionResponse, ModelEntry, ModelList};
use crate::sluicer::{GardeAttente, Reservation, Sluicer};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use context_log::journaliser_cout;
use fenetres_contexte::TableFenetres;
use reqwest::Client;
use std::time::Duration;

/// Délai de connexion des deux clients HTTP.
///
/// Séparé du délai de lecture : une machine injoignable doit être signalée en
/// quelques secondes, alors qu'un modèle qui réfléchit a droit à des minutes.
const CONNEXION_TIMEOUT_SECS: u64 = 10;

/// Délai maximal d'une transcription audio.
///
/// Albert lit le fichier entier avant de répondre : quelques minutes d'audio
/// prennent bien plus que les dix secondes des routes de compte.
const TRANSCRIPTION_TIMEOUT_SECS: u64 = 300;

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
    /// Le portillon qui règle le débit vers Albert : plafonds, fenêtre
    /// glissante et attente avant l'envoi.
    sluicer: Sluicer,
    /// Quels modèles d'Albert sont tombés. La reprise sur panne absorbant les
    /// 502 et 503, c'est le seul endroit qui garde trace d'une panne en cours.
    sante: crate::backend::sante::SanteBackend,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        // Délai réglable par `ALBERT_TIMEOUT_SECS` : le temps de lecture du
        // contexte par Albert croît très vite avec sa taille et une valeur trop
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

        let metriques = Metriques::new();
        // Le sluicer reprend le client du backend : `reqwest` partage son pool
        // derrière un `Arc`, aucune connexion de plus n'est ouverte.
        let sluicer = Sluicer::new(&config, client.clone());

        Ok(Self {
            client,
            client_flux,
            config,
            throttle: ThrottleState::new(),
            fenetres: TableFenetres::default(),
            metriques,
            sluicer,
            sante: crate::backend::sante::SanteBackend::new(),
        })
    }

    /// Relève les plafonds du compte en tâche de fond. Sans `TPM_LIMITES=auto`,
    /// ne fait rien.
    pub fn surveiller_plafonds(&self) {
        self.sluicer.surveiller_plafonds();
        self.sluicer.surveiller_journee();
    }

    /// Plafond de jetons par minute relevé sur le compte, pour la page d'état.
    pub fn tpm_plafond(&self) -> Option<u64> {
        self.sluicer.tpm_plafond()
    }

    /// Temps pendant lequel retenir la fin d'une réponse, pour que la requête
    /// suivante trouve la place libre. Voir `crate::sluicer::spreader`.
    pub fn retenue(&self, place: &Reservation) -> Option<(Duration, &'static str)> {
        self.sluicer.retenue(place)
    }

    /// Vrai si `SPREADER_MESSAGE` demande d'annoncer la retenue au client.
    /// Seuil d'occupation du lissage, en pourcentage. Zéro, il est coupé.
    pub fn spreader_lissage(&self) -> u8 {
        self.config.spreader_lissage
    }

    pub fn spreader_message(&self) -> bool {
        self.config.spreader_message
    }

    /// Inscrit une retenue au registre du sluicer, pour la page d'état.
    pub fn retenir_spreader(&self, modele: &str, prevue: Duration) -> GardeAttente {
        self.sluicer.retenir_spreader(modele, prevue)
    }

    /// L'état du portillon, pour la page d'état.
    pub fn instantane_sluicer(&self) -> crate::sluicer::InstantaneSluicer {
        self.sluicer.instantane()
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

    /// Modèles d'Albert actuellement en panne, pour la page d'état.
    pub fn instantane_sante(&self) -> Vec<crate::backend::sante::VueSante> {
        self.sante.instantane()
    }

    /// Modèles qui ont déjà répondu et depuis quand, pour la page d'état.
    pub fn instantane_reponses(&self) -> Vec<crate::backend::sante::VueReponse> {
        self.sante.reponses()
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

    /// Adresse d'écoute, pour la page d'état : `0.0.0.0` sert la clé Albert à
    /// qui atteint le port, la loopback non.
    pub fn ecoute(&self) -> String {
        format!("{}:{}", self.config.proxy_host, self.config.proxy_port)
    }

    /// Vrai si le spreader retient la fin des réponses. Faux, le seuil de
    /// lissage ne s'applique pas.
    pub fn spreader_actif(&self) -> bool {
        self.config.spreader_enabled
    }

    /// Intervalle des tentatives sur panne d'Albert, en secondes.
    pub fn retry_panne_intervalle_secs(&self) -> u64 {
        self.config.retry_panne_intervalle_secs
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
    /// requête n'aboutit et le proxy devait être relancé à la main.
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

    /// Interroge `/v1/models` et remplace la table des fenêtres de contexte.
    ///
    /// N'échoue jamais : un appel infructueux laisse la table en l'état et se
    /// contente d'un avertissement, la table vide étant déjà gérée à
    /// l'affichage.
    async fn charger_fenetres(&self) {
        match self.list_models().await {
            Ok(modeles) => {
                // Avant `remplir`, qui consomme la liste : le portillon a
                // besoin de tous les modèles, y compris ceux sans fenêtre, qui
                // occupent leur rang dans les quotas du compte.
                self.sluicer
                    .declarer_modeles(fenetres_contexte::noms_par_creation(&modeles));
                self.fenetres.remplir(modeles);
            }
            Err(e) => tracing::warn!("Impossible de charger les fenêtres de contexte : {:#}", e),
        }
    }

    /// Aligne la table sur la fenêtre qu'un refus d'Albert vient de citer.
    ///
    /// Appelé sur toute erreur d'appel, quel qu'en soit le motif : c'est la
    /// lecture du message qui trie et un refus sans fenêtre citée ne change
    /// rien.
    pub(super) fn corriger_fenetre_apres_refus(&self, modele: &str, erreur: &str) {
        let Some(reelle) = fenetres_contexte::fenetre_citee(erreur) else {
            return;
        };
        let refus = fenetres_contexte::Refus {
            citee: reelle,
            max_tokens: fenetres_contexte::max_tokens_cite(erreur),
            entree: fenetres_contexte::entree_citee(erreur),
        };
        let Some(retenue) = self.fenetres.corriger(modele, refus) else {
            return;
        };
        let source = if retenue == reelle {
            "citée par le refus"
        } else {
            "plus grand compte accepté"
        };
        tracing::warn!(
            "📊 Fenêtre de {} fixée à {} tokens ({}) : Albert refuse au-delà, \
             quelle que soit la valeur annoncée par /v1/models.",
            modele,
            retenue,
            source
        );
    }

    /// Lance un rechargement de la table en tâche de fond, si les conditions
    /// sont réunies.
    ///
    /// Volontairement détaché : la réponse d'Albert est déjà construite quand
    /// cet appel a lieu et attendre `/v1/models` ici retarderait le client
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

    /// Compte les réponses portant des appels d'outils, sous le nom canonique.
    ///
    /// Appelée après le pipeline de correction, et non depuis
    /// [`Self::journaliser`], qui voit la réponse brute d'Albert.
    pub fn compter_outils(&self, modele_demande: &str, reponse: &ChatCompletionResponse) {
        let porte_des_outils = reponse.choices.iter().any(|choix| {
            choix
                .message
                .tool_calls
                .as_ref()
                .is_some_and(|t| !t.is_empty())
        });
        if !porte_des_outils {
            return;
        }

        let nom = self
            .fenetres
            .nom_canonique(modele_demande)
            .or_else(|| self.fenetres.nom_canonique(&reponse.model));
        self.metriques
            .enregistrer_outils(nom.as_deref().unwrap_or(modele_demande));
    }

    /// Résout la fenêtre de contexte du modèle et journalise le coût de l'appel.
    ///
    /// Chaque appel abouti est aussi l'occasion de recharger la table, si elle
    /// a échoué au démarrage ou si elle a dépassé sa durée de validité.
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
        place: &Reservation,
    ) {
        // Inconditionnel : c'est `reclamer_chargement` qui juge, sur la
        // fraîcheur de la table et la cadence des tentatives.
        self.relancer_chargement_fenetres();

        // Compté sous le nom stable du modèle, pas sous celui demandé : deux
        // clients visant le même modèle par deux alias différents doivent
        // alimenter une seule ligne. Table pas encore chargée, on garde le nom
        // demandé.
        let nom_compte = self
            .fenetres
            .nom_canonique(modele_demande)
            .or_else(|| self.fenetres.nom_canonique(&reponse.model));
        let nom_compte = nom_compte.as_deref().unwrap_or(modele_demande);

        // Observer avant de lire la fenêtre, sinon la requête qui fait monter
        // le plancher afficherait plus de 100 % sur sa propre ligne.
        if let Some(usage) = &reponse.usage {
            if self.fenetres.observer(nom_compte, usage.prompt_tokens) {
                tracing::info!(
                    "📊 Fenêtre de {} relevée à {} tokens : accepté par Albert.",
                    nom_compte,
                    usage.prompt_tokens
                );
            }
        }

        let fenetre = self
            .fenetres
            .fenetre_de(modele_demande)
            .or_else(|| self.fenetres.fenetre_de(&reponse.model));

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

            // Même appel, vu par le portillon : sa fenêtre compte ce qu'Albert
            // a réellement lu, pas la prédiction faite au départ et le tour
            // suivant de cette conversation s'en déduira.
            self.sluicer
                .confirmer(place, usage.prompt_tokens, usage.completion_tokens);

            // L'empreinte vient d'Albert et n'est pas recalculée ici. Elle
            // manque sur certains appels, d'où le cumul à part.
            if let Some(carbon) = &usage.carbon {
                if let (Some(kwh), Some(kgco2)) = (
                    valeur_carbone(carbon, "kWh"),
                    valeur_carbone(carbon, "kgCO2eq"),
                ) {
                    self.metriques.enregistrer_empreinte(kwh, kgco2);
                }
            }
        }

        journaliser_cout(modele_demande, reponse, duree, fenetre);
    }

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

/// Lit une grandeur de `usage.carbon`, en kWh ou en kgCO2eq.
///
/// Albert la rend en fourchette (`{"min":...,"max":...}`) sur `/v1/chat/completions`
/// et en nombre simple sur `/v1/me/usage`. Les deux formes sont acceptées, et
/// le majorant retenu : annoncer moins que le pire cas rendrait mal service.
fn valeur_carbone(carbon: &serde_json::Value, cle: &str) -> Option<f64> {
    let grandeur = carbon.get(cle)?;
    grandeur
        .get("max")
        .and_then(serde_json::Value::as_f64)
        .or_else(|| grandeur.as_f64())
}
