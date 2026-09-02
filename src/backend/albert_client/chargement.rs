//! Le chargement de la table des fenêtres de contexte.
//!
//! Préchargée au démarrage, rechargée en tâche de fond si Albert était
//! injoignable : sans cette reprise, la table restait vide jusqu'au
//! redémarrage suivant.

use super::fenetres_contexte;
use super::AlbertBackend;

impl AlbertBackend {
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
