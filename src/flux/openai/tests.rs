//! Tests du relais OpenAI au fil de l'eau.

use super::*;

use crate::models::openai::{Choice, FunctionCall, Message, ToolCall, Usage};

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

fn en_chaine(octets: Vec<u8>) -> String {
    String::from_utf8(octets).expect("sortie SSE en UTF-8")
}

#[test]
fn le_debut_annonce_le_role() {
    let mut emetteur = EmetteurOpenAi::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Debut {
        id: "c1",
        modele: "m",
        created: 42,
    }));

    assert!(sortie.starts_with("data: "));
    assert!(sortie.contains("\"role\":\"assistant\""));
    assert!(sortie.contains("\"id\":\"c1\""));
    assert!(sortie.ends_with("\n\n"));
}

#[test]
fn un_morceau_de_texte_part_tel_quel() {
    let mut emetteur = EmetteurOpenAi::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Texte("Bonjour")));

    assert!(sortie.contains("\"content\":\"Bonjour\""));
}

/// Le nom du champ de raisonnement reçu doit être celui qui repart.
#[test]
fn le_raisonnement_garde_son_champ() {
    let mut emetteur = EmetteurOpenAi::default();

    let sortie = en_chaine(emetteur.rendre(Evenement::Raisonnement {
        morceau: "je réfléchis",
        champ: ChampRaisonnement::ReasoningContent,
    }));

    assert!(sortie.contains("\"reasoning_content\":\"je réfléchis\""));
    assert!(!sortie.contains("\"reasoning\":\""));
}

/// Ce que le portillon retenait doit sortir à la clôture et une seule fois.
#[test]
fn la_cloture_emet_le_texte_restant_puis_le_marqueur_de_fin() {
    let mut emetteur = EmetteurOpenAi::default();
    let reponse = reponse(message_texte("Bonjour les amis"), "stop");

    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: "Bonjour".len(),
    }));

    assert!(sortie.contains("\"content\":\" les amis\""));
    assert!(sortie.contains("\"finish_reason\":\"stop\""));
    assert!(sortie.contains("\"prompt_tokens\":7"));
    assert!(sortie.ends_with("data: [DONE]\n\n"));
}

/// Texte entièrement parti : la clôture ne doit pas le réémettre.
#[test]
fn un_texte_deja_entierement_emis_n_est_pas_repete() {
    let mut emetteur = EmetteurOpenAi::default();
    let reponse = reponse(message_texte("Bonjour"), "stop");

    let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
        reponse: &reponse,
        texte_emis: "Bonjour".len(),
    }));

    assert!(!sortie.contains("Bonjour"));
}

#[test]
fn les_appels_d_outils_partent_a_la_cloture() {
    let mut emetteur = EmetteurOpenAi::default();
    let mut message = message_texte("");
    message.content = None;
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

    assert!(sortie.contains("\"tool_calls\""));
    assert!(sortie.contains("\"name\":\"lire_fichier\""));
    assert!(sortie.contains("\"finish_reason\":\"tool_calls\""));
}

/// Une erreur en cours de flux doit tout de même fermer le flux, sans quoi
/// le client attendrait la suite indéfiniment.
#[test]
fn une_erreur_ferme_le_flux() {
    let mut emetteur = EmetteurOpenAi::default();
    let sortie = en_chaine(emetteur.rendre(Evenement::Erreur("connexion coupée")));

    assert!(sortie.contains("connexion coupée"));
    assert!(sortie.ends_with("data: [DONE]\n\n"));
}
