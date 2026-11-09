//! Tests du relais vers l'API Responses au fil de l'eau.

use super::*;

use crate::models::openai::{Choice, FunctionCall, Message, MessageContent, ToolCall, Usage};

fn message(texte: &str) -> Message {
    Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text(texte.to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

fn reponse(message: Message) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: "abc".to_string(),
        object: "chat.completion".to_string(),
        created: 1234,
        model: "openweight-medium".to_string(),
        choices: vec![Choice {
            index: 0,
            message,
            finish_reason: Some("stop".to_string()),
            logprobs: None,
        }],
        usage: Some(Usage {
            prompt_tokens: 7,
            completion_tokens: 4,
            total_tokens: 11,
            cost: None,
            carbon: None,
            impacts: None,
            requests: None,
            prompt_tokens_details: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    }
}

fn en_chaine(octets: Vec<u8>) -> String {
    String::from_utf8(octets).expect("sortie SSE en UTF-8")
}

#[test]
fn l_ouverture_annonce_la_reponse() {
    let mut emetteur = EmetteurResponses::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Debut {
        id: "abc",
        modele: "m",
        created: 42,
    }));

    assert!(sortie.starts_with("event: response.created\ndata: "));
    assert!(sortie.contains("\"id\":\"resp_abc\""));
    assert!(sortie.ends_with("\n\n"));
}

#[test]
fn un_morceau_de_texte_part_en_delta() {
    let mut emetteur = EmetteurResponses::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Texte("Bonjour")));

    assert!(sortie.contains("\"type\":\"response.output_text.delta\""));
    assert!(sortie.contains("\"delta\":\"Bonjour\""));
}

/// Un `[DONE]` ferait échouer la lecture JSON du client.
#[test]
fn la_cloture_ne_pose_aucun_marqueur_de_fin() {
    let mut emetteur = EmetteurResponses::default();
    let reponse = reponse(message("Bonjour les amis"));

    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: "Bonjour".len(),
    }));

    assert!(sortie.contains("\"delta\":\" les amis\""));
    assert!(sortie.contains("\"type\":\"response.completed\""));
    assert!(sortie.contains("\"inputTokens\":7"));
    assert!(!sortie.contains("[DONE]"));
}

#[test]
fn les_appels_d_outils_sortent_a_la_cloture() {
    let mut message = message("");
    message.content = None;
    message.tool_calls = Some(vec![ToolCall {
        id: "call_1".to_string(),
        tool_type: "function".to_string(),
        function: FunctionCall {
            name: "lire_fichier".to_string(),
            arguments: "{\"chemin\":\"/etc/hostname\"}".to_string(),
        },
    }]);
    let reponse = reponse(message);

    let mut emetteur = EmetteurResponses::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: 0,
    }));

    assert!(sortie.contains("event: response.output_item.done"));
    assert!(sortie.contains("\"name\":\"lire_fichier\""));
    assert!(sortie.contains("\"callId\":\"call_1\""));
}

/// Même séquence que le relais au fil de l'eau.
#[test]
fn le_flux_depuis_une_reponse_entiere_est_complet() {
    let sortie = flux_depuis_reponse(&reponse(message("Bonjour")));

    assert!(sortie.starts_with("event: response.created\n"));
    assert!(sortie.contains("\"delta\":\"Bonjour\""));
    assert!(sortie.contains("\"type\":\"response.completed\""));
}

#[test]
fn une_erreur_est_annoncee_par_le_champ_error() {
    let mut emetteur = EmetteurResponses::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Erreur("connexion coupée")));

    assert!(sortie.starts_with("event: error\n"));
    assert!(sortie.contains("connexion coupée"));
    assert!(!sortie.contains("[DONE]"));
}
