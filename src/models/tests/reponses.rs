//! Réponses d'Albert : lecture des cas conformes comme des écarts observés.

use crate::models::openai::*;

#[test]
fn test_deserialize_albert_malformed_response() {
    let json_response = r#"{
        "id": "chatcmpl-9886eb55d592c8cb",
        "object": "chat.completion",
        "created": 1770029590,
        "model": "openweight-code",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": "<tool_call>\n<function=write_file>\n<parameter=filename>\ntoto.txt\n</parameter>\n<parameter=content>\ntoto\n</parameter>\n</function>\n</tool_call>",
                "refusal": null,
                "annotations": null,
                "audio": null,
                "function_call": null,
                "tool_calls": [],
                "reasoning": null,
                "reasoning_content": null
            },
            "logprobs": null,
            "finish_reason": "stop",
            "stop_reason": null,
            "token_ids": null
        }],
        "service_tier": null,
        "system_fingerprint": null,
        "usage": {
            "prompt_tokens": 20,
            "completion_tokens": 40,
            "total_tokens": 60,
            "cost": 0.0,
            "carbon": {
                "kWh": {
                    "min": 4.8976485757051357e-05,
                    "max": 0.0001954590457570514
                },
                "kgCO2eq": {
                    "min": 2.8920496544394422e-05,
                    "max": 0.00011541522560807445
                }
            },
            "requests": 1
        },
        "prompt_logprobs": null,
        "prompt_token_ids": null,
        "kv_transfer_params": null
    }"#;

    let response: Result<ChatCompletionResponse, _> = serde_json::from_str(json_response);

    assert!(
        response.is_ok(),
        "La réponse Albert devrait se désérialiser correctement"
    );

    let response = response.unwrap();
    assert_eq!(response.id, "chatcmpl-9886eb55d592c8cb");
    assert_eq!(response.model, "openweight-code");
    assert_eq!(response.choices.len(), 1);

    let message = &response.choices[0].message;
    assert_eq!(message.role, "assistant");
    assert!(message.content.is_some());

    // Vérifier que le contenu est du texte et contient "<tool_call>"
    if let Some(MessageContent::Text(text)) = &message.content {
        assert!(text.contains("<tool_call>"));
    } else {
        panic!("Le contenu devrait être du texte");
    }

    assert_eq!(response.choices[0].finish_reason.as_deref(), Some("stop"));
}

/// Albert 0.9 : `impacts` est relayé sous son nom, jamais sous `carbon`.
#[test]
fn test_usage_impacts_relaye_sous_son_nom() {
    let usage: Usage = serde_json::from_str(
        r#"{"prompt_tokens":66,"completion_tokens":48,"total_tokens":114,
            "impacts":{"kWh":0.000013,"kgCO2eq":0.000001}}"#,
    )
    .expect("usage avec impacts");

    assert!(usage.carbon.is_none());
    assert_eq!(
        usage.impacts.as_ref().unwrap()["kWh"].as_f64(),
        Some(0.000013)
    );

    let rendu = serde_json::to_value(&usage).expect("usage sérialisé");
    assert_eq!(rendu["impacts"]["kWh"].as_f64(), Some(0.000013));
    assert!(rendu.get("carbon").is_none());
}

/// OpenGateLLM 0.8 envoyait les deux clés, `carbon` en fourchette : une réponse
/// qui les porte ensemble doit se lire sans erreur.
#[test]
fn test_usage_au_format_0_8_porte_les_deux_cles() {
    let usage: Usage = serde_json::from_str(
        r#"{"prompt_tokens":20,"completion_tokens":40,"total_tokens":60,
            "carbon":{"kWh":{"min":0.1,"max":0.4},"kgCO2eq":{"min":0.01,"max":0.02}},
            "impacts":{"kWh":0.4,"kgCO2eq":0.02}}"#,
    )
    .expect("usage 0.8 à deux clés");

    assert!(usage.carbon.is_some() && usage.impacts.is_some());
}

