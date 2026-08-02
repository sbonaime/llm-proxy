//! Sens OpenAI vers Anthropic : traduction de la réponse sortante.

use super::super::*;
use super::requete_anthropic;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;
use serde_json::json;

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
        reasoning: None,
        reasoning_content: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "stop"))
        .unwrap()
        .reponse;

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
fn le_raisonnement_d_albert_devient_un_bloc_thinking() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: Some("2 plus 2 font 4.".to_string()),
        reasoning_content: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "stop"))
        .unwrap()
        .reponse;

    // Le raisonnement précède la réponse, comme chez Anthropic.
    assert_eq!(anthropic.content.len(), 2);
    match &anthropic.content[0] {
        ant::ContentBlock::Thinking {
            thinking,
            signature,
        } => {
            assert_eq!(thinking, "2 plus 2 font 4.");
            assert!(signature.is_none());
        }
        _ => panic!("Bloc thinking attendu en tête"),
    }
    match &anthropic.content[1] {
        ant::ContentBlock::Text { text } => assert_eq!(text, "4"),
        _ => panic!("Bloc texte attendu ensuite"),
    }
}

#[test]
fn le_raisonnement_sous_le_nom_de_vllm_est_relaye_aussi() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        // Une réponse Albert porte les deux clés : ici seule la seconde est
        // renseignée, l'autre étant nulle.
        reasoning: None,
        reasoning_content: Some("2 plus 2 font 4.".to_string()),
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "stop"))
        .unwrap()
        .reponse;

    assert_eq!(anthropic.content.len(), 2);
    assert!(matches!(
        &anthropic.content[0],
        ant::ContentBlock::Thinking { .. }
    ));
}

#[test]
fn un_raisonnement_vide_ne_produit_pas_de_bloc() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text("4".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: Some("   ".to_string()),
        reasoning_content: None,
    };

    let anthropic = openai_to_anthropic(reponse_openai(message, "stop"))
        .unwrap()
        .reponse;

    assert_eq!(anthropic.content.len(), 1);
    assert!(matches!(
        &anthropic.content[0],
        ant::ContentBlock::Text { .. }
    ));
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
fn reponse_tronquee_devient_max_tokens() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text(
            "texte coupé au milieu".to_string(),
        )),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    };

    // finish_reason "length" = limite max_tokens atteinte.
    let anthropic = openai_to_anthropic(reponse_openai(message, "length"))
        .unwrap()
        .reponse;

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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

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

#[test]
fn une_reponse_sans_usage_est_signalee_comme_perte() {
    let message = oai::Message {
        role: "assistant".to_string(),
        content: Some(oai::MessageContent::Text("Bonjour".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    };
    let mut reponse = reponse_openai(message, "stop");
    reponse.usage = None;

    let traduite = openai_to_anthropic(reponse).unwrap();
    assert_eq!(traduite.pertes, vec!["usage_absent"]);
    // La consommation est inconnue, pas nulle : le zéro est un pis-aller.
    assert_eq!(traduite.reponse.usage.input_tokens, 0);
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
