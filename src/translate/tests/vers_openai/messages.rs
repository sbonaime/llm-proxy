//! Rôles, contenus et résultats d'outils dans le sens entrant.

use super::super::super::*;
use super::super::requete_anthropic;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;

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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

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
                    {"type": "text", "text": "Merci et demain ?"}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    assert_eq!(openai.messages.len(), 1);
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "Résultat détaillé"),
        _ => panic!("Contenu texte attendu"),
    }
}

/// Claude Code joint un PDF en bloc `document` : il part en partie `file`,
/// que le backend remplacera par son texte.
#[test]
fn un_document_pdf_devient_une_partie_file() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "text", "text": "Résume."},
                    {"type": "document", "source": {"type": "base64",
                     "media_type": "application/pdf", "data": "QUJD"}}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    assert!(traduite.pertes.is_empty(), "{:?}", traduite.pertes);
    let Some(oai::MessageContent::Parts(parties)) = &traduite.requete.messages[0].content else {
        panic!("Contenu en parties attendu");
    };
    let fichier = parties[1].file.as_ref().expect("partie file");
    assert_eq!(
        fichier.file_data.as_deref(),
        Some("data:application/pdf;base64,QUJD")
    );
}
