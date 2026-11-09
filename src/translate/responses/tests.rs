//! Tests de la traduction vers l'API Responses d'OpenAI.

use super::*;

use crate::models::openai::Choice;

fn requete(json: Value) -> ChatCompletionRequest {
    responses_to_openai(serde_json::from_value(json).expect("requête Responses valide"))
}

/// Le cas courant de DBeaver : `input` en liste, contenu en parties.
#[test]
fn une_conversation_en_parties_devient_des_messages_openai() {
    let requete = requete(json!({
        "model": "openweight-medium",
        "input": [
            {"type": "message", "role": "system",
             "content": [{"type": "input_text", "text": "Tu es concis."}]},
            {"type": "message", "role": "user",
             "content": [{"type": "input_text", "text": "Explique "},
                         {"type": "input_text", "text": "cette table"}]}
        ]
    }));

    assert_eq!(requete.messages.len(), 2);
    assert_eq!(requete.messages[0].role, "system");
    assert_eq!(
        texte_du_message(&requete.messages[1]),
        "Explique cette table"
    );
}

/// `input` peut aussi être une simple chaîne.
#[test]
fn une_entree_en_chaine_devient_un_message_utilisateur() {
    let requete = requete(json!({"model": "m", "input": "bonjour"}));

    assert_eq!(requete.messages.len(), 1);
    assert_eq!(requete.messages[0].role, "user");
    assert_eq!(texte_du_message(&requete.messages[0]), "bonjour");
}

/// Un appel d'outil et son résultat doivent se retrouver sous la forme
/// qu'attend Albert : un message assistant porteur du `tool_call`, puis un
/// message `tool` qui le référence.
#[test]
fn un_appel_d_outil_et_son_resultat_sont_appaires() {
    let requete = requete(json!({
        "model": "m",
        "input": [
            {"type": "function_call", "name": "lire", "arguments": "{\"a\":1}",
             "callId": "call_1"},
            {"type": "function_call_output", "callId": "call_1", "output": "ok"}
        ]
    }));

    assert_eq!(requete.messages.len(), 2);
    let appel = requete.messages[0].tool_calls.as_ref().expect("tool_calls");
    assert_eq!(appel[0].id, "call_1");
    assert_eq!(appel[0].function.name, "lire");
    assert_eq!(requete.messages[1].role, "tool");
    assert_eq!(requete.messages[1].tool_call_id.as_deref(), Some("call_1"));
}

/// Les deux graphies du plafond de jetons doivent être acceptées.
#[test]
fn le_plafond_de_jetons_est_lu_dans_les_deux_graphies() {
    assert_eq!(
        requete(json!({"model": "m", "maxOutputTokens": 128})).max_tokens,
        Some(128)
    );
    assert_eq!(
        requete(json!({"model": "m", "max_output_tokens": 256})).max_tokens,
        Some(256)
    );
}

/// Un outil Responses est plat ; il doit ressortir imbriqué sous `function`.
#[test]
fn un_outil_plat_est_reimbrique() {
    let requete = requete(json!({
        "model": "m",
        "tools": [{"type": "function", "name": "compter",
                   "description": "compte", "parameters": {"type": "object"}}]
    }));

    let outils = requete.tools.expect("outils");
    assert_eq!(outils[0].tool_type, "function");
    assert_eq!(outils[0].function.name, "compter");
}

/// Le cas de Codex CLI : `web_search` n'a pas de nom, il part sans emporter
/// les fonctions voisines.
#[test]
fn un_outil_integre_sans_nom_est_ecarte() {
    let requete = requete(json!({
        "model": "m",
        "tools": [
            {"type": "function", "name": "avant"},
            {"type": "web_search"},
            {"type": "function", "name": "apres"}
        ]
    }));

    let outils = requete.tools.expect("outils");
    assert_eq!(outils.len(), 2);
    assert_eq!(outils[0].function.name, "avant");
    assert_eq!(outils[1].function.name, "apres");
}

/// Le `namespace` de Codex porte un nom mais n'est pas une fonction : c'est le
/// type qui tranche.
#[test]
fn un_outil_de_type_namespace_est_ecarte() {
    let requete = requete(json!({
        "model": "m",
        "tools": [
            {"type": "namespace", "name": "multi_agent_v1"},
            {"type": "function", "name": "compter"}
        ]
    }));

    let outils = requete.tools.expect("outils");
    assert_eq!(outils.len(), 1);
    assert_eq!(outils[0].function.name, "compter");
}

/// Plus aucun outil : le champ tombe, le `tool_choice` avec lui.
#[test]
fn un_seul_outil_integre_efface_aussi_le_choix_d_outil() {
    let requete = requete(json!({
        "model": "m",
        "tools": [{"type": "web_search"}],
        "tool_choice": "auto"
    }));

    assert!(requete.tools.is_none());
    assert!(requete.tool_choice.is_none());
}

fn reponse(message: Message, id: &str) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: id.to_string(),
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

#[test]
fn une_reponse_texte_rend_un_item_message() {
    let corps = openai_to_responses(&reponse(
        message_texte("assistant", "Bonjour".to_string()),
        "abc",
    ));

    assert_eq!(corps["id"], "resp_abc");
    assert_eq!(corps["object"], "response");
    assert_eq!(corps["output"][0]["type"], "message");
    assert_eq!(corps["output"][0]["content"][0]["text"], "Bonjour");
    assert_eq!(corps["usage"]["input_tokens"], 7);
    assert_eq!(corps["usage"]["inputTokens"], 7);
}

/// L'appel d'outil doit précéder le message : DBeaver ne lit que le
/// premier élément de `output`.
#[test]
fn un_appel_d_outil_passe_devant_le_message() {
    let message = Message {
        content: Some(MessageContent::Text("Je regarde".to_string())),
        tool_calls: Some(vec![ToolCall {
            id: "call_9".to_string(),
            tool_type: "function".to_string(),
            function: FunctionCall {
                name: "lire".to_string(),
                arguments: "{}".to_string(),
            },
        }]),
        ..message_vide("assistant")
    };

    let corps = openai_to_responses(&reponse(message, "abc"));

    assert_eq!(corps["output"][0]["type"], "function_call");
    assert_eq!(corps["output"][0]["call_id"], "call_9");
    assert_eq!(corps["output"][0]["callId"], "call_9");
    assert_eq!(corps["output"][1]["type"], "message");
}
