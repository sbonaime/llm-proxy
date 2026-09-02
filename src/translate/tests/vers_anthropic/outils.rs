//! Appels d'outils du sens retour, avec les cas limites de l'aller qu'ils
//! éclairent : résultat vide, bloc de type inconnu.

use super::super::super::*;
use super::super::requete_anthropic;
use super::reponse_openai;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;
use serde_json::json;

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
        reasoning: None,
        reasoning_content: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "tool_calls"))
        .unwrap()
        .reponse;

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
        reasoning: None,
        reasoning_content: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "tool_calls"))
        .unwrap()
        .reponse;

    match &anthropic.content[0] {
        ant::ContentBlock::ToolUse { input, .. } => {
            assert_eq!(input, &json!({}));
        }
        _ => panic!("Bloc tool_use attendu"),
    }
}

#[test]
fn des_arguments_irrecuperables_sont_signales_comme_perte() {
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
        reasoning: None,
        reasoning_content: None,
    };

    let traduite = openai_to_anthropic(reponse_openai(message, "tool_calls")).unwrap();
    assert_eq!(traduite.pertes, vec!["arguments_non_json"]);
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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    assert_eq!(openai.messages.len(), 1);
    assert_eq!(openai.messages[0].role, "tool");
    // Contenu absent (null) -> chaîne vide et non la chaîne "null".
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, ""),
        _ => panic!("Contenu texte vide attendu"),
    }
}

#[test]
fn bloc_inconnu_est_tolere_et_ignore() {
    // Un bloc de type non modélisé (ici "document") ne doit pas faire échouer
    // la désérialisation ; il est simplement ignoré à la traduction.
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "document", "source": {"type": "text", "data": "x"}},
                    {"type": "text", "text": "bonjour"}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    assert_eq!(openai.messages.len(), 1);
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "bonjour"),
        _ => panic!("Seul le texte devrait subsister"),
    }
}
