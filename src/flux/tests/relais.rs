//! Un flux d'Albert joué de bout en bout, dans les deux protocoles de sortie.

use super::{backend_servant, cloture, evenement, relayer_flux, relayer_sur, requete};
use std::collections::HashMap;
use std::time::Duration;
use wiremock::MockServer;

#[tokio::test]
async fn un_flux_de_texte_arrive_en_evenements_anthropic_ordonnes() {
    let flux = format!(
        "{}{}{}{}",
        evenement(serde_json::json!({"role": "assistant", "content": ""})),
        evenement(serde_json::json!({"content": "Bonjour"})),
        evenement(serde_json::json!({"content": " les amis"})),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, true).await;

    for attendu in [
        "event: message_start",
        "event: content_block_start",
        "event: content_block_delta",
        "event: content_block_stop",
        "event: message_delta",
        "event: message_stop",
    ] {
        assert!(sortie.contains(attendu), "événement absent : {attendu}");
    }
    assert!(sortie.contains("Bonjour"));
    assert!(sortie.contains(" les amis"));
    assert!(sortie.contains("\"stop_reason\":\"end_turn\""));
    // L'usage n'est connu qu'à la fin : il part dans le message_delta.
    assert!(sortie.contains("\"input_tokens\":7"));

    let debut = sortie.find("message_start").expect("ouverture");
    let fin = sortie.find("message_stop").expect("clôture");
    assert!(debut < fin, "le message doit s'ouvrir avant de se fermer");
}

/// Le texte doit partir avant la fin du flux, sinon tout ce travail n'aurait
/// servi à rien : on le vérifie en constatant qu'il précède la clôture.
#[tokio::test]
async fn le_texte_precede_la_cloture_dans_le_flux() {
    let flux = format!(
        "{}{}",
        evenement(serde_json::json!({"content": "Bonjour"})),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, true).await;

    let position_texte = sortie.find("Bonjour").expect("texte présent");
    let position_fin = sortie.find("message_delta").expect("clôture présente");
    assert!(position_texte < position_fin);
}

/// Le cas qui justifie le portillon : Albert écrit son appel d'outil dans le
/// texte. Rien de ce XML ne doit atteindre le client et l'appel doit ressortir
/// en bloc `tool_use` après passage de l'intercepteur.
#[tokio::test]
async fn un_appel_d_outil_xml_ne_fuit_pas_et_ressort_en_tool_use() {
    let flux = format!(
        "{}{}{}{}{}{}",
        evenement(serde_json::json!({"role": "assistant", "content": ""})),
        evenement(serde_json::json!({"content": "Je lis le fichier.\n"})),
        evenement(serde_json::json!({"content": "<tool_call>\n<function=lire_fichier>\n"})),
        evenement(serde_json::json!({"content": "<parameter=chemin>/etc/hostname</parameter>\n"})),
        evenement(serde_json::json!({"content": "</function>\n</tool_call>"})),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, true).await;

    assert!(
        !sortie.contains("<function="),
        "le XML a fuité chez le client : {sortie}"
    );
    assert!(!sortie.contains("<tool_call>"));
    assert!(sortie.contains("\"type\":\"tool_use\""));
    assert!(sortie.contains("lire_fichier"));
    assert!(sortie.contains("/etc/hostname"));
    assert!(sortie.contains("\"stop_reason\":\"tool_use\""));
    // Le texte qui précédait l'appel est parti avant que le doute ne se lève.
    assert!(sortie.contains("Je lis le fichier."));
}

