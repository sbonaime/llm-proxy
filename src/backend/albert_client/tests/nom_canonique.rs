//! Refus et pannes sont rangés sous le nom canonique du modèle, comme les
//! réussites.

use super::super::AlbertBackend;
use super::{config_vers, msg_txt};
use crate::config::Config;
use crate::metriques::modeles::{AppelAlbert, Issue};
use crate::models::openai::{ChatCompletionRequest, ModelEntry};
use serde_json::{json, Map};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Un client appelle le modèle par son identifiant amont : son refus rejoint
/// la ligne `openweight-code`, celle des réussites.
#[tokio::test]
async fn un_refus_sous_un_autre_nom_rejoint_la_ligne_du_modele() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429).set_body_json(
                json!({ "detail": "500 requests per day exceeded (remaining: 0)." }),
            ),
        )
        .mount(&server)
        .await;

    let config = Config {
        retry_enabled: true,
        ..config_vers(&crate::utils::joindre_url(&server.uri(), "v1"))
    };
    let backend = AlbertBackend::new(config).expect("backend");
    backend.fenetres.remplir(vec![ModelEntry {
        id: "deepseek-v4-flash".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["openweight-code".to_string()],
        max_context_length: Some(393_216),
        created: 0,
    }]);

    let requete = ChatCompletionRequest {
        model: "deepseek-v4-flash".to_string(),
        messages: vec![msg_txt("user", "salut")],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens: None,
        stream: Some(false),
        extra: Map::new(),
    };
    assert!(backend.send_request(requete, "test/1.0").await.is_err());

    // Une réussite fait paraître la ligne du modèle.
    backend.metriques().enregistrer_appel(AppelAlbert {
        modele: "openweight-code",
        client: "test",
        jetons_entree: 1,
        jetons_sortie: 1,
        duree: Duration::from_millis(1),
        occupation_contexte_pct: None,
        caracteres_sortie: 1,
    });
    let vue = backend.metriques().instantane();
    let ligne = vue
        .modeles
        .iter()
        .find(|ligne| ligne.modele == "openweight-code")
        .expect("ligne du modèle");
    assert_eq!(ligne.dispo.refus_jour, 1);
    let issues: Vec<Issue> = ligne.ruban.iter().map(|pastille| pastille.issue).collect();
    assert_eq!(issues, vec![Issue::Refus, Issue::Abouti]);
}
