//! # Types des deux protocoles
//!
//! Décrit les corps de requête et de réponse que le proxy manipule, sans
//! aucune logique :
//! - [`openai`] : le format OpenAI, qui est aussi celui d'Albert, et donc la
//!   représentation de travail de tout l'intérieur du proxy ;
//! - [`anthropic`] : le format que parle Claude Code sur `/v1/messages`.
//!
//! Le passage de l'un à l'autre est le rôle de `crate::translate`.

pub mod anthropic;
pub mod openai;

#[cfg(test)]
mod tests;
