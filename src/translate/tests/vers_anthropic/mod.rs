//! Sens OpenAI vers Anthropic : traduction de la réponse sortante.

mod blocs;
mod outils;

use crate::models::openai as oai;

/// Construit une réponse OpenAI minimale pour tester le sens retour.
fn reponse_openai(message: oai::Message, finish: &str) -> oai::ChatCompletionResponse {
    oai::ChatCompletionResponse {
        id: "resp-1".to_string(),
        object: "chat.completion".to_string(),
        created: 1234567890,
        model: "albert-large".to_string(),
        choices: vec![oai::Choice {
            index: 0,
            message,
            finish_reason: Some(finish.to_string()),
            logprobs: None,
        }],
        usage: Some(oai::Usage {
            prompt_tokens: 12,
            completion_tokens: 8,
            total_tokens: 20,
            cost: None,
            carbon: None,
            impacts: None,
            requests: None,
            prompt_tokens_details: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    }
}
