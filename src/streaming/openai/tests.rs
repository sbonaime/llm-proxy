//! Tests de la conversion d'une réponse OpenAI complète en flux SSE.

use super::*;

use crate::models::openai::{
    ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent, ToolCall, Usage,
};

#[test]
fn test_convert_simple_text_response() {
    let response = ChatCompletionResponse {
        id: "test-123".to_string(),
        object: "chat.completion".to_string(),
        created: 1234567890,
        model: "test-model".to_string(),
        choices: vec![Choice {
            index: 0,
            message: Message {
                role: "assistant".to_string(),
                content: Some(MessageContent::Text("Hello!".to_string())),
                tool_calls: None,
                tool_call_id: None,
                name: None,
                reasoning: None,
                reasoning_content: None,
            },
            finish_reason: Some("stop".to_string()),
            logprobs: None,
        }],
        usage: Some(Usage {
            prompt_tokens: 10,
            completion_tokens: 5,
            total_tokens: 15,
            cost: None,
            carbon: None,
            impacts: None,
            requests: None,
            prompt_tokens_details: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    };

    let sse = convert_to_sse(response).unwrap();

    // Vérifier la présence des éléments clés
    assert!(sse.contains("data: "));
    assert!(sse.contains("\"object\":\"chat.completion.chunk\""));
    assert!(sse.contains("\"role\":\"assistant\""));
    assert!(sse.contains("Hello!"));
    assert!(sse.contains("\"finish_reason\":\"stop\""));
    assert!(sse.ends_with("data: [DONE]\n\n"));

    // Vérifier qu'il y a bien 3 chunks + [DONE] (4 "data:" au total)
    assert_eq!(sse.matches("data: ").count(), 4);
}

/// Construit une réponse d'un seul message, pour les tests de raisonnement.
fn reponse_avec(message: Message) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: "test-raisonnement".to_string(),
        object: "chat.completion".to_string(),
        created: 1234567890,
        model: "openweight-code".to_string(),
        choices: vec![Choice {
            index: 0,
            message,
            finish_reason: Some("stop".to_string()),
            logprobs: None,
        }],
        usage: None,
        system_fingerprint: None,
        service_tier: None,
    }
}

#[test]
fn le_raisonnement_est_emis_dans_son_propre_chunk_avant_le_contenu() {
    let response = reponse_avec(Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: Some("Deux plus deux font quatre.".to_string()),
        reasoning_content: None,
    });

    let sse = convert_to_sse(response).unwrap();

    assert!(sse.contains("\"reasoning\":\"Deux plus deux font quatre.\""));
    // Rôle, raisonnement, contenu, chunk final, puis [DONE].
    assert_eq!(sse.matches("data: ").count(), 5);

    let position_raisonnement = sse.find("Deux plus deux").expect("raisonnement attendu");
    let position_contenu = sse.find("\"content\":\"4\"").expect("contenu attendu");
    assert!(position_raisonnement < position_contenu);
}

/// Le nom du champ reçu est conservé : un client qui ne lit que
/// `reasoning_content` le retrouve sous ce nom et rien n'est émis en double.
#[test]
fn le_nom_du_champ_de_raisonnement_est_conserve() {
    let response = reponse_avec(Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: Some("Deux plus deux font quatre.".to_string()),
    });

    let sse = convert_to_sse(response).unwrap();

    assert!(sse.contains("\"reasoning_content\":\"Deux plus deux font quatre.\""));
    assert!(!sse.contains("\"reasoning\":\""));
}

/// Flux désactivé (`STREAM_ENABLED=false`) : les logprobs de la réponse
/// complète doivent tout de même atteindre le client.
#[test]
fn les_logprobs_de_la_reponse_partent_dans_le_dernier_chunk() {
    let mut response = reponse_avec(Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    });
    response.choices[0].logprobs =
        Some(serde_json::json!({"content": [{"token": "4", "logprob": -0.5}]}));

    let sse = convert_to_sse(response).unwrap();

    assert_eq!(sse.matches("\"logprobs\"").count(), 1);
    let position_logprobs = sse.find("\"logprobs\"").expect("logprobs attendus");
    let position_arret = sse.find("\"finish_reason\":\"stop\"").expect("chunk final");
    let debut_final = sse[..position_arret]
        .rfind("data: ")
        .expect("début du chunk");
    assert!(position_logprobs > debut_final);
}

#[test]
fn sans_raisonnement_le_flux_est_inchange() {
    let response = reponse_avec(Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    });

    let sse = convert_to_sse(response).unwrap();

    assert!(!sse.contains("reasoning"));
    assert_eq!(sse.matches("data: ").count(), 4);
}

#[test]
fn test_convert_tool_calls_response() {
    let response = ChatCompletionResponse {
        id: "test-456".to_string(),
        object: "chat.completion".to_string(),
        created: 1234567890,
        model: "test-model".to_string(),
        choices: vec![Choice {
            index: 0,
            message: Message {
                role: "assistant".to_string(),
                content: None,
                tool_calls: Some(vec![ToolCall {
                    id: "call_123".to_string(),
                    tool_type: "function".to_string(),
                    function: FunctionCall {
                        name: "get_weather".to_string(),
                        arguments: r#"{"city":"Paris"}"#.to_string(),
                    },
                }]),
                tool_call_id: None,
                name: None,
                reasoning: None,
                reasoning_content: None,
            },
            finish_reason: Some("tool_calls".to_string()),
            logprobs: None,
        }],
        usage: Some(Usage {
            prompt_tokens: 20,
            completion_tokens: 10,
            total_tokens: 30,
            cost: None,
            carbon: None,
            impacts: None,
            requests: None,
            prompt_tokens_details: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    };

    let sse = convert_to_sse(response).unwrap();

    // Vérifier la présence des tool_calls
    assert!(sse.contains("\"tool_calls\""));
    assert!(sse.contains("\"name\":\"get_weather\""));
    assert!(sse.contains("\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\""));
    assert!(sse.contains("\"finish_reason\":\"tool_calls\""));
    assert!(sse.ends_with("data: [DONE]\n\n"));
}
