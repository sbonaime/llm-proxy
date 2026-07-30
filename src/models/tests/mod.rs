//! Tests des types des deux protocoles, répartis par sujet.
//!
//! - [`reponses`] : désérialisation des réponses d'Albert, y compris ses écarts
//!   à la spécification OpenAI, et sérialisation de la réponse corrigée ;
//! - [`flux`] : les morceaux du format SSE (`chat.completion.chunk`) ;
//! - [`requetes`] : le fourre-tout des champs que le proxy ne nomme pas.

mod flux;
mod reponses;
mod requetes;
