//! Tests de la traduction, un module par sens.
//!
//! - [`vers_openai`] : requête Anthropic entrante vers le format OpenAI ;
//! - [`vers_anthropic`] : réponse OpenAI sortante vers le format Anthropic.

mod vers_anthropic;
mod vers_openai;

use crate::models::anthropic as ant;

/// Construit une requête Anthropic à partir de son JSON.
pub(super) fn requete_anthropic(json_str: &str) -> ant::MessagesRequest {
    serde_json::from_str(json_str).expect("JSON de requête Anthropic valide")
}