/// Un exemple d'appel cité dans la réponse vise un outil que la requête ne
/// déclare pas : il ressort en texte, pas en `tool_use`.
#[tokio::test]
async fn un_appel_cite_hors_des_outils_declares_ressort_en_texte() {
    let flux = format!(
        "{}{}{}{}",
        evenement(serde_json::json!({"role": "assistant", "content": ""})),
        evenement(
            serde_json::json!({"content": "Exemple :\n<tool_call>\n<function=write_file>\n"})
        ),
        evenement(
            serde_json::json!({"content": "<parameter=filename>toto.txt</parameter>\n</function>\n</tool_call>"})
        ),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, true).await;

    assert!(!sortie.contains("\"type\":\"tool_use\""));
    assert!(sortie.contains("write_file"));
    assert!(sortie.contains("\"stop_reason\":\"end_turn\""));
}

/// Un appel d'outil natif est retenu jusqu'à la fin, puis émis d'un bloc : ses
/// arguments arrivent en fragments qu'il faut avoir recollés.
///
/// Cette réponse ne porte aucun texte : rien n'ouvre donc le message avant la
/// clôture et l'identité doit tout de même y figurer. Sans quoi Claude Code
/// reçoit un `message_start` sans identifiant ni modèle.
#[tokio::test]
async fn un_appel_d_outil_natif_est_recolle_puis_emis() {
    let flux = format!(
        "{}{}{}{}",
        evenement(serde_json::json!({
            "tool_calls": [{"id": "call_1", "type": "function", "index": 0,
                            "function": {"name": "lire_fichier", "arguments": ""}}]
        })),
        evenement(serde_json::json!({
            "tool_calls": [{"index": 0, "function": {"arguments": "{\"chemin\":"}}]
        })),
        evenement(serde_json::json!({
            "tool_calls": [{"index": 0, "function": {"arguments": " \"/etc/hostname\"}"}}]
        })),
        cloture("tool_calls")
    );

    let sortie = relayer_flux(flux, true).await;

    assert!(sortie.contains("\"type\":\"tool_use\""));
    assert!(sortie.contains("\"name\":\"lire_fichier\""));
    assert!(sortie.contains("/etc/hostname"));
    assert!(sortie.contains("\"stop_reason\":\"tool_use\""));
    assert!(
        sortie.contains("\"id\":\"chatcmpl-1\""),
        "le message_start doit porter l'identité : {sortie}"
    );
    assert!(sortie.contains("\"model\":\"Qwen/Qwen3-Coder-30B\""));
}

#[tokio::test]
async fn le_meme_flux_rend_des_chunks_openai() {
    let flux = format!(
        "{}{}",
        evenement(serde_json::json!({"content": "Bonjour"})),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, false).await;

    assert!(sortie.contains("\"object\":\"chat.completion.chunk\""));
    assert!(sortie.contains("\"role\":\"assistant\""));
    assert!(sortie.contains("\"content\":\"Bonjour\""));
    assert!(sortie.contains("\"finish_reason\":\"stop\""));
    assert!(sortie.contains("\"prompt_tokens\":7"));
    assert!(sortie.ends_with("data: [DONE]\n\n"));
}

/// Un événement SSE dont le choix porte le logprob d'un jeton, sous la forme
/// mesurée sur Albert.
fn evenement_avec_logprobs(delta: serde_json::Value, jeton: &str) -> String {
    let chunk = serde_json::json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B",
        "choices": [{"index": 0, "delta": delta, "finish_reason": null,
                     "logprobs": {"content": [{"token": jeton, "logprob": -0.5}]}}]
    });
    format!("data: {}\n\n", chunk)
}

