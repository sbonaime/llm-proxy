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
//!   résilience 429 qu'ils partagent ;
//! - [`effort`] : `reasoning_effort` ramené à une valeur que le modèle admet.
//!
//! Le débit vers Albert, lui, est réglé par [`crate::sluicer`] : plafonds,
//! fenêtre glissante et attente avant l'envoi.

mod cache;
mod charge;
mod chargement;
mod context_log;
mod effort;
mod envoi;
mod fenetres_contexte;
mod message_sanitize;
mod preparation;
mod routes;
mod vues;

pub(crate) use charge::{DemandeCharge, VueCharge};
/// Re-export : `instantane_fenetres` rend ce type, les appelants doivent
/// pouvoir le nommer.
pub(crate) use fenetres_contexte::{nom_affiche, ModeleDeclare};

use crate::backend::retry::ThrottleState;
use crate::config::Config;
use crate::metriques::modeles::AppelAlbert;
use crate::metriques::Metriques;
use crate::models::openai::ChatCompletionResponse;
use crate::sluicer::{Reservation, Sluicer};
use anyhow::{Context, Result};
use context_log::{caracteres_produits, journaliser_cout};
use fenetres_contexte::TableFenetres;
use reqwest::Client;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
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
    pub(crate) config: Config,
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
    /// Couleur de chaque modèle selon `/health/models`, pour la page d'état.
    charge: charge::ChargeAlbert,
    /// Dossier du cache des embeddings et du rerank, posé au démarrage s'il y a un `.env`.
    cache: Arc<OnceLock<PathBuf>>,
    /// Valeurs de `reasoning_effort` admises par modèle, apprises des refus.
    efforts: effort::EffortsAdmis,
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
            charge: charge::ChargeAlbert::default(),
            cache: Arc::default(),
            efforts: effort::EffortsAdmis::default(),
        })
    }

    /// Compte les réponses portant des appels d'outils, sous le nom canonique.
    ///
    /// Appelée après le pipeline de correction et non depuis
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

    /// Compte un flux interrompu en cours de réponse, sous le nom canonique.
    pub fn compter_flux_coupe(&self, modele_demande: &str, place: &Reservation) {
        let nom = self.fenetres.nom_canonique(modele_demande);
        self.metriques
            .enregistrer_flux_coupe(nom.as_deref().unwrap_or(modele_demande));
        // Albert facture le flux coupé : la fenêtre le compte aussi.
        self.sluicer.compter_flux_coupe(place);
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
    ///
    /// `jetons_factures` : le compte d'entrée d'Albert quand il diffère de
    /// celui de l'usage, en flux. Le régulateur et les compteurs le prennent.
    pub fn journaliser(
        &self,
        modele_demande: &str,
        client: &str,
        reponse: &ChatCompletionResponse,
        duree: Duration,
        place: &Reservation,
        jetons_factures: Option<u32>,
    ) {
        // Inconditionnel : c'est `reclamer_chargement` qui juge, sur l'âge de
        // la table et la cadence des tentatives.
        self.relancer_chargement_fenetres();

        // L'attente de quota n'est pas du temps de génération.
        // ponytail: les reprises après un 429 restent comptées dans la durée.
        let attente = place.attente();
        let generation = duree.saturating_sub(attente);

        // Compté sous le nom stable du modèle : deux clients qui le visent
        // par deux alias alimentent une seule ligne. Table pas encore
        // chargée, on garde le nom demandé.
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
            // Ce qu'Albert facture ; le contexte, lui, se lit sur l'usage.
            let factures = jetons_factures.unwrap_or(usage.prompt_tokens);
            self.metriques.enregistrer_appel(AppelAlbert {
                modele: nom_compte,
                client,
                jetons_entree: factures,
                jetons_sortie: usage.completion_tokens,
                duree: generation,
                occupation_contexte_pct: occupation_contexte(usage.prompt_tokens, fenetre),
                caracteres_sortie: caracteres_produits(reponse),
            });

            // Même appel, vu par le portillon : sa fenêtre compte ce qu'Albert
            // a lu et non la prédiction. Le tour suivant s'en déduit.
            crate::sluicer::signaler_premier_cache(
                place.modele(),
                usage.prompt_tokens,
                usage.jetons_caches(),
            );
            self.sluicer.confirmer(
                place,
                factures,
                usage.completion_tokens,
                usage.jetons_caches(),
            );

            // L'empreinte vient d'Albert et n'est pas recalculée ici. Elle
            // manque sur certains appels, d'où le cumul à part.
            if let Some(empreinte) = usage.impacts.as_ref().or(usage.carbon.as_ref()) {
                if let (Some(kwh), Some(kgco2)) = (
                    valeur_carbone(empreinte, "kWh"),
                    valeur_carbone(empreinte, "kgCO2eq"),
                ) {
                    self.metriques.enregistrer_empreinte(kwh, kgco2);
                }
            }
        }

        journaliser_cout(modele_demande, reponse, generation, attente, fenetre);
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

/// Lit une grandeur de `usage.impacts` (ou `usage.carbon`), en kWh ou en kgCO2eq.
///
/// Depuis OpenGateLLM 0.9, Albert la rend en nombre simple sous `usage.impacts`.
/// Avant, `usage.carbon` la donnait en fourchette (`{"min":...,"max":...}`).
/// Les deux formes sont acceptées et le majorant retenu : annoncer moins que
/// le pire cas rendrait mal service.
fn valeur_carbone(carbon: &serde_json::Value, cle: &str) -> Option<f64> {
    let grandeur = carbon.get(cle)?;
    grandeur
        .get("max")
        .and_then(serde_json::Value::as_f64)
        .or_else(|| grandeur.as_f64())
}
