//! Tests de la traduction Anthropic <-> OpenAI.

use super::*;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use serde_json::json;

/// Désérialise une requête Anthropic depuis un littéral JSON de test.
fn requete_anthropic(json_str: &str) -> ant::MessagesRequest {
    serde_json::from_str(json_str).expect("JSON de requête Anthropic invalide")
}

#[test]
fn systeme_devient_premier_message_system() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 100,
            "system": "Tu es un assistant.",
            "messages": [{"role": "user", "content": "Bonjour"}]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    assert_eq!(openai.messages.len(), 2);
    assert_eq!(openai.messages[0].role, "system");
    assert_eq!(openai.messages[1].role, "user");
    assert_eq!(openai.max_tokens, Some(100));
}

#[test]
fn contenu_texte_simple_est_transmis() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{"role": "user", "content": "Dis bonjour"}]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "Dis bonjour"),
        _ => panic!("Le contenu devrait être une chaîne"),
    }
}

#[test]
fn tool_use_assistant_devient_tool_call() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "text", "text": "Je regarde la météo."},
                    {"type": "tool_use", "id": "toolu_01", "name": "meteo", "input": {"ville": "Paris"}}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    assert_eq!(openai.messages.len(), 1);
    let message = &openai.messages[0];
    assert_eq!(message.role, "assistant");

    let appels = message.tool_calls.as_ref().expect("tool_calls attendu");
    assert_eq!(appels.len(), 1);
    assert_eq!(appels[0].id, "toolu_01");
    assert_eq!(appels[0].function.name, "meteo");
    // L'objet input Anthropic devient une chaîne JSON côté OpenAI.
    assert_eq!(appels[0].function.arguments, r#"{"ville":"Paris"}"#);
}

#[test]
fn tool_result_devient_message_role_tool() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_01", "content": "Il fait beau"},
                    {"type": "text", "text": "Merci, et demain ?"}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    // Le résultat d'outil précède le texte utilisateur restant.
    assert_eq!(openai.messages.len(), 2);

    assert_eq!(openai.messages[0].role, "tool");
    assert_eq!(openai.messages[0].tool_call_id.as_deref(), Some("toolu_01"));
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "Il fait beau"),
        _ => panic!("Contenu texte attendu pour le résultat d'outil"),
    }

    assert_eq!(openai.messages[1].role, "user");
}

#[test]
fn tool_result_avec_blocs_extrait_le_texte() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_02",
                     "content": [{"type": "text", "text": "Résultat détaillé"}]}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    assert_eq!(openai.messages.len(), 1);
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "Résultat détaillé"),
        _ => panic!("Contenu texte attendu"),
    }
}

#[test]
fn outils_et_choix_outil_sont_traduits() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "tool", "name": "meteo"},
            "tools": [{
                "name": "meteo",
                "description": "Donne la météo",
                "input_schema": {"type": "object", "properties": {"ville": {"type": "string"}}}
            }],
            "messages": [{"role": "user", "content": "Météo ?"}]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    let outils = openai.tools.as_ref().expect("tools attendu");
    assert_eq!(outils.len(), 1);
    assert_eq!(outils[0].tool_type, "function");
    assert_eq!(outils[0].function.name, "meteo");
    assert_eq!(outils[0].function.description, "Donne la météo");

    match openai.tool_choice {
        Some(oai::ToolChoice::Object { function, .. }) => {
            assert_eq!(function.name, "meteo");
        }
        _ => panic!("Choix d'outil nommé attendu"),
    }
}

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
            requests: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    }
}

#[test]
fn reponse_texte_devient_bloc_text_et_end_turn() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text("Bonjour !".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "stop")).unwrap();

    assert_eq!(anthropic.role, "assistant");
    assert_eq!(anthropic.message_type, "message");
    assert_eq!(anthropic.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(anthropic.usage.input_tokens, 12);
    assert_eq!(anthropic.usage.output_tokens, 8);

    assert_eq!(anthropic.content.len(), 1);
    match &anthropic.content[0] {
        ant::ContentBlock::Text { text } => assert_eq!(text, "Bonjour !"),
        _ => panic!("Bloc texte attendu"),
    }
}

#[test]
fn reponse_tool_call_devient_bloc_tool_use() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: None,
        tool_calls: Some(vec![oai::ToolCall {
            id: "call_9".to_string(),
            tool_type: "function".to_string(),
            function: oai::FunctionCall {
                name: "meteo".to_string(),
                arguments: r#"{"ville":"Lyon"}"#.to_string(),
            },
        }]),
        tool_call_id: None,
        name: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "tool_calls")).unwrap();

    // Un appel d'outil impose stop_reason = tool_use.
    assert_eq!(anthropic.stop_reason.as_deref(), Some("tool_use"));
    assert_eq!(anthropic.content.len(), 1);

    match &anthropic.content[0] {
        ant::ContentBlock::ToolUse { id, name, input } => {
            assert_eq!(id, "call_9");
            assert_eq!(name, "meteo");
            // La chaîne JSON OpenAI redevient un objet côté Anthropic.
            assert_eq!(input["ville"], "Lyon");
        }
        _ => panic!("Bloc tool_use attendu"),
    }
}

#[test]
fn arguments_non_json_donnent_objet_vide() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: None,
        tool_calls: Some(vec![oai::ToolCall {
            id: "call_x".to_string(),
            tool_type: "function".to_string(),
            function: oai::FunctionCall {
                name: "casse".to_string(),
                arguments: "ceci n'est pas du json".to_string(),
            },
        }]),
        tool_call_id: None,
        name: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "tool_calls")).unwrap();

    match &anthropic.content[0] {
        ant::ContentBlock::ToolUse { input, .. } => {
            assert_eq!(input, &json!({}));
        }
        _ => panic!("Bloc tool_use attendu"),
    }
}

#[test]
fn reponse_tronquee_devient_max_tokens() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text(
            "texte coupé au milieu".to_string(),
        )),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    };

    // finish_reason "length" = limite max_tokens atteinte.
    let anthropic = openai_to_anthropic(reponse_openai(message, "length")).unwrap();

    assert_eq!(anthropic.stop_reason.as_deref(), Some("max_tokens"));
}

#[test]
fn tool_result_sans_contenu_donne_texte_vide() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_01"}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    assert_eq!(openai.messages.len(), 1);
    assert_eq!(openai.messages[0].role, "tool");
    // Contenu absent (null) -> chaîne vide, et non la chaîne "null".
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, ""),
        _ => panic!("Contenu texte vide attendu"),
    }
}

#[test]
fn bloc_inconnu_est_tolere_et_ignore() {
    // Un bloc de type non modélisé (ici "thinking") ne doit pas faire échouer
    // la désérialisation ; il est simplement ignoré à la traduction.
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "thinking", "thinking": "réflexion interne"},
                    {"type": "text", "text": "bonjour"}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req).unwrap();

    assert_eq!(openai.messages.len(), 1);
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "bonjour"),
        _ => panic!("Seul le texte devrait subsister"),
    }
}
