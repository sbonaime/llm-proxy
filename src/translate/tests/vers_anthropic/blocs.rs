//! Texte, raisonnement et motif d'arrêt du sens retour.

use super::super::super::*;
use super::reponse_openai;
use crate::models::anthropic as ant;
use crate::models::openai as oai;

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
