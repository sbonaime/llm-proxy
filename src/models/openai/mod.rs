//! # Structures de l'API OpenAI (et donc d'Albert)
//!
//! Décrit la requête et la réponse de `/v1/chat/completions`, le format que le
//! proxy utilise en interne d'un bout à l'autre : le backend, le pipeline
//! d'intercepteurs et la conversion SSE ne connaissent que ces types.
//!
//! Le proxy ne nomme que les champs sur lesquels il agit. Ceux du corps de
//! requête qu'il ignore sont recueillis dans le fourre-tout
//! `ChatCompletionRequest::extra` et transmis à Albert tels quels, faute de
//! quoi ils seraient perdus à la réémission.
//!
//! Plusieurs champs de réponse sont volontairement tolérants (`Option`,
//! `#[serde(default)]`) : Albert renvoie parfois `null` là où la spécification
//! OpenAI attend une valeur, et une désérialisation stricte ferait échouer la
//! requête entière pour un champ dont le proxy n'a pas besoin.

mod reponse;
mod requete;

pub use reponse::*;
pub use requete::*;
