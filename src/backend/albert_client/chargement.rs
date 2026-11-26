//! Le chargement de la table des fenêtres de contexte.
//!
//! Préchargée au démarrage, puis relue en tâche de fond : chaque minute tant
//! qu'elle est vide, chaque heure ensuite.

use std::sync::atomic::{AtomicBool, Ordering};

use super::fenetres_contexte;
use super::AlbertBackend;

/// Le conseil sur le filtre TLS ne sort qu'une fois : le chargement est
/// retenté chaque minute tant qu'Albert reste injoignable.
static FILTRE_TLS_SIGNALE: AtomicBool = AtomicBool::new(false);

/// Vrai si une erreur de connexion vers Albert s'est terminée par un reset.
///
/// C'est la signature d'un équipement réseau qui coupe le ClientHello de
/// rustls alors qu'il laisse passer celui d'OpenSSL (tickets #90 et #101).
/// Un reset pendant la lecture d'une réponse ne compte pas.
fn coupee_a_l_ouverture(e: &anyhow::Error) -> bool {
    let au_connect = e
        .chain()
        .filter_map(|cause| cause.downcast_ref::<reqwest::Error>())
        .any(reqwest::Error::is_connect);
    au_connect
        && e.chain()
            .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
            .any(est_un_reset)
}

/// Vrai si l'erreur, ou une erreur qu'elle enveloppe, est un reset.
///
/// hyper-util enveloppe le reset dans une io::Error `Other` et la chaîne
/// `source()` saute l'erreur enveloppée : `get_ref` y descend.
fn est_un_reset(io: &std::io::Error) -> bool {
    io.kind() == std::io::ErrorKind::ConnectionReset
        || io
            .get_ref()
            .and_then(|interne| interne.downcast_ref::<std::io::Error>())
            .is_some_and(est_un_reset)
}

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
            Err(e) => {
                tracing::warn!("Impossible de charger les fenêtres de contexte : {:#}", e);
                if coupee_a_l_ouverture(&e) && !FILTRE_TLS_SIGNALE.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        "⚠  Connexion à Albert coupée dès l'ouverture. Si curl joint Albert \
                         depuis ce poste, un filtre du réseau refuse sans doute la pile TLS \
                         du proxy (rustls) : changer de réseau ou compiler avec \
                         `cargo build --release --features reqwest/native-tls` (ticket #90)."
                    );
                }
            }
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

#[cfg(test)]
mod tests {
    use super::{coupee_a_l_ouverture, est_un_reset};
    use anyhow::Context;
    use std::io::{Error, ErrorKind};

    /// Même forme que l'erreur de hyper-util : le reset enveloppé dans une
    /// io::Error `Other`.
    fn enveloppee(kind: ErrorKind) -> Error {
        Error::other(Error::from(kind))
    }

    #[test]
    fn reconnait_le_reset_enveloppe() {
        assert!(est_un_reset(&enveloppee(ErrorKind::ConnectionReset)));
    }

    #[test]
    fn ignore_les_autres_erreurs_reseau() {
        assert!(!est_un_reset(&enveloppee(ErrorKind::ConnectionRefused)));
        assert!(!est_un_reset(&enveloppee(ErrorKind::TimedOut)));
    }

    #[test]
    fn ignore_un_reset_hors_connexion() {
        // Sans reqwest::Error de connexion dans la chaîne, par exemple un
        // reset pendant la lecture du corps, le conseil TLS ne sort pas.
        let e = Err::<(), _>(enveloppee(ErrorKind::ConnectionReset))
            .context("Erreur lors de la récupération des modèles Albert")
            .unwrap_err();
        assert!(!coupee_a_l_ouverture(&e));
    }
}
