//! # Module retry — résilience face aux 429 d'Albert
//!
//! Ce module centralise toute la logique de gestion des erreurs `429 Too
//! Many Requests` retournées par l'API Albert : classification, mémoire
//! courte, cooldown long terme, et exécution HTTP avec retries.
//!
//! ## Découpage en sous-modules
//!
//! - [`classify`] : types et fonction `classify_429` qui décident, pour un
//!   429 donné, s'il faut réessayer ou abandonner. Logique pure, sans I/O.
//! - [`throttle`] : `ThrottleState`, état partagé qui mémorise les 429 et
//!   abandons récents pour adapter le comportement (backoff initial, cooldown
//!   du backend). Helpers temps également ici (minuit UTC, formatage humain).
//! - [`execute`] : `execute_with_retry`, la boucle asynchrone qui combine
//!   classification et état partagé pour exécuter une requête HTTP en gérant
//!   tous les cas de 429.
//!
//! ## Pourquoi ce module et pas un client générique ?
//!
//! Le proxy connaît la sémantique des messages 429 d'Albert (RPM/TPM/RPD/TPD
//! parsés depuis le champ `detail`). Centraliser le retry ici plutôt que dans
//! le client OpenAI évite que la couche cliente refasse un retry par-dessus
//! sans cette connaissance contextuelle.

mod classify;
mod execute;
mod throttle;

pub use classify::{
    classify_429, extract_detail, LimitKind, Resource, RetryDecision, BACKOFF_SECONDS,
    MAX_RETRIES, MAX_RETRY_AFTER_SECONDS,
};
pub use execute::execute_with_retry;
pub use throttle::ThrottleState;
