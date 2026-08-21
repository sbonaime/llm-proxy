//! # Structures de l'API OpenAI (et donc d'Albert)
//!
//! Le format que le proxy utilise en interne d'un bout à l'autre : backend,
//! correcteurs et conversion SSE ne connaissent que ces types.
//!
//! Seuls les champs sur lesquels le proxy agit sont nommés, les autres
//! transitent par `ChatCompletionRequest::extra` pour ne pas être perdus à la
//! réémission.

mod reponse;
mod requete;

pub use reponse::*;
pub use requete::*;
