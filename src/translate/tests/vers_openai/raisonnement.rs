//! Ce que le proxy demande à Albert en fait de raisonnement et ce qu'il
//! écarte de l'historique.

use super::super::super::*;
use super::super::requete_anthropic;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;

/// Construit une requête minimale portant le champ `thinking` fourni.
///
/// `thinking` est inséré tel quel dans le JSON : passer `"null"` revient à ne
/// rien demander.
fn requete_avec_thinking(thinking: &str) -> ant::MessagesRequest {
    requete_anthropic(&format!(
        r#"{{
            "model": "albert-large",
            "max_tokens": 50,
            "thinking": {},
            "messages": [{{"role": "user", "content": "Bonjour"}}]
        }}"#,
        thinking
    ))
}

/// Lit l'option de raisonnement effectivement transmise à Albert.
///
/// Les deux clés (DeepSeek, gemma) doivent porter la même valeur.
fn option_thinking(requete: &oai::ChatCompletionRequest) -> Option<bool> {
    let kwargs = requete.extra.get("chat_template_kwargs");
    let cle = |nom: &str| kwargs.and_then(|k| k.get(nom)).and_then(|v| v.as_bool());
    assert_eq!(cle("thinking"), cle("enable_thinking"));
    cle("thinking")
}

#[test]
fn politique_defaut_n_envoie_aucune_option() {
    let req = requete_avec_thinking(r#"{"type": "enabled", "budget_tokens": 1024}"#);

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    // Rien ne doit partir : c'est ce qui protège les modèles à tokenizer
    // Mistral, qui refusent chat_template_kwargs par un 400.
    assert!(openai.extra.is_empty());
}

#[test]
fn politique_actif_et_coupe_priment_sur_le_client() {
    let req = requete_avec_thinking(r#"{"type": "disabled"}"#);
    let openai = anthropic_to_openai(req, Raisonnement::Actif)
        .unwrap()
        .requete;
    assert_eq!(option_thinking(&openai), Some(true));

    let req = requete_avec_thinking(r#"{"type": "enabled", "budget_tokens": 4096}"#);
    let openai = anthropic_to_openai(req, Raisonnement::Coupe)
        .unwrap()
        .requete;
    assert_eq!(option_thinking(&openai), Some(false));
}

#[test]
fn politique_client_suit_la_demande_de_la_requete() {
    let cas = [
        (r#"{"type": "enabled", "budget_tokens": 1024}"#, Some(true)),
        // Le budget n'entre pas dans la décision : `enabled` suffit et son
        // absence ne doit pas faire passer la demande pour un arrêt.
        (r#"{"type": "enabled"}"#, Some(true)),
        (r#"{"type": "disabled"}"#, Some(false)),
        // Client muet ou type non reconnu : rien à transmettre.
        ("null", None),
        (r#"{"type": "peut_etre"}"#, None),
    ];

    for (thinking, attendu) in cas {
        let openai = anthropic_to_openai(requete_avec_thinking(thinking), Raisonnement::Client)
            .unwrap()
            .requete;
        assert_eq!(option_thinking(&openai), attendu, "thinking={}", thinking);
    }
}

#[test]
fn le_raisonnement_des_tours_precedents_n_est_pas_rejoue() {
    // Claude Code renvoie l'historique tel qu'il l'a reçu, blocs de
    // raisonnement compris. Albert n'a pas de champ pour les recevoir : ils
    // sont écartés, sans emporter le texte qui les accompagne.
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "réflexion", "signature": "sig"},
                    {"type": "text", "text": "Voici ma réponse."}
                ]
            }]
        }"#,
    );

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    assert_eq!(openai.messages.len(), 1);
    match &openai.messages[0].content {
        Some(oai::MessageContent::Text(texte)) => assert_eq!(texte, "Voici ma réponse."),
        _ => panic!("Seul le texte devrait subsister"),
    }
}
