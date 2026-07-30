//! # Backends : les appels sortants du proxy
//!
//! Regroupe les deux destinations possibles d'une requête et la couche qui
//! encaisse les refus d'Albert :
//! - [`albert_client`] : l'API Albert (Étalab), destination par défaut ;
//! - [`anthropic_client`] : l'API Anthropic réelle, quand le passthrough est
//!   activé et que le modèle demandé est un modèle Claude ;
//! - [`retry`] : classification des 429 d'Albert, backoff et cooldown.
//!
//! Ce module ne contient lui-même que [`StatusHint`], le marqueur par lequel
//! un backend fait remonter à la couche HTTP le statut à renvoyer au client.

pub mod albert_client;
pub mod anthropic_client;
pub mod retry;

/// Statut HTTP à renvoyer au client, attaché à une erreur du backend.
///
/// Les fonctions du backend renvoient `anyhow::Error` : sans ce marqueur, la
/// couche HTTP ne pourrait pas distinguer un 429 (quota) d'une panne réseau et
/// renverrait 500 par défaut, empêchant le client d'appliquer son backoff. On
/// l'attache via `anyhow::Error::context` : la couche HTTP le récupère ensuite
/// par `downcast_ref` pour propager le vrai statut, avec l'en-tête `Retry-After`
/// quand il est connu.
#[derive(Debug, Clone)]
pub struct StatusHint {
    /// Code de statut HTTP à renvoyer (par ex. 429, 503).
    pub code: u16,
    /// Valeur de l'en-tête `Retry-After` à relayer, si elle est connue.
    pub retry_after: Option<String>,
}

impl StatusHint {
    /// Crée un indice de statut sans `Retry-After`.
    pub fn new(code: u16) -> Self {
        Self {
            code,
            retry_after: None,
        }
    }

    /// Crée un indice de statut avec un `Retry-After` optionnel.
    pub fn with_retry_after(code: u16, retry_after: Option<String>) -> Self {
        Self { code, retry_after }
    }
}

impl std::fmt::Display for StatusHint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "statut HTTP {}", self.code)
    }
}

impl std::error::Error for StatusHint {}
