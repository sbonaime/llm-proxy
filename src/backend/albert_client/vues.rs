//! Ce que la page d'état et le régulateur lisent du backend.
//!
//! Des accesseurs, rien de plus : la logique vit dans les autres modules.

use super::fenetres_contexte::ModeleDeclare;
use super::AlbertBackend;
use crate::metriques::Metriques;
use crate::sluicer::{GardeAttente, Reservation};
use std::time::Duration;

impl AlbertBackend {
    /// Relève les plafonds du compte en tâche de fond.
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

    /// Seuil d'occupation du lissage, en pourcentage. Zéro, il est coupé.
    pub fn spreader_lissage(&self) -> u8 {
        self.config.spreader_lissage
    }

    /// Vrai si `SPREADER_MESSAGE` demande d'annoncer la retenue au client.
    pub fn spreader_message(&self) -> bool {
        self.config.spreader_message
    }

    /// Inscrit une retenue au registre du sluicer, pour la page d'état. Sous
    /// le nom de la fenêtre, pas sous celui que le client a écrit : la page
    /// rapproche les deux par ce nom.
    pub fn retenir_spreader(
        &self,
        place: &Reservation,
        cause: &'static str,
        prevue: Duration,
    ) -> GardeAttente {
        self.sluicer.retenir_spreader(place.modele(), cause, prevue)
    }

    /// L'état du portillon, pour la page d'état.
    pub fn instantane_sluicer(&self) -> crate::sluicer::InstantaneSluicer {
        self.sluicer.instantane()
    }

    /// Les compteurs de retenue, pour `etat.json`.
    pub(crate) fn compteurs_retenues(&self) -> crate::sluicer::CompteursRetenues {
        self.sluicer.compteurs_retenues()
    }

    /// Reprend les compteurs de retenue lus au démarrage.
    pub(crate) fn reprendre_retenues(&self, lu: crate::sluicer::CompteursRetenues) {
        self.sluicer.reprendre_retenues(lu);
    }

    /// Les attentes d'un modèle, pour `GET /proxy/attente`. `None` si Albert ne
    /// connaît pas ce modèle.
    pub fn attente_modele(&self, modele: &str) -> Option<crate::sluicer::VueAttenteModele> {
        let canonique = self.fenetres.nom_canonique(modele)?;
        Some(self.sluicer.attente_modele(&canonique, modele))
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

    /// Les dernières pannes d'Albert, pour la page d'état et `etat.json`.
    pub fn incidents(&self) -> Vec<crate::backend::sante::Incident> {
        self.sante.incidents()
    }

    /// Repose les pannes lues au démarrage.
    pub(crate) fn reprendre_incidents(&self, lus: Vec<crate::backend::sante::Incident>) {
        self.sante.reprendre_incidents(lus);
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

    /// Plafond du `max_tokens` transmis à Albert, en jetons.
    pub fn max_tokens_plafond(&self) -> u32 {
        self.config.max_tokens_plafond
    }

    /// Vrai si les cumuls survivent au redémarrage, dans `etat.json`.
    pub fn etat_persistant(&self) -> bool {
        self.config.etat_persistant
    }

    /// Vrai si les `tool_calls` vides sont retirés avant l'envoi.
    pub fn retrait_tool_calls_vides(&self) -> bool {
        self.config.retrait_tool_calls_vides
    }

    /// Vrai si les appels d'outil écrits dans le texte sont convertis.
    pub fn correction_appels_texte(&self) -> bool {
        self.config.correction_appels_texte
    }

    /// La fenêtre de la minute, pour `fenetre.json`.
    pub(crate) fn exporter_fenetres(&self) -> Vec<crate::sluicer::FenetreExportee> {
        self.sluicer.exporter_fenetres()
    }

    /// Repose la fenêtre lue au démarrage : jetons repris et modèles concernés.
    pub(crate) fn reprendre_fenetres(
        &self,
        lues: Vec<crate::sluicer::FenetreExportee>,
        ecrit_depuis: std::time::Duration,
    ) -> (u64, usize) {
        self.sluicer.reprendre_fenetres(lues, ecrit_depuis)
    }
}
