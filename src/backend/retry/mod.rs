//! # Résilience face aux 429 et aux pannes d'Albert
//!
//! - [`classify`] : décide, pour un 429 donné, s'il faut réessayer ou
//!   abandonner et à quel rythme reprendre une panne (502, 503). Logique
//!   pure, sans I/O.
//! - [`throttle`] : ce que le proxy retient de chaque modèle, 429 et abandons
//!   récents, pour adapter backoff et cooldown.
//! - [`execute`] : la boucle d'envoi qui combine les deux.
//!
//! Le retry vit ici plutôt que dans un client HTTP générique parce qu'il lit
//! la sémantique des messages d'Albert (RPM, TPM, RPD, TPD dans le champ
//! `detail`), qu'une couche générique ignorerait.

mod classify;
mod execute;
mod throttle;

/// La page d'état s'en sert comme référence quand aucune reprise n'a encore eu
/// lieu : une valeur de configuration, pas une estimation inventée.
pub use classify::BACKOFF_SECONDS;
pub use execute::{execute_simple, execute_with_retry, EnTetes, SuiviModele};
pub use throttle::{InstantaneThrottle, ThrottleState};
