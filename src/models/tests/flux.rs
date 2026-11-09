//! Morceaux du flux SSE au format OpenAI.

use crate::models::openai::*;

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
                reasoning: None,
                reasoning_content: None,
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
            cost: None,
            carbon: None,
            impacts: None,
            requests: None,
            prompt_tokens_details: None,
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
    assert_eq!(
        chunk.choices[0].delta.content.as_deref(),
        Some("Test content")
    );
    assert!(chunk.choices[0].finish_reason.is_none());
}
