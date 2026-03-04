#[cfg(test)]
mod tests {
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
        
        assert!(response.is_ok(), "La réponse Albert devrait se désérialiser correctement");
        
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
                requests: Some(1),
            }),
            system_fingerprint: None,
            service_tier: None,
        };

        let json = serde_json::to_string_pretty(&corrected_response);
        assert!(json.is_ok(), "La réponse corrigée devrait se sérialiser correctement");
        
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

    #[test]
    fn test_serialize_chunk_simple() {
        let chunk = ChatCompletionChunk {
            id: "chatcmpl-test123".to_string(),
            object: "chat.completion.chunk".to_string(),
            created: 1234567890,
            model: "openweight-code".to_string(),
            choices: vec![ChunkChoice {
                index: 0,
                delta: Delta {
                    role: Some("assistant".to_string()),
                    content: Some("Hello".to_string()),
                    tool_calls: None,
                },
                finish_reason: None,
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
        };

        let json = serde_json::to_string(&chunk);
        assert!(json.is_ok());
        
        let json_str = json.unwrap();
        assert!(json_str.contains(r#""object":"chat.completion.chunk""#));
        assert!(json_str.contains(r#""role":"assistant""#));
        assert!(json_str.contains(r#""content":"Hello""#));
    }

    #[test]
    fn test_serialize_chunk_with_tool_calls() {
        let chunk = ChatCompletionChunk {
            id: "chatcmpl-test456".to_string(),
            object: "chat.completion.chunk".to_string(),
            created: 1234567890,
            model: "openweight-code".to_string(),
            choices: vec![ChunkChoice {
                index: 0,
                delta: Delta {
                    role: Some("assistant".to_string()),
                    content: None,
                    tool_calls: Some(vec![ToolCallDelta {
                        index: 0,
                        id: Some("call_abc123".to_string()),
                        tool_type: Some("function".to_string()),
                        function: Some(FunctionCallDelta {
                            name: Some("write_file".to_string()),
                            arguments: Some(r#"{"filename":"toto.txt"}"#.to_string()),
                        }),
                    }]),
                },
                finish_reason: Some("tool_calls".to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 20,
                completion_tokens: 40,
                total_tokens: 60,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
        };

        let json = serde_json::to_string(&chunk);
        assert!(json.is_ok());
        
        let json_str = json.unwrap();
        assert!(json_str.contains(r#""object":"chat.completion.chunk""#));
        assert!(json_str.contains(r#""tool_calls""#));
        assert!(json_str.contains(r#""write_file""#));
        assert!(json_str.contains(r#""finish_reason":"tool_calls""#));
    }

    #[test]
    fn test_deserialize_chunk() {
        let json_chunk = r#"{
            "id": "chatcmpl-test789",
            "object": "chat.completion.chunk",
            "created": 1234567890,
            "model": "openweight-code",
            "choices": [{
                "index": 0,
                "delta": {
                    "role": "assistant",
                    "content": "Test content"
                },
                "finish_reason": null
            }]
        }"#;

        let chunk: Result<ChatCompletionChunk, _> = serde_json::from_str(json_chunk);
        assert!(chunk.is_ok());
        
        let chunk = chunk.unwrap();
        assert_eq!(chunk.object, "chat.completion.chunk");
        assert_eq!(chunk.choices[0].delta.role.as_deref(), Some("assistant"));
        assert_eq!(chunk.choices[0].delta.content.as_deref(), Some("Test content"));
        assert!(chunk.choices[0].finish_reason.is_none());
    }
}
