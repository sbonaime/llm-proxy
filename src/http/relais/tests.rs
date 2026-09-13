//! Le relais de bout en bout : un faux Albert, le vrai routeur sur un port local.

use super::chemin_sur;
use crate::backend::albert_client::AlbertBackend;
use crate::config::Config;
use crate::http::{build_router, AppState};
use crate::interceptors::traits::InterceptorPipeline;
use std::sync::Arc;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn config(serveur: &MockServer) -> Config {
    Config {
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
        albert_rpm: std::collections::HashMap::new(),
        spreader_enabled: false,
        spreader_message: false,
        spreader_lissage: 0,
        proxy_nom: String::new(),
    }
}

/// Lance le proxy devant le faux Albert et rend son adresse et son backend.
async fn proxy(serveur: &MockServer) -> (String, AlbertBackend) {
    let backend = AlbertBackend::new(config(serveur)).expect("backend de test");
    let state = AppState {
        backend: backend.clone(),
        pipeline: Arc::new(InterceptorPipeline::new()),
        passthrough: None,
        passthrough_prefix: "claude".to_string(),
        paliers: crate::paliers::PaliersRepli::from_env(),
        status_enabled: false,
        stream_enabled: true,
        anthropic_modeles_prefixe: true,
        proxy_nom: String::new(),
        proxy_api_key: None,
    };
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port local");
    let adresse = ecoute.local_addr().expect("adresse locale");
    // Comme `demarrage::servir` : le middleware du jeton lit l'adresse du pair.
    let service = build_router(state).into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(ecoute, service).await });
    (format!("http://{adresse}"), backend)
}

/// Un embeddings sans TPM connu passe sans retenue et ses jetons entrent dans la fenêtre.
#[tokio::test]
async fn une_route_regulee_confirme_ses_jetons() {
    let serveur = MockServer::start().await;
    let requete = serde_json::json!({ "model": "openweight-embeddings", "input": "bonjour" });
    let reponse = serde_json::json!({
        "object": "list", "data": [], "model": "openweight-embeddings",
        "usage": { "prompt_tokens": 42, "completion_tokens": 0, "total_tokens": 42 }
    });
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .and(body_json(&requete))
        .respond_with(ResponseTemplate::new(200).set_body_json(&reponse))
        .expect(1)
        .mount(&serveur)
        .await;
    let (adresse, backend) = proxy(&serveur).await;

    let recu = reqwest::Client::new()
        .post(format!("{adresse}/v1/embeddings"))
        .json(&requete)
        .send()
        .await
        .expect("réponse du proxy");

    assert_eq!(recu.status(), 200);
    let corps: serde_json::Value = recu.json().await.expect("corps JSON");
    assert_eq!(corps, reponse);
    let jetons = backend
        .instantane_sluicer()
        .fenetres
        .iter()
        .find(|fenetre| fenetre.charge.modele == "openweight-embeddings")
        .map(|fenetre| fenetre.charge.jetons);
    assert_eq!(jetons, Some(42));
}

