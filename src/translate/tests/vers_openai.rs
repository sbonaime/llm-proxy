//! Sens Anthropic vers OpenAI : traduction de la requête entrante.

use super::super::*;
use super::requete_anthropic;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;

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
                    {"type": "text", "text": "Merci, et demain ?"}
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

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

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

/// Un outil serveur Anthropic n'a pas de schéma et n'a pas d'équivalent Albert :
/// il est écarté au lieu de faire échouer toute la requête. C'est le cas de la
/// recherche web de Claude Code, seul outil de sa requête, d'où le `tool_choice`
/// retiré avec lui : le backend refuse un choix d'outil sans outil déclaré.
#[test]
fn un_outil_serveur_est_ecarte_avec_son_choix_d_outil() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "auto"},
            "tools": [{
                "type": "web_search_20250305",
                "name": "web_search",
                "max_uses": 5
            }],
            "messages": [{"role": "user", "content": "Cherche des informations"}]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    assert!(traduite.requete.tools.is_none());
    assert!(traduite.requete.tool_choice.is_none());
    assert!(traduite.pertes.contains(&"outil_serveur_ignore"));
}

/// Mélange des deux : seul l'outil client survit, et le `tool_choice` reste,
/// puisqu'il lui reste un outil à désigner.
#[test]
fn un_outil_client_survit_au_tri_des_outils_serveur() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "tool", "name": "meteo"},
            "tools": [
                {"type": "web_search_20250305", "name": "web_search"},
                {
                    "name": "meteo",
                    "description": "Donne la météo",
                    "input_schema": {"type": "object"}
                }
            ],
            "messages": [{"role": "user", "content": "Météo ?"}]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    let outils = traduite.requete.tools.as_ref().expect("tools attendu");
    assert_eq!(outils.len(), 1);
    assert_eq!(outils[0].function.name, "meteo");
    assert!(traduite.requete.tool_choice.is_some());
    assert!(traduite.pertes.contains(&"outil_serveur_ignore"));
}

/// Un `tool_choice` d'un type inconnu ne doit pas faire échouer la
/// désérialisation de la requête entière : il retombe sur le comportement par
/// défaut d'Anthropic, le libre choix du modèle.
#[test]
fn un_choix_d_outil_inconnu_retombe_sur_auto() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "type_inedit"},
            "tools": [{"name": "meteo", "input_schema": {"type": "object"}}],
            "messages": [{"role": "user", "content": "Météo ?"}]
        }"#,
    );

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    match openai.tool_choice {
        Some(oai::ToolChoice::String(mode)) => assert_eq!(mode, "auto"),
        _ => panic!("Choix d'outil auto attendu"),
    }
}

// ============================================================================
// Politique de raisonnement
// ============================================================================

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
fn option_thinking(requete: &oai::ChatCompletionRequest) -> Option<bool> {
    requete
        .extra
        .get("chat_template_kwargs")
        .and_then(|kwargs| kwargs.get("thinking"))
        .and_then(|valeur| valeur.as_bool())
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
        // Le budget n'entre pas dans la décision : `enabled` suffit, et son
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

// ============================================================================
// Pertes de traduction
// ============================================================================

#[test]
fn une_traduction_ordinaire_ne_perd_rien() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{"role": "user", "content": "Bonjour"}]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();
    assert!(traduite.pertes.is_empty());
}

#[test]
fn les_renoncements_sont_nommes() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "stop_sequences": ["FIN"],
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "réflexion"},
                    {"type": "document", "source": {"type": "text"}},
                    {"type": "image", "source": {"type": "base64"}},
                    {"type": "text", "text": "Voici."}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    let mut pertes = traduite.pertes.clone();
    pertes.sort_unstable();
    assert_eq!(
        pertes,
        vec![
            "bloc_non_modelise",
            "image_inexploitable",
            "raisonnement_non_rejoue",
            "stop_sequences_ignorees",
        ]
    );
}

/// Une perte est comptée une fois par traduction, quel que soit le nombre de
/// blocs concernés : ce qui se suit est la proportion de requêtes touchées.
#[test]
fn une_perte_repetee_n_est_comptee_qu_une_fois() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "une"},
                    {"type": "thinking", "thinking": "deux"},
                    {"type": "thinking", "thinking": "trois"}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();
    assert_eq!(traduite.pertes, vec!["raisonnement_non_rejoue"]);
}

#[test]
fn l_expansion_compte_les_tours_ajoutes_par_la_traduction() {
    // Un message user portant deux tool_result devient deux messages `tool`
    // plus le message user restant : trois messages pour un.
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "a", "content": "un"},
                    {"type": "tool_result", "tool_use_id": "b", "content": "deux"},
                    {"type": "text", "text": "et ensuite ?"}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();
    assert_eq!(traduite.messages_entrants, 1);
    assert_eq!(traduite.messages_sortants, 3);
}