#[test]
fn test_serialize_corrected_response() {
    let corrected_response = ChatCompletionResponse {
        id: "chatcmpl-9886eb55d592c8cb".to_string(),
        object: "chat.completion".to_string(),
        created: 1770029590,
        model: "openweight-code".to_string(),
        choices: vec![Choice {
            index: 0,
            message: Message {
                role: "assistant".to_string(),
                content: None,
                tool_calls: Some(vec![ToolCall {
                    id: "call_abc123".to_string(),
                    tool_type: "function".to_string(),
                    function: FunctionCall {
                        name: "write_file".to_string(),
                        arguments: r#"{"filename":"toto.txt","content":"toto"}"#.to_string(),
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
            completion_tokens: 40,
            total_tokens: 60,
            cost: Some(0.0),
            carbon: None,
            impacts: None,
            requests: Some(1),
            prompt_tokens_details: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    };

    let json = serde_json::to_string_pretty(&corrected_response);
    assert!(
        json.is_ok(),
        "La réponse corrigée devrait se sérialiser correctement"
    );

    let json_str = json.unwrap();
    assert!(json_str.contains("tool_calls"));
    assert!(json_str.contains("write_file"));
    assert!(json_str.contains(r#""finish_reason": "tool_calls""#));
}

#[test]
fn test_deserialize_normal_text_response() {
    let json_response = r#"{
        "id": "chatcmpl-test123",
        "object": "chat.completion",
        "created": 1234567890,
        "model": "openweight-code",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": "Ceci est une réponse textuelle normale."
            },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 10,
            "completion_tokens": 20,
            "total_tokens": 30
        }
    }"#;

    let response: Result<ChatCompletionResponse, _> = serde_json::from_str(json_response);
    assert!(response.is_ok());

    let response = response.unwrap();

    // Vérifier que le contenu est du texte
    if let Some(MessageContent::Text(text)) = &response.choices[0].message.content {
        assert_eq!(text, "Ceci est une réponse textuelle normale.");
    } else {
        panic!("Le contenu devrait être du texte");
    }

    assert!(response.choices[0].message.tool_calls.is_none());
}

#[test]
fn test_deserialize_multimodal_content() {
    let json_response = r#"{
        "id": "chatcmpl-test456",
        "object": "chat.completion",
        "created": 1234567890,
        "model": "openweight-code",
        "choices": [{
            "index": 0,
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "text",
                        "text": "Décris cette image"
                    },
                    {
                        "type": "image_url",
                        "image_url": {
                            "url": "https://example.com/image.png"
                        }
                    }
                ]
            },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 10,
            "completion_tokens": 20,
            "total_tokens": 30
        }
    }"#;

    let response: Result<ChatCompletionResponse, _> = serde_json::from_str(json_response);
    assert!(response.is_ok());

    let response = response.unwrap();

    // Vérifier que le contenu est multimodal
    if let Some(MessageContent::Parts(parts)) = &response.choices[0].message.content {
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].part_type, "text");
        assert_eq!(parts[0].text.as_deref(), Some("Décris cette image"));
        assert_eq!(parts[1].part_type, "image_url");
    } else {
        panic!("Le contenu devrait être multimodal");
    }
}

/// Sans `prompt_tokens_details`, ce qu'Albert renvoie aujourd'hui, le cache
/// vaut 0. Avec, au format OpenAI, on lit `cached_tokens`.
#[test]
fn le_cache_se_lit_dans_prompt_tokens_details() {
    let sans: Usage = serde_json::from_str(
        r#"{"prompt_tokens": 20, "completion_tokens": 4, "total_tokens": 24}"#,
    )
    .expect("usage sans détail");
    assert_eq!(sans.jetons_caches(), 0);

    let avec: Usage = serde_json::from_str(
        r#"{"prompt_tokens": 20, "completion_tokens": 4, "total_tokens": 24,
            "prompt_tokens_details": {"cached_tokens": 16, "audio_tokens": 0}}"#,
    )
    .expect("usage avec détail");
    assert_eq!(avec.jetons_caches(), 16);

    // Un détail sans `cached_tokens` ne casse rien.
    let vide: Usage = serde_json::from_str(
        r#"{"prompt_tokens": 20, "completion_tokens": 4, "total_tokens": 24,
            "prompt_tokens_details": {}}"#,
    )
    .expect("usage au détail vide");
    assert_eq!(vide.jetons_caches(), 0);
}
