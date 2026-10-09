//! Le chargement de la table des fenêtres de contexte.
//!
//! Préchargée au démarrage, puis relue en tâche de fond : chaque minute tant
//! qu'elle est vide, chaque heure ensuite.

use super::fenetres_contexte;
use super::AlbertBackend;

impl AlbertBackend {
    /// Précharge la table depuis `/v1/models`, puis la relit en tâche de fond.
    ///
    /// N'échoue jamais : un Albert injoignable au démarrage est retenté.
    pub async fn warm_context_lengths(&self) {
        if self.fenetres.reclamer_chargement() {
            self.charger_fenetres().await;
        }
        if !self.fenetres.chargee() {
            tracing::warn!(
                "Fenêtres de contexte indisponibles au démarrage, reprise toutes les {} s.",
                fenetres_contexte::DELAI_ENTRE_TENTATIVES.as_secs()
            );
        }

        // Sans cette boucle la liste n'est relue que sur trafic : un modèle
        // peut disparaître d'Albert sans laisser de trace.
        let backend = self.clone();
        tokio::spawn(async move {
            loop {
                let pause = if backend.fenetres.chargee() {
                    fenetres_contexte::RELECTURE_DE_FOND
                } else {
                    fenetres_contexte::DELAI_ENTRE_TENTATIVES
                };
                tokio::time::sleep(pause).await;
                if backend.fenetres.reclamer_chargement() {
                    backend.charger_fenetres().await;
                }
            }
        });
    }

    /// Interroge `/v1/models` et remplace la table des fenêtres.
    ///
    /// N'échoue jamais : un appel manqué laisse la table en l'état.
    async fn charger_fenetres(&self) {
        match self.list_models().await {
            Ok(modeles) => {
                // Avant `remplir`, qui consomme la liste : le portillon a
                // besoin de tous les modèles, y compris ceux sans fenêtre, qui
                // occupent leur rang dans les quotas du compte.
                self.sluicer
                    .declarer_modeles(fenetres_contexte::noms_par_creation(&modeles));
                self.efforts.oublier(&self.fenetres.remplir(modeles));
            }
            Err(e) => tracing::warn!("Impossible de charger les fenêtres de contexte : {:#}", e),
        }
    }

    /// Aligne la table sur la fenêtre qu'un refus vient de citer.
    ///
    /// Appelé sur toute erreur : c'est la lecture du message qui trie.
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

    /// Recharge la table en tâche de fond, si les conditions sont réunies.
    ///
    /// Détaché : attendre `/v1/models` ici retarderait le client pour une
    /// information qui ne sert qu'au journal.
    pub(super) fn relancer_chargement_fenetres(&self) {
        if !self.fenetres.reclamer_chargement() {
            return;
        }
        let backend = self.clone();
        tokio::spawn(async move {
            backend.charger_fenetres().await;
        });
    }
}
