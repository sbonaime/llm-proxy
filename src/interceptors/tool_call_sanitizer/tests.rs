//! Tests du filtrage des `tool_calls` natifs corrompus.

use super::*;
use crate::models::openai::{
    ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent, ToolCall,
};

fn make_tool_call(id: &str, name: &str) -> ToolCall {
    ToolCall {
        id: id.to_string(),
        tool_type: "function".to_string(),
        function: FunctionCall {
            name: name.to_string(),
            arguments: "{}".to_string(),
        },
    }
}

fn make_response(
    tool_calls: Option<Vec<ToolCall>>,
    content: Option<&str>,
) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: "chatcmpl-test".to_string(),
        object: "chat.completion".to_string(),
        created: 0,
        model: "openweight-code".to_string(),
        choices: vec![Choice {
            index: 0,
            message: Message {
                role: "assistant".to_string(),
                content: content.map(|t| MessageContent::Text(t.to_string())),
                tool_calls,
                tool_call_id: None,
                name: None,
                reasoning: None,
                reasoning_content: None,
            },
            finish_reason: Some("tool_calls".to_string()),
            logprobs: None,
        }],
        usage: None,
        system_fingerprint: None,
        service_tier: None,
    }
}

#[test]
fn valid_tool_call_passes_through() {
    let response = make_response(Some(vec![make_tool_call("call_abc", "write")]), None);
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    let tcs = result.choices[0].message.tool_calls.as_ref().unwrap();
    assert_eq!(tcs.len(), 1);
    assert_eq!(tcs[0].function.name, "write");
}

#[test]
fn empty_name_is_filtered() {
    let response = make_response(Some(vec![make_tool_call("c1", "")]), Some("texte"));
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    // Tous filtrés ; content était présent, donc on ne le remplace pas.
    assert!(result.choices[0].message.tool_calls.is_none());
    assert!(result.choices[0].message.content.is_some());
}

#[test]
fn name_with_xml_fragment_is_filtered() {
    let bad_name = "`\n\nThe module extracts function names and parameters from XML structures like:\n<function=write_file";
    let response = make_response(Some(vec![make_tool_call("c1", bad_name)]), None);
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    assert!(result.choices[0].message.tool_calls.is_none());
    // Tous filtrés et content était null : message informatif + stop.
    match &result.choices[0].message.content {
        Some(MessageContent::Text(t)) => assert!(t.contains("filtrée")),
        _ => panic!("content textuel attendu"),
    }
    assert_eq!(result.choices[0].finish_reason.as_deref(), Some("stop"));
}

/// Une réponse coupée par `max_tokens` le reste, même sans appel valide : le
/// client ne doit pas la croire complète.
#[test]
fn une_reponse_tronquee_garde_son_motif_de_fin() {
    let mut response = make_response(Some(vec![make_tool_call("c1", "")]), Some("texte"));
    response.choices[0].finish_reason = Some("length".to_string());
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    assert_eq!(result.choices[0].finish_reason.as_deref(), Some("length"));
}

#[test]
fn name_with_newline_is_filtered() {
    let response = make_response(
        Some(vec![make_tool_call("c1", "valid_part\ngarbage")]),
        None,
    );
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    assert!(result.choices[0].message.tool_calls.is_none());
}

#[test]
fn name_too_long_is_filtered() {
    let long_name = "a".repeat(65);
    let response = make_response(Some(vec![make_tool_call("c1", &long_name)]), None);
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    assert!(result.choices[0].message.tool_calls.is_none());
}

#[test]
fn mix_valid_and_invalid_keeps_only_valid() {
    let response = make_response(
        Some(vec![
            make_tool_call("c1", "write"),
            make_tool_call("c2", "<bogus>"),
            make_tool_call("c3", "read_file"),
        ]),
        None,
    );
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    let tcs = result.choices[0].message.tool_calls.as_ref().unwrap();
    assert_eq!(tcs.len(), 2);
    assert_eq!(tcs[0].function.name, "write");
    assert_eq!(tcs[1].function.name, "read_file");
}

#[test]
fn response_without_tool_calls_is_unchanged() {
    let response = make_response(None, Some("Bonjour"));
    let result = ToolCallSanitizerInterceptor::new()
        .intercept(response)
        .unwrap()
        .reponse;
    assert!(result.choices[0].message.tool_calls.is_none());
    assert_eq!(
        result.choices[0].finish_reason.as_deref(),
        Some("tool_calls") // inchangé : on ne touche que si tool_calls existait
    );
}

#[test]
fn standard_openai_names_accepted() {
    for name in ["bash", "read_file", "x", "tool-name-42", "A_b-9"] {
        assert!(
            ToolCallSanitizerInterceptor::is_valid_function_name(name),
            "{} devrait être valide",
            name
        );
    }
}

#[test]
fn invalid_chars_rejected() {
    for name in ["", "a b", "<func>", "with.dot", "with/slash", "café"] {
        assert!(
            !ToolCallSanitizerInterceptor::is_valid_function_name(name),
            "{} devrait être invalide",
            name
        );
    }
}

/// vLLM sort en appel natif un exemple cité par le modèle : l'outil n'est pas
/// déclaré, l'appel part et la réponse finit en texte.
#[test]
fn un_appel_natif_hors_des_outils_declares_est_ecarte() {
    let outils = ["bash".to_string()];
    let reponse = make_response(
        Some(vec![make_tool_call("call_1", "write_file")]),
        Some("Voici un exemple."),
    );

    let interception = ToolCallSanitizerInterceptor::new()
        .intercept_avec_outils(reponse, &outils)
        .unwrap();

    let choix = &interception.reponse.choices[0];
    assert!(choix.message.tool_calls.is_none());
    assert_eq!(choix.finish_reason.as_deref(), Some("stop"));
    assert!(choix.message.content.is_some());
    assert_eq!(interception.corrections, ["noms_outils_ecartes"]);
}

/// Seul dans la réponse, l'appel est voulu par le modèle : il passe et le
/// client répond lui-même que l'outil n'existe pas.
#[test]
fn un_appel_non_declare_sans_texte_passe() {
    let outils = ["shell".to_string()];
    for texte in [None, Some(""), Some("\n")] {
        let reponse = make_response(Some(vec![make_tool_call("call_1", "read")]), texte);

        let interception = ToolCallSanitizerInterceptor::new()
            .intercept_avec_outils(reponse, &outils)
            .unwrap();

        let choix = &interception.reponse.choices[0];
        assert_eq!(choix.message.tool_calls.as_ref().map(Vec::len), Some(1));
        assert_eq!(choix.finish_reason.as_deref(), Some("tool_calls"));
        assert!(interception.corrections.is_empty(), "{texte:?}");
    }
}

#[test]
fn un_appel_natif_a_un_outil_declare_passe() {
    let outils = ["bash".to_string()];
    let reponse = make_response(Some(vec![make_tool_call("call_1", "bash")]), None);

    let resultat = ToolCallSanitizerInterceptor::new()
        .intercept_avec_outils(reponse, &outils)
        .unwrap()
        .reponse;

    assert_eq!(
        resultat.choices[0]
            .message
            .tool_calls
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        resultat.choices[0].finish_reason.as_deref(),
        Some("tool_calls")
    );
}
