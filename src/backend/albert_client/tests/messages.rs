//! Adaptations de messages exigées par Albert.

use super::super::message_sanitize::{
    bridge_tool_to_user, conformer_id, fold_inline_system, sanitize_message,
};
use super::super::preparation::{preparer_corps, Mode};
use super::{config_vers, msg, msg_txt, roles, texte};
use crate::config::Config;
use crate::models::openai::{ChatCompletionRequest, Message, MessageContent};

/// Seul un identifiant qui passe déjà `^[a-zA-Z0-9]{9}$` sort intact.
#[test]
fn un_identifiant_conforme_reste_intact() {
    assert_eq!(conformer_id("123456789"), "123456789");
    assert_eq!(conformer_id("aB3dEf9hZ"), "aB3dEf9hZ");
}

/// Les trois formes qu'Albert refuse, mesurées le 2026-09-04 sur
/// openweight-medium et -small : trop court, presque assez long et neuf
/// caractères dont un non alphanumérique.
#[test]
fn un_identifiant_refuse_par_albert_est_reecrit() {
    for refuse in ["c1", "abc123", "abcdefgh", "abc-defgh"] {
        let conforme = conformer_id(refuse);
        assert_ne!(conforme, refuse, "{} aurait dû être réécrit", refuse);
        assert_eq!(conforme.len(), 9);
        assert!(conforme.bytes().all(|b| b.is_ascii_alphanumeric()));
    }
}

#[test]
fn un_identifiant_long_est_reecrit_de_facon_deterministe() {
    let long_id = "call_550e8400e29b41d4a716446655440000";
    let conforme = conformer_id(long_id);
    assert_eq!(conforme.len(), 9);
    assert_eq!(conformer_id(long_id), conforme);
}

#[test]
fn test_sanitize_message_empty_tool_calls() {
    let msg = Message {
        role: "assistant".to_string(),
        content: None,
        tool_calls: Some(vec![]),
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    };
    let sanitized = sanitize_message(msg.clone(), true, false);
    assert!(sanitized.tool_calls.is_none());

    // Réglage coupé, le tableau vide part tel quel.
    let intact = sanitize_message(msg, false, false);
    assert_eq!(intact.tool_calls.map(|appels| appels.len()), Some(0));
}

#[test]
fn test_sanitize_message_long_tool_call_id() {
    let msg = Message {
        role: "tool".to_string(),
        content: Some(MessageContent::Text("résultat".to_string())),
        tool_calls: None,
        tool_call_id: Some("call_550e8400e29b41d4a716446655440000".to_string()),
        name: None,
        reasoning: None,
        reasoning_content: None,
    };
    let sanitized = sanitize_message(msg.clone(), false, true);
    assert_eq!(sanitized.tool_call_id.unwrap().len(), 9);

    // Réglage coupé, l'identifiant part tel quel.
    let intact = sanitize_message(msg.clone(), false, false);
    assert_eq!(intact.tool_call_id, msg.tool_call_id);
}

#[test]
fn bridge_inserts_assistant_between_tool_and_user() {
    let messages = vec![msg("user"), msg("assistant"), msg("tool"), msg("user")];
    let result = bridge_tool_to_user(messages);
    assert_eq!(
        roles(&result),
        ["user", "assistant", "tool", "assistant", "user"]
    );
    // Le contenu du pont doit être non vide (Albert refuse content: "").
    assert_eq!(
        result[3].content,
        Some(MessageContent::Text(" ".to_string()))
    );
}

#[test]
fn bridge_inserts_before_system_too() {
    let messages = vec![msg("tool"), msg("system")];
    let result = bridge_tool_to_user(messages);
    assert_eq!(roles(&result), ["tool", "assistant", "system"]);
}

#[test]
fn bridge_leaves_tool_then_assistant_untouched() {
    let messages = vec![msg("tool"), msg("assistant")];
    let result = bridge_tool_to_user(messages);
    assert_eq!(roles(&result), ["tool", "assistant"]);
}

#[test]
fn bridge_leaves_consecutive_tools_untouched() {
    let messages = vec![msg("tool"), msg("tool"), msg("assistant")];
    let result = bridge_tool_to_user(messages);
    assert_eq!(roles(&result), ["tool", "tool", "assistant"]);
}

#[test]
fn bridge_leaves_trailing_tool_untouched() {
    // Un `tool` en fin de séquence n'a pas de suivant : pas de pont.
    let messages = vec![msg("assistant"), msg("tool")];
    let result = bridge_tool_to_user(messages);
    assert_eq!(roles(&result), ["assistant", "tool"]);
}

#[test]
fn fold_keeps_leading_system() {
    // Un `system` en tête est légitime : rien à replier.
    let messages = vec![msg("system"), msg("user"), msg("assistant")];
    let result = fold_inline_system(messages);
    assert_eq!(roles(&result), ["system", "user", "assistant"]);
}

#[test]
fn fold_keeps_multiple_leading_systems() {
    // Plusieurs `system` consécutifs en tête restent tels quels.
    let messages = vec![msg("system"), msg("system"), msg("user")];
    let result = fold_inline_system(messages);
    assert_eq!(roles(&result), ["system", "system", "user"]);
}

