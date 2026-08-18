//! # Traduction entre protocoles clients et OpenAI
//!
//! Ce module convertit une requête Anthropic (`/v1/messages`) en requête
//! OpenAI (`/v1/chat/completions`), et reconvertit la réponse OpenAI en
//! réponse Anthropic. Entre les deux, le backend Albert et le pipeline de
//! correction des tool calls travaillent uniquement sur les types OpenAI :
//! cette couche de traduction leur évite d'avoir à connaître le format
//! Anthropic.
//!
//! Les deux points délicats de la conversion :
//! - un message `user` Anthropic contenant des blocs `tool_result` produit
//!   plusieurs messages OpenAI de rôle `tool` (un par résultat), placés avant
//!   l'éventuel texte utilisateur restant ;
//! - l'entrée d'un outil est un objet JSON côté Anthropic mais une chaîne
//!   JSON côté OpenAI : il faut sérialiser à l'aller, désérialiser au retour.
//!
//! Le module est découpé par sens de traduction :
//! - [`vers_openai`] : requête entrante Anthropic -> OpenAI ;
//! - [`vers_anthropic`] : réponse sortante OpenAI -> Anthropic ;
//! - [`extraction`] : utilitaires d'extraction de texte partagés.
//!
//! [`responses`] fait le même travail pour l'API Responses d'OpenAI, dans les
//! deux sens et dans un seul fichier : la conversion y est bien plus directe,
//! les deux formats venant du même éditeur.

//! ## Pertes de traduction
//!
//! Les deux formats ne se recouvrent pas exactement : à chaque passage, le
//! proxy renonce à transmettre ce qui n'a pas d'équivalent. Ces renoncements
//! sont assumés mais étaient jusqu'ici muets, y compris en `RUST_LOG=trace`.
//! Chaque sens rend donc la liste de ce qu'il a laissé de côté, sous forme
//! d'étiquettes statiques que la page d'état agrège.

mod extraction;
pub mod responses;
mod vers_anthropic;
mod vers_openai;

pub use vers_anthropic::openai_to_anthropic;
pub use vers_openai::anthropic_to_openai;

/// Ajoute une étiquette de perte si elle n'y figure pas déjà.
///
/// Une perte est comptée une fois par traduction, pas une fois par occurrence :
/// ce qui se suit est la proportion de requêtes concernées, pas le volume.
pub(crate) fn noter(pertes: &mut Vec<&'static str>, etiquette: &'static str) {
    if !pertes.contains(&etiquette) {
        pertes.push(etiquette);
    }
}

#[cfg(test)]
mod tests;