/// Le même corps deux fois : Albert n'est appelé qu'une fois. Un octet de plus
/// le rappelle.
#[tokio::test]
async fn un_embeddings_repete_est_servi_du_cache() {
    let serveur = MockServer::start().await;
    let reponse = serde_json::json!({
        "object": "list", "data": [], "model": "openweight-embeddings",
        "usage": { "prompt_tokens": 42, "completion_tokens": 0, "total_tokens": 42 }
    });
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&reponse))
        .expect(2)
        .mount(&serveur)
        .await;
    let (adresse, backend) = proxy(&serveur).await;
    let dossier = std::env::temp_dir().join(format!("llm-proxy-cache-{}", uuid::Uuid::new_v4()));
    backend.activer_cache(dossier.clone());

    let corps = r#"{"model":"openweight-embeddings","input":"bonjour"}"#;
    let espace = r#"{"model":"openweight-embeddings", "input":"bonjour"}"#;
    for (n, envoye) in [corps, corps, espace].into_iter().enumerate() {
        // L'écriture part en tâche de fond : le second envoi attend l'entrée.
        if n == 1 {
            for _ in 0..100 {
                // Le .json seul : le .tmp existe avant le renommage.
                let mut entrees = std::fs::read_dir(&dossier).into_iter().flatten().flatten();
                if entrees.any(|e| e.path().extension().is_some_and(|x| x == "json")) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
        let recu = reqwest::Client::new()
            .post(format!("{adresse}/v1/embeddings"))
            .header("content-type", "application/json")
            .body(envoye)
            .send()
            .await
            .expect("réponse du proxy");
        assert_eq!(recu.status(), 200);
        let rendu: serde_json::Value = recu.json().await.expect("corps JSON");
        assert_eq!(rendu, reponse);
    }

    let vue = backend.metriques().instantane();
    assert_eq!((vue.cache_appels, vue.cache_jetons), (1, 42));
}

/// La recherche prend sa place sur openweight-embeddings, jetons confirmés sur
/// l'usage. Pas de cache : la même question rappelle Albert.
#[tokio::test]
async fn une_recherche_compte_dans_la_fenetre_des_embeddings() {
    let serveur = MockServer::start().await;
    let reponse = serde_json::json!({
        "object": "list", "data": [],
        "usage": { "prompt_tokens": 8, "completion_tokens": 0, "total_tokens": 8 }
    });
    Mock::given(method("POST"))
        .and(path("/v1/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&reponse))
        .expect(2)
        .mount(&serveur)
        .await;
    let (adresse, backend) = proxy(&serveur).await;
    let dossier = std::env::temp_dir().join(format!("llm-proxy-cache-{}", uuid::Uuid::new_v4()));
    backend.activer_cache(dossier.clone());

    let corps = r#"{"collection_ids":[7],"query":"capitale de la Bretagne"}"#;
    for _ in 0..2 {
        let recu = reqwest::Client::new()
            .post(format!("{adresse}/v1/search"))
            .header("content-type", "application/json")
            .body(corps)
            .send()
            .await
            .expect("réponse du proxy");
        assert_eq!(recu.status(), 200);
    }

    let jetons = backend
        .instantane_sluicer()
        .fenetres
        .iter()
        .find(|fenetre| fenetre.charge.modele == "openweight-embeddings")
        .map(|fenetre| fenetre.charge.jetons);
    assert_eq!(jetons, Some(16));
    assert!(!dossier.exists());
}

/// Méthode, sous-chemin, requête et Content-Type arrivent tels quels chez Albert.
#[tokio::test]
async fn une_route_nue_repasse_la_requete() {
    let serveur = MockServer::start().await;
    Mock::given(method("PATCH"))
        .and(path("/v1/collections/7"))
        .and(query_param("force", "true"))
        .and(header("content-type", "application/json"))
        .and(header("authorization", "Bearer cle_de_test"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&serveur)
        .await;
    let (adresse, _) = proxy(&serveur).await;

    let recu = reqwest::Client::new()
        .patch(format!("{adresse}/v1/collections/7?force=true"))
        .header("content-type", "application/json")
        .body(r#"{"name":"cours"}"#)
        .send()
        .await
        .expect("réponse du proxy");

    assert_eq!(recu.status(), 204);
}

#[tokio::test]
async fn un_chemin_hors_table_rend_404() {
    let serveur = MockServer::start().await;
    let (adresse, _) = proxy(&serveur).await;

    let recu = reqwest::get(format!("{adresse}/v1/ocr"))
        .await
        .expect("réponse du proxy");

    assert_eq!(recu.status(), 404);
}

/// Pas de CORS sur l'état du compte et refus de toute requête qui porte Origin.
/// Les embeddings, eux, gardent le CORS du chat.
#[tokio::test]
async fn une_page_web_n_atteint_pas_les_collections() {
    let serveur = MockServer::start().await;
    let (adresse, _) = proxy(&serveur).await;
    let client = reqwest::Client::new();
    let preflight = |route: &str| {
        client
            .request(reqwest::Method::OPTIONS, format!("{adresse}{route}"))
            .header("origin", "https://site.example")
            .header("access-control-request-method", "DELETE")
            .send()
    };

    let acao = "access-control-allow-origin";
    let collections = preflight("/v1/collections").await.expect("réponse");
    assert!(collections.headers().get(acao).is_none());
    let recherche = preflight("/v1/search").await.expect("réponse");
    assert!(recherche.headers().get(acao).is_none());
    let embeddings = preflight("/v1/embeddings").await.expect("réponse");
    assert!(embeddings.headers().get(acao).is_some());

    let lecture = client
        .get(format!("{adresse}/v1/collections"))
        .header("origin", "https://site.example")
        .send()
        .await
        .expect("réponse");
    assert_eq!(lecture.status(), 403);
    let question = client
        .post(format!("{adresse}/v1/search"))
        .header("origin", "https://site.example")
        .body(r#"{"query":"x"}"#)
        .send()
        .await
        .expect("réponse");
    assert_eq!(question.status(), 403);
}

#[test]
fn un_chemin_avec_points_est_refuse() {
    assert!(chemin_sur("/v1/collections/7"));
    assert!(!chemin_sur("/v1/collections/../me/info"));
    assert!(!chemin_sur("/v1/collections/%2E%2e/me/info"));
}