/// Chaque logprob repart avec son morceau, raisonnement compris. Aucun ne se
/// perd, pas même celui du jeton d'arrêt qu'aucun texte ne porte.
#[tokio::test]
async fn les_logprobs_suivent_leur_morceau() {
    let flux = format!(
        "{}{}{}{}",
        evenement_avec_logprobs(serde_json::json!({"reasoning": "Hum"}), "Hum"),
        evenement_avec_logprobs(serde_json::json!({"content": "Paris"}), "Paris"),
        evenement_avec_logprobs(serde_json::json!({}), "</s>"),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, false).await;

    let choix: Vec<serde_json::Value> = sortie
        .lines()
        .filter_map(|ligne| serde_json::from_str(ligne.strip_prefix("data: ")?).ok())
        .map(|chunk: serde_json::Value| chunk["choices"][0].clone())
        .collect();
    let jetons = |choix: &serde_json::Value| -> Vec<String> {
        choix["logprobs"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entree| entree["token"].as_str().map(str::to_string))
            .collect()
    };

    let raisonnement = choix
        .iter()
        .find(|c| c["delta"]["reasoning"] == "Hum")
        .expect("raisonnement émis");
    assert_eq!(jetons(raisonnement), ["Hum"]);

    let texte = choix
        .iter()
        .find(|c| c["delta"]["content"] == "Paris")
        .expect("texte émis");
    assert_eq!(jetons(texte).first().map(String::as_str), Some("Paris"));

    let tous: Vec<String> = choix.iter().flat_map(jetons).collect();
    assert_eq!(tous, ["Hum", "Paris", "</s>"]);
}

/// Albert 0.9 signale une panne après le premier octet par `event: error`. Le
/// client doit la recevoir et le flux ne doit pas passer pour terminé.
fn flux_coupe_par_albert() -> String {
    format!(
        "{}event: error\ndata: {{\"detail\": \"Model is too busy\"}}\n\n",
        evenement(serde_json::json!({"content": "Bonjour"}))
    )
}

#[tokio::test]
async fn une_panne_annoncee_par_albert_coupe_le_flux_openai() {
    let sortie = relayer_flux(flux_coupe_par_albert(), false).await;

    assert!(sortie.contains("Bonjour"), "le texte déjà reçu part");
    assert!(sortie.contains("upstream_error"));
    assert!(sortie.contains("Model is too busy"));
    assert!(!sortie.contains("\"finish_reason\":\"stop\""));
    assert!(sortie.ends_with("data: [DONE]\n\n"));
}

/// Albert 0.9 compte un flux coupé à ses plafonds. Seuls les comptes retiennent
/// le portillon : avec 1 requête par minute, la suivante doit attendre. Sans le
/// comptage de la coupure, elle partirait tout de suite.
#[tokio::test]
async fn un_flux_coupe_retient_la_requete_suivante() {
    let serveur = MockServer::start().await;
    let rpm = HashMap::from([("openweight-code".to_string(), 1)]);
    let backend = backend_servant(&serveur, flux_coupe_par_albert(), rpm).await;
    relayer_sur(&backend, false).await;

    let suivante = tokio::time::timeout(
        Duration::from_millis(300),
        backend.send_request_stream(requete(), "test"),
    )
    .await;

    assert!(suivante.is_err(), "la requête suivante n'a pas été retenue");
}

#[tokio::test]
async fn une_panne_annoncee_par_albert_coupe_le_flux_anthropic() {
    let sortie = relayer_flux(flux_coupe_par_albert(), true).await;

    assert!(sortie.contains("Bonjour"));
    assert!(sortie.contains("event: error"));
    assert!(sortie.contains("Model is too busy"));
    assert!(!sortie.contains("message_stop"), "pas de fin normale");
}

/// Le raisonnement arrive avant le texte et doit occuper son propre bloc, sans
/// quoi Claude Code l'afficherait mêlé à la réponse.
#[tokio::test]
async fn le_raisonnement_ouvre_son_bloc_avant_le_texte() {
    let flux = format!(
        "{}{}{}",
        evenement(serde_json::json!({"reasoning": "Deux plus deux."})),
        evenement(serde_json::json!({"content": "4"})),
        cloture("stop")
    );

    let sortie = relayer_flux(flux, true).await;

    assert!(sortie.contains("\"thinking_delta\""));
    let position_raisonnement = sortie.find("thinking_delta").expect("raisonnement");
    let position_texte = sortie.find("text_delta").expect("texte");
    assert!(position_raisonnement < position_texte);
}
