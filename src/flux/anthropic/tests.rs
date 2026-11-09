//! Tests de la conversion au fil de l'eau vers les événements Anthropic.

use super::*;

use crate::flux::ChampRaisonnement;
use crate::models::openai::{
    ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent, ToolCall, Usage,
};

fn emetteur() -> EmetteurAnthropic {
    EmetteurAnthropic::nouveau(Metriques::new())
}

fn en_chaine(octets: Vec<u8>) -> String {
    String::from_utf8(octets).expect("sortie SSE en UTF-8")
}

fn reponse(message: Message, finish_reason: &str) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: "c1".to_string(),
        object: "chat.completion".to_string(),
        created: 1,
        model: "m".to_string(),
        choices: vec![Choice {
            index: 0,
            message,
            finish_reason: Some(finish_reason.to_string()),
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

fn message_texte(texte: &str) -> Message {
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

#[test]
fn le_debut_ouvre_le_message() {
    let mut emetteur = emetteur();
    let sortie = en_chaine(emetteur.rendre(Evenement::Debut {
        id: "msg_1",
        modele: "openweight-code",
        created: 1,
    }));

    assert!(sortie.starts_with("event: message_start\n"));
    assert!(sortie.contains("\"id\":\"msg_1\""));
    assert!(sortie.contains("\"input_tokens\":0"));
}

/// Le premier morceau de texte ouvre son bloc, les suivants s'y ajoutent
/// sans en rouvrir un autre.
#[test]
fn le_bloc_texte_ne_s_ouvre_qu_une_fois() {
    let mut emetteur = emetteur();
    let premier = en_chaine(emetteur.rendre(Evenement::Texte("Bon")));
    let second = en_chaine(emetteur.rendre(Evenement::Texte("jour")));

    assert!(premier.contains("event: content_block_start"));
    assert!(premier.contains("\"text_delta\""));
    assert!(!second.contains("content_block_start"));
    assert!(second.contains("\"text\":\"jour\""));
}

/// Le raisonnement occupe son propre bloc, refermé dès que le texte
/// commence : c'est l'ordre qu'Anthropic impose et que Claude Code attend.
#[test]
fn le_raisonnement_precede_le_texte_dans_un_bloc_distinct() {
    let mut emetteur = emetteur();
    let raisonnement = en_chaine(emetteur.rendre(Evenement::Raisonnement {
        morceau: "je réfléchis",
        champ: ChampRaisonnement::Reasoning,
    }));
    let texte = en_chaine(emetteur.rendre(Evenement::Texte("4")));

    assert!(raisonnement.contains("\"thinking\""));
    assert!(raisonnement.contains("\"index\":0"));
    assert!(texte.contains("event: content_block_stop"));
    assert!(texte.contains("\"index\":1"));
}

#[test]
fn la_cloture_emet_le_texte_restant_puis_ferme_le_message() {
    let mut emetteur = emetteur();
    emetteur.rendre(Evenement::Texte("Bonjour"));
    let reponse = reponse(message_texte("Bonjour les amis"), "stop");

    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: "Bonjour".len(),
    }));

    assert!(sortie.contains("\"text\":\" les amis\""));
    assert!(sortie.contains("event: content_block_stop"));
    assert!(sortie.contains("\"stop_reason\":\"end_turn\""));
    assert!(sortie.contains("\"input_tokens\":7"));
    assert!(sortie.contains("\"output_tokens\":4"));
    assert!(sortie.trim_end().ends_with("{\"type\":\"message_stop\"}"));
}

/// Un appel d'outil sort dans son propre bloc, après le texte et fait
/// basculer le motif d'arrêt.
#[test]
fn un_appel_d_outil_sort_dans_son_bloc_a_la_cloture() {
    let mut emetteur = emetteur();
    let mut message = message_texte("Je lis le fichier.");
    message.tool_calls = Some(vec![ToolCall {
        id: "call_1".to_string(),
        tool_type: "function".to_string(),
        function: FunctionCall {
            name: "lire_fichier".to_string(),
            arguments: "{\"chemin\":\"/etc/hostname\"}".to_string(),
        },
    }]);
    let reponse = reponse(message, "tool_calls");

    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: 0,
    }));

    assert!(sortie.contains("\"type\":\"tool_use\""));
    assert!(sortie.contains("\"name\":\"lire_fichier\""));
    assert!(sortie.contains("\"input_json_delta\""));
    assert!(sortie.contains("\"stop_reason\":\"tool_use\""));
}

/// Cas du portillon fermé : l'intercepteur a converti le texte en appel
/// d'outil, il ne reste aucun texte à émettre.
#[test]
fn sans_bloc_texte_la_cloture_n_emet_que_l_outil() {
    let mut emetteur = emetteur();
    let mut message = message_texte("");
    message.content = None;
    message.tool_calls = Some(vec![ToolCall {
        id: "call_1".to_string(),
        tool_type: "function".to_string(),
        function: FunctionCall {
            name: "lire".to_string(),
            arguments: "{}".to_string(),
        },
    }]);
    let reponse = reponse(message, "tool_calls");

    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: 0,
    }));

    assert!(!sortie.contains("text_delta"));
    assert!(sortie.contains("\"type\":\"tool_use\""));
}

#[test]
fn une_erreur_ferme_le_bloc_et_annonce_le_motif() {
    let mut emetteur = emetteur();
    emetteur.rendre(Evenement::Texte("début"));

    let sortie = en_chaine(emetteur.rendre(Evenement::Erreur("connexion coupée")));

    assert!(sortie.contains("event: content_block_stop"));
    assert!(sortie.contains("event: error"));
    assert!(sortie.contains("connexion coupée"));
}
