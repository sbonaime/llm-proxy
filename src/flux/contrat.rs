//! Ce que le relais et les trois protocoles se promettent : les événements
//! qui traversent le flux, le contexte d'un échange et l'émetteur que chaque
//! protocole implémente pour les mettre dans sa forme.

use crate::backend::albert_client::AlbertBackend;
use crate::interceptors::traits::InterceptorPipeline;
use crate::models::openai::ChatCompletionResponse;
use crate::sluicer::Reservation;
use std::sync::Arc;
use std::time::Instant;

/// Sous quel nom Albert a renseigné le raisonnement.
///
/// Les deux existent selon le moteur ; relayer celui qui a été reçu évite
/// qu'un client lisant les deux affiche le raisonnement en double.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChampRaisonnement {
    Reasoning,
    ReasoningContent,
}

/// Ce que le flux produit, indépendamment du protocole du client.
pub(crate) enum Evenement<'a> {
    /// Première sortie du flux : l'identité de la réponse est connue.
    Debut {
        id: &'a str,
        modele: &'a str,
        created: u64,
    },
    /// Un morceau de raisonnement, jamais retenu (il ne peut pas porter
    /// d'appel d'outil).
    Raisonnement {
        morceau: &'a str,
        champ: ChampRaisonnement,
    },
    /// Un morceau de texte que le portillon a laissé passer.
    Texte(&'a str),
    /// Rien à dire, mais la connexion doit rester vivante : le spreader retient
    /// la fin de la réponse le temps que la fenêtre de quota rouvre.
    Ping,
    /// Fin normale : la réponse assemblée puis corrigée par le pipeline et le
    /// nombre d'octets de texte déjà partis, pour que l'émetteur n'envoie que
    /// ce qui manque.
    Fin {
        reponse: &'a ChatCompletionResponse,
        texte_emis: usize,
    },
    /// Le flux s'est interrompu en cours de route.
    Erreur(&'a str),
}

/// Traduit les événements du flux dans le protocole du client.
pub(crate) trait Emetteur {
    /// Rend les octets SSE correspondant à un événement (éventuellement aucun).
    fn rendre(&mut self, evenement: Evenement<'_>) -> Vec<u8>;

    /// Logprobs des jetons du prochain morceau rendu. Seul le protocole OpenAI
    /// en porte : les autres émetteurs gardent ce défaut.
    fn joindre_logprobs(&mut self, _entrees: Vec<serde_json::Value>) {}
}

/// Ce dont la clôture du flux a besoin pour faire ce que le chemin non streamé
/// fait déjà : corriger les appels d'outils, journaliser, compter.
pub(crate) struct Contexte {
    pub backend: AlbertBackend,
    pub pipeline: Arc<InterceptorPipeline>,
    /// Modèle tel que le client l'a demandé, pour la ligne de journal.
    pub modele_demande: String,
    /// Outils déclarés par la requête : un appel écrit en texte doit en viser un.
    pub outils: Vec<String>,
    /// Client à l'origine de la requête, pour les compteurs par client.
    pub client: String,
    /// Instant d'envoi de la requête, pour mesurer la durée totale.
    pub debut: Instant,
    /// Place tenue dans la fenêtre de quota, à confirmer avec le compte réel
    /// à la clôture. Un flux abandonné avant sa fin laisse l'estimation.
    pub place: Reservation,
}
