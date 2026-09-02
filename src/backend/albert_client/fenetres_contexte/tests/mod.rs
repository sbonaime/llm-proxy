//! Tests de la table des fenêtres de contexte, un fichier par thème.

mod chargement;
mod journal;
mod noms;
mod planchers;
mod refus;

use super::*;

/// Un refus dont la sortie demandée est trop petite pour l'expliquer.
fn refus_minime(citee: u32) -> Refus {
    Refus {
        citee,
        max_tokens: Some(1),
        entree: None,
    }
}