#[test]
fn fold_merges_inline_system_into_next() {
    // Cas du bug : `system` après `assistant` -> fusionné dans le `user` suivant.
    let messages = vec![
        msg_txt("user", "salut"),
        msg_txt("assistant", "bonjour"),
        msg_txt("system", "rappel"),
        msg_txt("user", "continue"),
    ];
    let result = fold_inline_system(messages);
    assert_eq!(roles(&result), ["user", "assistant", "user"]);
    assert_eq!(texte(&result[2]), "rappel\ncontinue");
}

#[test]
fn fold_ne_colle_pas_le_rappel_a_une_reponse() {
    // Claude Code place le rappel juste avant la réponse : collé en tête de
    // celle-ci, le modèle le prend pour son propre texte et le recopie.
    let messages = vec![
        msg_txt("user", "salut"),
        msg_txt("system", "rappel"),
        msg_txt("assistant", "bonjour"),
        msg_txt("user", "suite"),
    ];
    let result = fold_inline_system(messages);
    assert_eq!(roles(&result), ["user", "assistant", "user"]);
    assert_eq!(texte(&result[0]), "salut\nrappel");
    assert_eq!(texte(&result[1]), "bonjour");
}

#[test]
fn fold_merges_consecutive_inline_systems() {
    // Deux `system` en cours de conversation, fusionnés ensemble dans le suivant.
    let messages = vec![
        msg_txt("assistant", "ok"),
        msg_txt("system", "r1"),
        msg_txt("system", "r2"),
        msg_txt("user", "suite"),
    ];
    let result = fold_inline_system(messages);
    assert_eq!(roles(&result), ["assistant", "user"]);
    assert_eq!(texte(&result[1]), "r1\nr2\nsuite");
}

#[test]
fn fold_merges_trailing_system_into_previous() {
    // Un `system` en dernière position (aucun suivant) rejoint le précédent.
    let messages = vec![
        msg_txt("user", "salut"),
        msg_txt("assistant", "reponse"),
        msg_txt("system", "rappel final"),
    ];
    let result = fold_inline_system(messages);
    assert_eq!(roles(&result), ["user", "assistant"]);
    assert_eq!(texte(&result[1]), "reponse\nrappel final");
}

#[test]
fn fold_then_bridge_handles_tool_then_system() {
    // Séquence agent réaliste : tool -> system -> user.
    // Le repli retire le `system` (tool -> user), puis le bridge insère
    // l'assistant pont exigé par Albert entre `tool` et `user`.
    let messages = vec![
        msg("assistant"),
        msg("tool"),
        msg_txt("system", "rappel"),
        msg_txt("user", "suite"),
    ];
    let result = bridge_tool_to_user(fold_inline_system(messages));
    assert_eq!(roles(&result), ["assistant", "tool", "assistant", "user"]);
    assert_eq!(texte(&result[3]), "rappel\nsuite");
}

/// Prépare un tour `tool` -> `user` à identifiant long, rend le corps envoyé
/// et les corrections comptées.
fn preparer_tour_outil(config: &Config) -> (serde_json::Value, Vec<&'static str>) {
    let mut requete: ChatCompletionRequest = serde_json::from_value(serde_json::json!({
        "model": "m",
        "messages": [
            {"role": "assistant", "content": null, "tool_calls": [{"id": "call_tres_long",
                "type": "function", "function": {"name": "lire", "arguments": "{}"}}]},
            {"role": "tool", "tool_call_id": "call_tres_long", "content": "ok"},
            {"role": "user", "content": "suite"}
        ]
    }))
    .expect("requête de test valide");
    let prepare =
        preparer_corps(&mut requete, "u", Mode::Complet, config).expect("préparation réussie");
    let corps = serde_json::from_slice(&prepare.corps).expect("corps JSON");
    (corps, prepare.corrections)
}

/// Les deux variables du `.env` gouvernent bien la requête envoyée.
#[test]
fn identifiants_et_pont_suivent_leur_variable() {
    let mut config = config_vers("http://127.0.0.1:9");

    let (corps, corrections) = preparer_tour_outil(&config);
    assert_eq!(corps["messages"].as_array().map(Vec::len), Some(3));
    assert_eq!(corps["messages"][1]["tool_call_id"], "call_tres_long");
    assert!(!corrections.contains(&"identifiants_conformes"));
    assert!(!corrections.contains(&"tour_assistant_insere"));

    config.tool_call_id_rewrite = true;
    config.tool_user_bridge = true;
    let (corps, corrections) = preparer_tour_outil(&config);
    assert_eq!(corps["messages"].as_array().map(Vec::len), Some(4));
    assert_eq!(corps["messages"][2]["role"], "assistant");
    assert_eq!(
        corps["messages"][1]["tool_call_id"].as_str().map(str::len),
        Some(9)
    );
    assert!(corrections.contains(&"identifiants_conformes"));
    assert!(corrections.contains(&"tour_assistant_insere"));
}
