//! Sens Anthropic vers OpenAI : traduction de la requête entrante.

use super::super::*;
use super::requete_anthropic;
use crate::models::openai as oai;

/// Désérialise une requête Anthropic depuis un littéral JSON de test.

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
