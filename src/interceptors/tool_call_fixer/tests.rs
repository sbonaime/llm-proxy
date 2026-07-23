//! Tests de l'intercepteur de correction des tool calls.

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
            },
            finish_reason: Some("stop".to_string()),
            logprobs: None,
        }],
        usage: None,
        system_fingerprint: None,
        service_tier: None,
    }
}

#[test]
fn test_fix_single_tool_call() {
    let xml_content = r#"<tool_call>
<function=write_file>
<parameter=filename>
toto.txt
</parameter>
<parameter=content>
toto
</parameter>
</function>
</tool_call>"#;

    let response = create_malformed_response(xml_content);
    let interceptor = ToolCallFixerInterceptor::new();
    
    let result = interceptor.intercept(response).unwrap();

    assert_eq!(result.choices.len(), 1);
    let choice = &result.choices[0];

    // Le contenu doit être vide
    assert!(choice.message.content.is_none());

    // finish_reason doit être "tool_calls"
    assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));

    // tool_calls doit être rempli
    assert!(choice.message.tool_calls.is_some());
    let tool_calls = choice.message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 1);

    // Vérifier le tool call : ID de 9 caractères hexadécimaux, conforme
    // à la contrainte de longueur imposée par l'API Albert (cf. shorten_id
    // dans albert_client.rs et generate_tool_call_id ci-dessus).
    let tool_call = &tool_calls[0];
    assert_eq!(tool_call.id.len(), 9);
    assert!(tool_call.id.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(tool_call.tool_type, "function");
    assert_eq!(tool_call.function.name, "write_file");

    // Vérifier les arguments JSON
    let args: serde_json::Value = serde_json::from_str(&tool_call.function.arguments).unwrap();
    assert_eq!(args["filename"], "toto.txt");
    assert_eq!(args["content"], "toto");
}

#[test]
fn test_fix_multiple_tool_calls() {
    let xml_content = r#"<tool_call>
<function=read_file>
<parameter=filename>input.txt</parameter>
</function>
</tool_call>
<tool_call>
<function=write_file>
<parameter=filename>output.txt</parameter>
<parameter=content>result</parameter>
</function>
</tool_call>"#;

    let response = create_malformed_response(xml_content);
    let interceptor = ToolCallFixerInterceptor::new();
    
    let result = interceptor.intercept(response).unwrap();

    let tool_calls = result.choices[0].message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 2);
    
    assert_eq!(tool_calls[0].function.name, "read_file");
    assert_eq!(tool_calls[1].function.name, "write_file");

    // Vérifier que les IDs sont uniques
    assert_ne!(tool_calls[0].id, tool_calls[1].id);
}

#[test]
fn test_no_modification_for_normal_response() {
    let normal_content = "Ceci est une réponse textuelle normale sans tool calls.";
    let response = create_malformed_response(normal_content);
    let interceptor = ToolCallFixerInterceptor::new();
    
    let result = interceptor.intercept(response.clone()).unwrap();

    // Rien ne doit changer
    assert_eq!(
        result.choices[0].message.content,
        Some(MessageContent::Text(normal_content.to_string()))
    );
    assert!(result.choices[0].message.tool_calls.is_none());
    assert_eq!(result.choices[0].finish_reason.as_deref(), Some("stop"));
}

#[test]
fn test_no_modification_for_empty_content() {
    let mut response = create_malformed_response("");
    response.choices[0].message.content = None;
    
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    assert!(result.choices[0].message.content.is_none());
    assert!(result.choices[0].message.tool_calls.is_none());
}

#[test]
fn test_tool_call_id_generation() {
    let id1 = ToolCallFixerInterceptor::generate_tool_call_id();
    let id2 = ToolCallFixerInterceptor::generate_tool_call_id();

    assert!(id1.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(id2.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(id1, id2);
    assert_eq!(id1.len(), 9);
    assert_eq!(id2.len(), 9);
}

#[test]
fn test_real_albert_malformed_response() {
    // Exemple réel de réponse Albert
    let xml_content = r#"<tool_call>
<function=write_file>
<parameter=filename>
toto.txt
</parameter>
<parameter=content>
toto
</parameter>
</function>
</tool_call>"#;

    let mut response = create_malformed_response(xml_content);
    response.id = "chatcmpl-9886eb55d592c8cb".to_string();
    
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    assert!(result.choices[0].message.content.is_none());
    assert_eq!(result.choices[0].finish_reason.as_deref(), Some("tool_calls"));
    
    let tool_calls = result.choices[0].message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].function.name, "write_file");
}

