//! Relais de bout en bout, d'un flux SSE d'Albert jusqu'aux octets envoyés au
//! client.
//!
//! Les tests unitaires des pièces vivent dans leurs modules respectifs
//! ([`super::amont`], [`super::portillon`], [`super::accumulateur`], les deux
//! émetteurs). Ceux-ci vérifient leur assemblage, en particulier ce qu'aucun
//! d'eux ne peut vérifier seul : qu'un appel d'outil écrit dans le texte par
//! Albert n'atteint jamais le client en clair.

use super::{
    anthropic::EmetteurAnthropic, openai::EmetteurOpenAi, relayer, responses::EmetteurResponses,
    reste_retenue, Contexte, Emetteur, Evenement,
};
use crate::backend::albert_client::AlbertBackend;
use crate::config::Config;
use crate::interceptors::{
    tool_call_args_repair::ToolCallArgsRepairInterceptor,
    tool_call_fixer::ToolCallFixerInterceptor, tool_call_sanitizer::ToolCallSanitizerInterceptor,
    traits::InterceptorPipeline,
};
use crate::models::openai::{ChatCompletionRequest, Message, MessageContent};
use crate::sluicer::{CAUSE_FENETRE, CAUSE_LISSAGE};
use serde_json::Map;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Construit un événement SSE portant un delta, tel qu'Albert les envoie.
fn evenement(delta: serde_json::Value) -> String {
    let chunk = serde_json::json!({
        "id": "chatcmpl-1",
        "object": "chat.completion.chunk",
        "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B",
        "choices": [{"index": 0, "delta": delta, "finish_reason": null}]
    });
    format!("data: {}\n\n", chunk)
}

/// Les deux derniers événements d'un flux Albert : le motif d'arrêt, puis
/// l'usage dans un chunk sans choix, puis le marqueur de fin.
fn cloture(finish_reason: &str) -> String {
    let arret = serde_json::json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B",
        "choices": [{"index": 0, "delta": {"content": ""}, "finish_reason": finish_reason}]
    });
    let usage = serde_json::json!({
        "id": "chatcmpl-1", "object": "chat.completion.chunk", "created": 1_785_848_033_u64,
        "model": "Qwen/Qwen3-Coder-30B", "choices": [],
        "usage": {"prompt_tokens": 7, "completion_tokens": 4, "total_tokens": 11}
    });
    format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", arret, usage)
}

/// Sert le flux donné sur `/v1/chat/completions` et rend un backend qui vise ce
/// serveur.
async fn backend_servant(serveur: &MockServer, flux: String) -> AlbertBackend {
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(flux, "text/event-stream"))
        .mount(serveur)
        .await;

    let config = Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        proxy_api_key: None,
        albert_api_url: format!("{}/v1", serveur.uri()),
        albert_api_key: "cle_de_test".to_string(),
        retry_enabled: false,
        retry_panne_intervalle_secs: 60,
        passthrough_enabled: false,
        anthropic_api_url: "https://api.anthropic.com".to_string(),
        anthropic_api_key: None,
        passthrough_prefix: "claude".to_string(),
        anthropic_version: "2023-06-01".to_string(),
        paliers: crate::paliers::PaliersRepli::from_env(),
        albert_timeout_secs: 300,
        status_enabled: false,
        anthropic_modeles_prefixe: true,
        stream_enabled: true,
        tpm_auto: false,
        tpm_fixe: None,
        albert_rpm: std::collections::HashMap::new(),
        spreader_enabled: false,
        spreader_message: false,
        spreader_lissage: 0,
        proxy_nom: String::new(),
    };
    AlbertBackend::new(config).expect("backend de test")
}

/// Le pipeline réel du proxy, celui que `main` assemble.
fn pipeline() -> Arc<InterceptorPipeline> {
    Arc::new(
        InterceptorPipeline::new()
            .add(ToolCallFixerInterceptor::new())
            .add(ToolCallSanitizerInterceptor::new())
            .add(ToolCallArgsRepairInterceptor::new()),
    )
}

