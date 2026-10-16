//! Tests de l'intercepteur, un module par format d'appel d'outil mal formé.
//!
//! - [`xml`] : les deux variantes XML, avec et sans balise englobante ;
//! - [`crochets`] : le format `[TOOL_CALLS]nom{...}` ;
//! - [`dsml`] : le format DSML de DeepSeek.

mod crochets;
mod dsml;
mod xml;

use super::*;
use crate::models::openai::{Choice, Message, MessageContent};

fn create_malformed_response(content: &str) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: "chatcmpl-test".to_string(),
        object: "chat.completion".to_string(),
        created: 1234567890,
        model: "openweight-code".to_string(),
        choices: vec![Choice {
            index: 0,
            message: Message {
                role: "assistant".to_string(),
                content: Some(MessageContent::Text(content.to_string())),
                tool_calls: None,
                tool_call_id: None,
                name: None,
                reasoning: None,
                reasoning_content: None,
            },
            finish_reason: Some("stop".to_string()),
            logprobs: None,
        }],
        usage: None,
        system_fingerprint: None,
        service_tier: None,
    }
}