/// Reproduit le bug observé le 2026-05-11 : Albert renvoie un préambule textuel
/// suivi d'un vrai tool call XML. L'ancien garde `starts_with` ignorait ce cas
/// car le content ne commençait pas par `<tool_call>`.
#[test]
fn test_fix_tool_call_with_text_preamble() {
    let content = "I'll navigate to the specified directory. Let me check if it exists and then change to that directory.\n\
                   <tool_call>\n\
                   <function=bash>\n\
                   <parameter=command>ls -la</parameter>\n\
                   </function>\n\
                   </tool_call>";

    let response = create_malformed_response(content);
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    let choice = &result.choices[0];
    assert!(
        choice.message.content.is_none(),
        "Le content doit être vidé quand un vrai tool call est présent après un préambule"
    );
    assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));
    let tool_calls = choice.message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].function.name, "bash");
    let args: serde_json::Value =
        serde_json::from_str(&tool_calls[0].function.arguments).unwrap();
    assert_eq!(args["command"], "ls -la");
}

/// Reproduit le bug observé chez OpenCode le 2026-05-10 : quand l'utilisateur
/// demande au modèle de décrire `xml_tool_call.rs`, Qwen3-Coder répond avec
/// une prose qui *cite* du XML (typiquement dans des backticks markdown ou
/// des blocs de code). Le parser glouton attrapait ces mentions textuelles
/// et fabriquait des tool_calls invalides, faisant remonter à OpenCode
/// l'erreur "Model tried to call unavailable tool '...'".
///
/// L'intercepteur doit ignorer les contents qui ne *commencent pas* par
/// `<tool_call>` ou `<function=` (après trim_start).
#[test]
fn test_skip_when_content_is_prose_mentioning_xml() {
    // Reproduit fidèlement le bug observé chez OpenCode le 2026-05-10.
    // Quand l'utilisateur demande de décrire xml_tool_call.rs, Qwen3-Coder
    // écrit une prose qui *cite* des balises complètes XML dans des
    // backticks markdown :
    //   - `<function=...></function>`
    //   - `<tool_call><function=...></function></tool_call>`
    // Le parser glouton attrapait ces blocs et fabriquait des tool_calls
    // invalides (avec `name=...`), faisant remonter à OpenCode l'erreur
    // "Model tried to call unavailable tool '...'".
    //
    // L'intercepteur doit ignorer les contents qui ne commencent pas par
    // `<tool_call>` ou `<function=` (après trim_start).
    let prose_with_xml_examples = "Voici les deux formats supportés :\n\
- avec wrapper : `<tool_call><function=foo></function></tool_call>`\n\
- sans wrapper : `<function=bar></function>`";

    let response = create_malformed_response(prose_with_xml_examples);
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    let choice = &result.choices[0];
    assert!(
        choice.message.content.is_some(),
        "Le content ne doit pas avoir été vidé : aucun vrai tool call dans une prose"
    );
    assert!(
        choice.message.tool_calls.is_none(),
        "Aucun tool_call ne doit être fabriqué à partir de mentions textuelles"
    );
    assert_eq!(
        choice.finish_reason.as_deref(),
        Some("stop"),
        "finish_reason ne doit pas avoir été modifié vers tool_calls"
    );
}

/// Reproduit le bug observé le 2026-07-19 sur WhatsApp (self-chat, modèle
/// `openweight-medium` / Mistral-Small-3.2-24B) : Albert répond avec le
/// jeton `[TOOL_CALLS]` suivi directement du nom de fonction et d'un objet
/// JSON, sans le wrapper XML `<tool_call>`. Le message brut non corrigé
/// était livré tel quel à l'utilisateur au lieu d'exécuter l'outil.
#[test]
fn test_fix_bracket_tool_call_format() {
    let content = r#"[TOOL_CALLS]terminal{"command": "date"}"#;

    let response = create_malformed_response(content);
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    let choice = &result.choices[0];
    assert!(choice.message.content.is_none());
    assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));

    let tool_calls = choice.message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].function.name, "terminal");
    assert_eq!(tool_calls[0].id.len(), 9);

    let args: serde_json::Value =
        serde_json::from_str(&tool_calls[0].function.arguments).unwrap();
    assert_eq!(args["command"], "date");
}

#[test]
fn test_fix_bracket_tool_call_with_text_preamble() {
    let content = "Je vérifie l'heure du système.\n[TOOL_CALLS]terminal{\"command\": \"date\"}";

    let response = create_malformed_response(content);
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    let choice = &result.choices[0];
    assert!(choice.message.content.is_none());
    assert_eq!(choice.finish_reason.as_deref(), Some("tool_calls"));
    assert_eq!(choice.message.tool_calls.as_ref().unwrap().len(), 1);
}

#[test]
fn test_skip_when_bracket_format_only_in_backticks() {
    let prose = "Le format ressemble à `[TOOL_CALLS]terminal{\"command\": \"date\"}`, \
                  c'est un exemple cité, pas un vrai appel.";

    let response = create_malformed_response(prose);
    let interceptor = ToolCallFixerInterceptor::new();
    let result = interceptor.intercept(response).unwrap();

    let choice = &result.choices[0];
    assert!(choice.message.content.is_some());
    assert!(choice.message.tool_calls.is_none());
    assert_eq!(choice.finish_reason.as_deref(), Some("stop"));
}
