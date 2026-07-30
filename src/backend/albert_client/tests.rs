//! Tests du backend Albert.

use super::context_log::context_usage_message;
use super::message_sanitize::{
    bridge_tool_to_user, fold_inline_system, sanitize_message, shorten_id,
};

use super::*;
use crate::models::openai::{FunctionDefinition, Message, MessageContent, Tool, ToolChoice};
use serde_json::Map;

#[tokio::test]
#[ignore] // Test d'intégration, nécessite ALBERT_API_KEY
async fn test_real_request_to_albert() {
    dotenvy::dotenv().ok();

    // Ce test peut panic car il nécessite ALBERT_API_KEY
    let config = Config::from_env().expect("Config invalide");
    let backend = AlbertBackend::new(config).expect("Impossible de créer le backend");

    let request = ChatCompletionRequest {
        model: "openweight-code".to_string(),
        messages: vec![Message {
            role: "user".to_string(),
            content: Some(MessageContent::Text("Dis bonjour".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens: Some(50),
        stream: Some(false),
        extra: Map::new(),
    };

    let response = backend
        .send_request(request)
        .await
        .expect("Erreur lors de la requête");

    assert!(!response.id.is_empty());
    assert_eq!(response.model, "openweight-code");
    assert!(!response.choices.is_empty());
    assert!(response.choices[0].message.content.is_some());
}

#[test]
fn test_backend_creation() {
    // Test que le backend se crée correctement avec une config valide
    let config = Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
        albert_api_key: "test_key".to_string(),
        retry_enabled: true,
        passthrough_enabled: false,
        anthropic_api_url: "https://api.anthropic.com".to_string(),
        anthropic_api_key: None,
        passthrough_prefix: "claude".to_string(),
        anthropic_version: "2023-06-01".to_string(),
        fallback_model: "openweight-large".to_string(),
        albert_timeout_secs: 300,
    };

    let backend = AlbertBackend::new(config);
    assert!(backend.is_ok());
}

#[test]
fn test_shorten_id_short_unchanged() {
    assert_eq!(shorten_id("abc123"), "abc123");
    assert_eq!(shorten_id("123456789"), "123456789"); // exactement 9 chars
}

#[test]
fn test_shorten_id_long_truncated() {
    let long_id = "call_550e8400e29b41d4a716446655440000";
    let short = shorten_id(long_id);
    assert_eq!(short.len(), 9);
    // Déterministe : même entrée → même sortie
    assert_eq!(shorten_id(long_id), short);
}

#[test]
fn test_sanitize_message_empty_tool_calls() {
    let msg = Message {
        role: "assistant".to_string(),
        content: None,
        tool_calls: Some(vec![]),
        tool_call_id: None,
        name: None,
    };
    let sanitized = sanitize_message(msg);
    assert!(sanitized.tool_calls.is_none());
}

#[test]
fn test_sanitize_message_long_tool_call_id() {
    let msg = Message {
        role: "tool".to_string(),
        content: Some(MessageContent::Text("résultat".to_string())),
        tool_calls: None,
        tool_call_id: Some("call_550e8400e29b41d4a716446655440000".to_string()),
        name: None,
    };
    let sanitized = sanitize_message(msg);
    assert_eq!(sanitized.tool_call_id.unwrap().len(), 9);
}

// ===========================================================================
//  Reprise du chargement des fenêtres de contexte
// ===========================================================================

/// Délai arbitraire, assez long pour qu'aucune tentative consécutive ne passe
/// pendant l'exécution du test.
const COOLDOWN_TEST: Duration = Duration::from_secs(60);

/// Construit un état dont la dernière tentative remonte à `anciennete`.
fn etat_avec_tentative(anciennete: Duration) -> ContextLengths {
    ContextLengths {
        last_attempt: Instant::now().checked_sub(anciennete),
        ..Default::default()
    }
}

#[test]
fn claim_reload_autorise_la_premiere_tentative() {
    let mut etat = ContextLengths::default();
    assert!(etat.claim_reload(COOLDOWN_TEST));
    // La tentative accordée doit être notée, sinon le délai ne s'appliquerait
    // jamais et Albert serait interrogé à chaque requête.
    assert!(etat.last_attempt.is_some());
}

#[test]
fn claim_reload_refuse_une_reprise_trop_rapprochee() {
    let mut etat = ContextLengths::default();
    assert!(etat.claim_reload(COOLDOWN_TEST));
    assert!(!etat.claim_reload(COOLDOWN_TEST));
}

#[test]
fn claim_reload_autorise_une_reprise_apres_le_delai() {
    let mut etat = etat_avec_tentative(COOLDOWN_TEST + Duration::from_secs(1));
    assert!(etat.claim_reload(COOLDOWN_TEST));
}

#[test]
fn claim_reload_refuse_toute_reprise_une_fois_la_table_chargee() {
    // Cas des modèles sans fenêtre déclarée (audio) : leur absence de la table
    // est définitive, la recharger n'y changerait rien.
    let mut etat = etat_avec_tentative(COOLDOWN_TEST + Duration::from_secs(1));
    etat.loaded = true;
    assert!(!etat.claim_reload(COOLDOWN_TEST));
}

/// Construit un message de test avec un rôle et un contenu texte donnés.
fn msg(role: &str) -> Message {
    Message {
        role: role.to_string(),
        content: Some(MessageContent::Text("x".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }
}

fn roles(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|m| m.role.as_str()).collect()
}

#[test]
fn context_usage_message_sous_le_seuil() {
    let (msg, over) = context_usage_message("openweight-code", 131072, Some(262144));
    assert!(msg.contains("openweight-code"));
    assert!(msg.contains("131072 / 262144"));
    assert!(msg.contains("(50%)"));
    assert!(!over);
}

#[test]
fn context_usage_message_au_dessus_du_seuil() {
    // 230145 / 262144 = 87 % >= 85 %
    let (msg, over) = context_usage_message("openweight-code", 230145, Some(262144));
    assert!(msg.contains("(87%)"));
    assert!(over);
}

#[test]
fn context_usage_message_pile_au_seuil() {
    // 85 % exactement doit déclencher l'alerte.
    let (_msg, over) = context_usage_message("m", 85, Some(100));
    assert!(over);
}

#[test]
fn context_usage_message_fenetre_inconnue() {
    let (msg, over) = context_usage_message("openweight-audio", 1000, None);
    assert!(msg.contains("fenêtre inconnue"));
    assert!(!msg.contains('%'));
    assert!(!over);
}

#[test]
fn context_usage_message_max_zero_traite_comme_inconnu() {
    // Un max à 0 ne doit pas provoquer de division par zéro.
    let (msg, over) = context_usage_message("m", 10, Some(0));
    assert!(msg.contains("fenêtre inconnue"));
    assert!(!over);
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

/// Construit un message OpenAI de rôle et contenu textuel donnés.
fn msg_txt(role: &str, texte: &str) -> Message {
    Message {
        role: role.to_string(),
        content: Some(MessageContent::Text(texte.to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }
}

/// Lit le contenu textuel d'un message (panique si absent ou multimodal).
fn texte(msg: &Message) -> &str {
    match &msg.content {
        Some(MessageContent::Text(t)) => t.as_str(),
        _ => panic!("contenu texte attendu"),
    }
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

// ===========================================================================
//  Ajustement du couple `tools` / `tool_choice`
// ===========================================================================

/// Construit une config de test pointant vers un serveur de mock.
fn config_vers(url_albert: &str) -> Config {
    Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        albert_api_url: url_albert.to_string(),
        albert_api_key: "test_key".to_string(),
        retry_enabled: false,
        passthrough_enabled: false,
        anthropic_api_url: "https://api.anthropic.com".to_string(),
        anthropic_api_key: None,
        passthrough_prefix: "claude".to_string(),
        anthropic_version: "2023-06-01".to_string(),
        fallback_model: "openweight-large".to_string(),
        albert_timeout_secs: 300,
    }
}

/// Requête minimale d'un tour utilisateur, avec les outils fournis.
fn requete_avec_outils(
    tools: Option<Vec<Tool>>,
    tool_choice: Option<ToolChoice>,
) -> ChatCompletionRequest {
    ChatCompletionRequest {
        model: "openweight-small".to_string(),
        messages: vec![msg_txt("user", "salut")],
        tools,
        tool_choice,
        temperature: None,
        max_tokens: Some(50),
        stream: Some(false),
        extra: Map::new(),
    }
}

/// Un outil quelconque, pour vérifier qu'une liste non vide passe intacte.
fn outil_bidon() -> Tool {
    Tool {
        tool_type: "function".to_string(),
        function: FunctionDefinition {
            name: "lire_fichier".to_string(),
            description: "Lit un fichier".to_string(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        },
    }
}

/// Monte un serveur de mock qui répond une complétion vide, envoie `requete`
/// et renvoie le corps JSON effectivement transmis à Albert.
async fn corps_transmis(requete: ChatCompletionRequest) -> serde_json::Value {
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::path("/v1/chat/completions"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "cmpl-test",
                "object": "chat.completion",
                "created": 0,
                "model": "openweight-small",
                "choices": [],
            })),
        )
        .mount(&server)
        .await;

    let backend = AlbertBackend::new(config_vers(&crate::utils::joindre_url(&server.uri(), "v1")))
        .expect("Impossible de créer le backend");
    backend
        .send_request(requete)
        .await
        .expect("La requête vers le mock doit aboutir");

    let recues = server
        .received_requests()
        .await
        .expect("Le mock doit avoir enregistré la requête");
    assert_eq!(recues.len(), 1);
    serde_json::from_slice(&recues[0].body).expect("Le corps transmis doit être du JSON valide")
}

/// Régression du 400 "`tools` must not be an empty array" : Claude Code envoie
/// `tools: []` sur ses requêtes auxiliaires, Albert refuse la requête entière.
/// Le champ doit être omis avant l'envoi.
#[tokio::test]
async fn send_request_omet_le_tableau_tools_vide() {
    let corps = corps_transmis(requete_avec_outils(
        Some(vec![]),
        Some(ToolChoice::String("none".to_string())),
    ))
    .await;

    assert!(
        corps.get("tools").is_none(),
        "`tools` vide doit être omis, corps transmis : {}",
        corps
    );
    assert!(
        corps.get("tool_choice").is_none(),
        "`tool_choice` doit partir avec `tools`, corps transmis : {}",
        corps
    );
}

/// Le cas nominal ne doit pas être affecté : une liste d'outils non vide part
/// telle quelle, `tool_choice` compris.
#[tokio::test]
async fn send_request_conserve_les_outils_non_vides() {
    let corps = corps_transmis(requete_avec_outils(
        Some(vec![outil_bidon()]),
        Some(ToolChoice::String("auto".to_string())),
    ))
    .await;

    assert_eq!(
        corps["tools"].as_array().map(|outils| outils.len()),
        Some(1),
        "les outils doivent être transmis, corps : {}",
        corps
    );
    assert_eq!(corps["tool_choice"], "auto");
}

/// Régression du "Claude Code ne fait rien" : sans `tool_choice`, les modèles
/// répondent par du texte au lieu d'appeler l'outil, et Claude Code reçoit un
/// tour sans action. Quatre des cinq modèles de conversation d'Albert sont
/// touchés, même sur une consigne impérative triviale. Le proxy doit donc
/// expliciter le défaut OpenAI `"auto"` dès qu'il transmet des outils.
#[tokio::test]
async fn send_request_force_tool_choice_auto_si_absent() {
    let corps = corps_transmis(requete_avec_outils(Some(vec![outil_bidon()]), None)).await;

    assert_eq!(
        corps["tool_choice"], "auto",
        "`tool_choice` doit valoir \"auto\", corps transmis : {}",
        corps
    );
}

/// La stratégie choisie par le client prime : le proxy ne la remplace jamais
/// par `"auto"`.
#[tokio::test]
async fn send_request_respecte_le_tool_choice_du_client() {
    let corps = corps_transmis(requete_avec_outils(
        Some(vec![outil_bidon()]),
        Some(ToolChoice::String("required".to_string())),
    ))
    .await;

    assert_eq!(corps["tool_choice"], "required");
}

/// Sans outils du tout, rien n'est ajouté : une requête de conversation simple
/// ne doit pas se voir greffer un `tool_choice` sans objet.
#[tokio::test]
async fn send_request_sans_outils_n_ajoute_pas_de_tool_choice() {
    let corps = corps_transmis(requete_avec_outils(None, None)).await;

    assert!(corps.get("tools").is_none());
    assert!(
        corps.get("tool_choice").is_none(),
        "aucun `tool_choice` sans outils, corps transmis : {}",
        corps
    );
}

/// Symétrique du tableau vide : un `tool_choice` transmis sans `tools` fait
/// répondre à Albert "When using `tool_choice`, `tools` must be set" et rejeter
/// la requête en 400. Le champ resté seul doit donc disparaître.
#[tokio::test]
async fn send_request_retire_le_tool_choice_orphelin() {
    let corps = corps_transmis(requete_avec_outils(
        None,
        Some(ToolChoice::String("auto".to_string())),
    ))
    .await;

    assert!(
        corps.get("tool_choice").is_none(),
        "`tool_choice` orphelin doit être retiré, corps transmis : {}",
        corps
    );
}
