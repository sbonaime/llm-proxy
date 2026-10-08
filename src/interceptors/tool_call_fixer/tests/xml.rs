//! Variantes XML des appels d'outils mal formés.

use super::super::*;
use super::create_malformed_response;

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

    let result = interceptor.intercept(response).unwrap().reponse;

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

    // Vérifier le tool call : ID de 9 caractères hexadécimaux, ce qu'Albert
    // valide sur ^[a-zA-Z0-9]{9}$ (cf. conformer_id dans message_sanitize.rs
    // et generate_tool_call_id ci-dessus).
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

    let result = interceptor.intercept(response).unwrap().reponse;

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

    let result = interceptor.intercept(response.clone()).unwrap().reponse;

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
    let result = interceptor.intercept(response).unwrap().reponse;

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
    let result = interceptor.intercept(response).unwrap().reponse;

    assert!(result.choices[0].message.content.is_none());
    assert_eq!(
        result.choices[0].finish_reason.as_deref(),
        Some("tool_calls")
    );

    let tool_calls = result.choices[0].message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].function.name, "write_file");
}

const APPEL_WRITE_FILE: &str =
    "<tool_call>\n<function=write_file>\n<parameter=filename>\ntoto.txt\n</parameter>\n</function>\n</tool_call>";

/// Un appel cité en exemple vise un outil que la requête ne déclare pas : la
/// réponse reste du texte.
#[test]
fn un_appel_hors_des_outils_declares_reste_du_texte() {
    let outils = ["bash".to_string(), "edit".to_string()];
    let interception = ToolCallFixerInterceptor::new()
        .intercept_avec_outils(create_malformed_response(APPEL_WRITE_FILE), &outils)
        .unwrap();

    let choix = &interception.reponse.choices[0];
    assert!(choix.message.tool_calls.is_none());
    assert!(choix.message.content.is_some());
    assert_eq!(choix.finish_reason.as_deref(), Some("stop"));
    assert!(interception.corrections.is_empty());
}

#[test]
fn un_appel_a_un_outil_declare_est_converti() {
    let outils = ["write_file".to_string()];
    let reponse = ToolCallFixerInterceptor::new()
        .intercept_avec_outils(create_malformed_response(APPEL_WRITE_FILE), &outils)
        .unwrap()
        .reponse;

    let appels = reponse.choices[0].message.tool_calls.as_ref().unwrap();
    assert_eq!(appels[0].function.name, "write_file");
}