fn requete() -> ChatCompletionRequest {
    ChatCompletionRequest {
        model: "openweight-code".to_string(),
        messages: vec![Message {
            role: "user".to_string(),
            content: Some(MessageContent::Text("bonjour".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: None,
            reasoning_content: None,
        }],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens: Some(50),
        stream: Some(true),
        extra: Map::new(),
    }
}

/// Joue un flux Albert de bout en bout et rend les octets reçus par le client.
async fn relayer_flux(flux: String, anthropic: bool) -> String {
    let serveur = MockServer::start().await;
    let backend = backend_servant(&serveur, flux).await;

    let (reponse_amont, place) = backend
        .send_request_stream(requete(), "test")
        .await
        .expect("Albert répond");

    let contexte = Contexte {
        backend: backend.clone(),
        pipeline: pipeline(),
        modele_demande: "openweight-code".to_string(),
        client: "test/1.0".to_string(),
        debut: Instant::now(),
        place,
    };

    let reponse = if anthropic {
        relayer(
            reponse_amont,
            EmetteurAnthropic::nouveau(backend.metriques().clone()),
            contexte,
        )
    } else {
        relayer(reponse_amont, EmetteurOpenAi::default(), contexte)
    };

    let octets = axum::body::to_bytes(reponse.into_body(), usize::MAX)
        .await
        .expect("corps lisible");
    String::from_utf8(octets.to_vec()).expect("flux SSE en UTF-8")
}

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

/// Le ping tient la connexion ouverte pendant que le spreader retient la fin de
/// la réponse. Il ne doit rien dire au client, mais rester lisible par son
/// parseur : un commentaire SSE côté OpenAI, l'événement prévu côté Anthropic.
#[test]
fn le_ping_est_rendu_dans_les_trois_protocoles() {
    assert_eq!(
        EmetteurOpenAi::default().rendre(Evenement::Ping),
        b": ping\n\n"
    );
    assert_eq!(
        EmetteurResponses::default().rendre(Evenement::Ping),
        b": ping\n\n"
    );

    let anthropic =
        EmetteurAnthropic::nouveau(crate::metriques::Metriques::new()).rendre(Evenement::Ping);
    let anthropic = String::from_utf8(anthropic).expect("SSE en UTF-8");
    assert!(anthropic.contains("event: ping"));
    assert!(anthropic.contains(r#"{"type":"ping"}"#));
}

/// L'annonce de retenue part comme du texte de l'assistant, avant les appels
/// d'outils que la clôture porte. Les trois protocoles l'émettent et le
/// premier morceau de texte ouvre le bloc là où il en faut un.
#[tokio::test]
async fn l_annonce_de_retenue_precede_les_appels_d_outils() {
    let ligne = crate::sluicer::annonce_visible(true, std::time::Duration::from_secs(20))
        .expect("annonce attendue");

    let openai = EmetteurOpenAi::default().rendre(Evenement::Texte(ligne));
    assert!(String::from_utf8(openai)
        .expect("SSE en UTF-8")
        .contains("quota Albert atteint"));

    let responses = EmetteurResponses::default().rendre(Evenement::Texte(ligne));
    assert!(String::from_utf8(responses)
        .expect("SSE en UTF-8")
        .contains("quota Albert atteint"));

    // Côté Anthropic, un bloc de contenu doit s'ouvrir avant le delta.
    let mut emetteur = EmetteurAnthropic::nouveau(crate::metriques::Metriques::new());
    let anthropic =
        String::from_utf8(emetteur.rendre(Evenement::Texte(ligne))).expect("SSE en UTF-8");
    assert!(anthropic.contains("content_block_start"));
    assert!(anthropic.contains("quota Albert atteint"));
}

/// Le sluicer propose une part neuve tant que la fenêtre est au-dessus du
/// seuil. Sans échéance, le décompte repartait à chaque tick et la retenue
/// durait jusqu'à la pause qu'elle devait éviter.
#[tokio::test(start_paused = true)]
async fn l_echeance_du_lissage_est_posee_une_fois() {
    let part = Some((Duration::from_secs(7), CAUSE_LISSAGE));
    let mut echeance = None;

    let (reste, cause) = reste_retenue(&mut echeance, part).expect("retenue ouverte");
    assert_eq!(cause, CAUSE_LISSAGE);
    assert_eq!(reste, Duration::from_secs(7));

    tokio::time::sleep(Duration::from_secs(3)).await;
    let (reste, _) = reste_retenue(&mut echeance, part).expect("retenue en cours");
    assert_eq!(reste, Duration::from_secs(4));

    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(reste_retenue(&mut echeance, part), None);
}

/// La fenêtre pleine est un refus à éviter : sa valeur du moment fait foi, même
/// si le lissage a déjà posé son échéance.
#[tokio::test(start_paused = true)]
async fn la_fenetre_pleine_prime_sur_l_echeance_du_lissage() {
    let mut echeance = None;
    reste_retenue(&mut echeance, Some((Duration::from_secs(7), CAUSE_LISSAGE)));

    let pleine = Some((Duration::from_secs(40), CAUSE_FENETRE));
    assert_eq!(reste_retenue(&mut echeance, pleine), pleine);

    // Échéance dépassée : la fenêtre libérée relâche sans attendre.
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(reste_retenue(&mut echeance, None), None);
}
