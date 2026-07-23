//! # Traduction Anthropic <-> OpenAI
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

mod extraction;
mod vers_anthropic;
mod vers_openai;

pub use vers_anthropic::openai_to_anthropic;
pub use vers_openai::anthropic_to_openai;

#[cfg(test)]
mod tests;
