//! Tests de la conversion d'une réponse Anthropic complète en flux SSE.

use super::*;

use crate::models::anthropic::Usage;

/// Réponse texte simple utilisée par plusieurs tests.
fn reponse_texte() -> MessagesResponse {
    MessagesResponse {
        id: "msg_1".to_string(),
        message_type: "message".to_string(),
        role: "assistant".to_string(),
        model: "albert-large".to_string(),
        content: vec![ContentBlock::Text {
            text: "Bonjour".to_string(),
        }],
        stop_reason: Some("end_turn".to_string()),
        stop_sequence: None,
        usage: Usage {
            input_tokens: 5,
            output_tokens: 3,
        },
    }
}

#[test]
fn flux_contient_la_sequence_complete() {
    let flux = convert_to_sse(reponse_texte()).unwrap();

    assert!(flux.contains("event: message_start"));
    assert!(flux.contains("event: content_block_start"));
    assert!(flux.contains("event: content_block_delta"));
    assert!(flux.contains("event: content_block_stop"));
    assert!(flux.contains("event: message_delta"));
    assert!(flux.contains("event: message_stop"));
}

#[test]
fn chaque_evenement_a_ligne_event_et_data() {
    let flux = convert_to_sse(reponse_texte()).unwrap();

    // Autant de lignes "event: " que de lignes "data: ".
    let nb_event = flux.matches("event: ").count();
    let nb_data = flux.matches("data: ").count();
    assert_eq!(nb_event, nb_data);
    assert!(nb_event >= 5);
}

#[test]
fn texte_present_dans_le_delta() {
    let flux = convert_to_sse(reponse_texte()).unwrap();
    assert!(flux.contains("\"text_delta\""));
    assert!(flux.contains("Bonjour"));
}

#[test]
fn bloc_thinking_emet_un_thinking_delta_avant_le_texte() {
    let mut reponse = reponse_texte();
    reponse.content = vec![
        ContentBlock::Thinking {
            thinking: "Deux plus deux font quatre.".to_string(),
            signature: None,
        },
        ContentBlock::Text {
            text: "4".to_string(),
        },
    ];

    let flux = convert_to_sse(reponse).unwrap();

    assert!(flux.contains("\"thinking_delta\""));
    assert!(flux.contains("Deux plus deux font quatre."));
    // Sans signature reçue, aucun signature_delta n'est inventé.
    assert!(!flux.contains("signature_delta"));

    let position_raisonnement = flux.find("thinking_delta").expect("thinking_delta attendu");
    let position_texte = flux.find("text_delta").expect("text_delta attendu");
    assert!(position_raisonnement < position_texte);
}

/// Le streaming est le mode normal de Claude Code : un bloc de raisonnement
/// perdu ici ne parviendrait jamais au client, quand bien même la réponse
/// JSON le porterait.
#[test]
fn bloc_thinking_relaie_la_signature_recue() {
    let mut reponse = reponse_texte();
    reponse.content = vec![ContentBlock::Thinking {
        thinking: "réflexion".to_string(),
        signature: Some("sig_abc".to_string()),
    }];

    let flux = convert_to_sse(reponse).unwrap();

    assert!(flux.contains("\"signature_delta\""));
    assert!(flux.contains("sig_abc"));
}

#[test]
fn tool_use_emet_input_json_delta() {
    let mut reponse = reponse_texte();
    reponse.content = vec![ContentBlock::ToolUse {
        id: "toolu_1".to_string(),
        name: "meteo".to_string(),
        input: json!({"ville": "Paris"}),
    }];
    reponse.stop_reason = Some("tool_use".to_string());

    let flux = convert_to_sse(reponse).unwrap();

    assert!(flux.contains("\"type\":\"tool_use\""));
    assert!(flux.contains("\"input_json_delta\""));
    assert!(flux.contains("toolu_1"));
    assert!(flux.contains("meteo"));
}
