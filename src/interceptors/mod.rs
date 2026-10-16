//! # Pipeline de correction des réponses
//!
//! Les intercepteurs corrigent la réponse d'Albert avant qu'elle ne reparte
//! vers le client. Chacun est un maillon indépendant ; l'ordre du pipeline,
//! assemblé dans `demarrage.rs`, n'est pas indifférent :
//!
//! 1. [`tool_call_fixer`] : reconstruit en JSON OpenAI les appels d'outils
//!    qu'un modèle a écrits en XML, derrière un jeton `[TOOL_CALLS]` ou en DSML ;
//! 2. [`tool_call_sanitizer`] : filtre les `tool_calls` natifs d'Albert dont le
//!    `function.name` est corrompu ;
//! 3. [`tool_call_args_repair`] : répare les `arguments` qui ne sont pas du
//!    JSON valide, y compris ceux qu'Albert a produits lui-même.
//!
//! Le contrat commun et l'enchaînement vivent dans [`traits`].

pub mod tool_call_args_repair;
pub mod tool_call_fixer;
pub mod tool_call_sanitizer;
pub mod traits;
