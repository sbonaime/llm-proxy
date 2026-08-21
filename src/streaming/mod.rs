//! # Conversion d'une réponse complète en flux SSE
//!
//! Chemin de repli, emprunté quand `STREAM_ENABLED=false` ou quand Albert
//! répond d'un bloc à une requête streamée : la réponse entière est découpée
//! après coup en événements SSE, dans le protocole du client.
//!
//! - [`openai`] : chunks `chat.completion.chunk`, un par delta ;
//! - [`anthropic`] : événements nommés (`message_start`, `content_block_delta`,
//!   `message_stop`), attendus par Claude Code.
//!
//! Le relais au fil de l'eau, lui, vit dans [`crate::flux`] : il n'attend pas
//! la réponse complète et reste le chemin normal.

pub mod anthropic;
pub mod openai;
