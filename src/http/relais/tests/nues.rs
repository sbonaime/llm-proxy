//! Les routes nues du compte Albert : relayées telles quelles, fermées aux
//! pages web et aux chemins qui sortiraient de la table.

use super::super::chemin_sur;
use super::proxy;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ORIGINE_TIERCE: &str = "https://site.example";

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

/// Le corps repart tel quel, CORS ouvert comme sur `/v1/me`.
#[tokio::test]
async fn les_limites_du_compte_sont_relayees() {
    let corps = r#"{"object":"list","data":[{"router_id":337,"model":"gpt-oss-120b"}]}"#;
    let serveur = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/limits"))
        .and(header("authorization", "Bearer cle_de_test"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(corps, "application/json"))
        .mount(&serveur)
        .await;
    let (adresse, _) = proxy(&serveur).await;

    let recu = reqwest::get(format!("{adresse}/v1/limits"))
        .await
        .expect("réponse du proxy");

    assert_eq!(recu.status(), 200);
    assert_eq!(recu.text().await.expect("corps"), corps);
    assert!(cors_accorde(&adresse, "/v1/limits").await);
}

/// Le modèle se demande sous n'importe lequel de ses noms, barre oblique et
/// préfixe compris.
#[tokio::test]
async fn un_modele_se_lit_seul() {
    let serveur = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"data":[{"id":"gpt-oss-120b","type":"text-generation",
                "aliases":["openweight-large","openai/gpt-oss-120b"]}]}"#,
            "application/json",
        ))
        .mount(&serveur)
        .await;
    let (adresse, _) = proxy(&serveur).await;

    for nom in [
        "openweight-large",
        "gpt-oss-120b",
        "openai/gpt-oss-120b",
        "openai%2Fgpt-oss-120b",
        "anthropic-albert/openweight-large",
    ] {
        let recu = reqwest::get(format!("{adresse}/v1/models/{nom}"))
            .await
            .expect("réponse du proxy");
        assert_eq!(recu.status(), 200, "{nom}");
        let modele: serde_json::Value = recu.json().await.expect("JSON");
        assert_eq!(modele["id"], "anthropic-albert/openweight-large", "{nom}");
    }

    let inconnu = reqwest::get(format!("{adresse}/v1/models/inconnu"))
        .await
        .expect("réponse du proxy");
    assert_eq!(inconnu.status(), 404);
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

/// Vrai si le préflight d'une page tierce reçoit un en-tête CORS sur cette route.
async fn cors_accorde(adresse: &str, route: &str) -> bool {
    let reponse = reqwest::Client::new()
        .request(reqwest::Method::OPTIONS, format!("{adresse}{route}"))
        .header("origin", ORIGINE_TIERCE)
        .header("access-control-request-method", "DELETE")
        .send()
        .await
        .expect("réponse");
    reponse
        .headers()
        .get("access-control-allow-origin")
        .is_some()
}

/// Pas de CORS sur l'état du compte, les embeddings gardent celui du chat.
#[tokio::test]
async fn le_cors_reste_ferme_sur_le_compte() {
    let serveur = MockServer::start().await;
    let (adresse, _) = proxy(&serveur).await;

    assert!(!cors_accorde(&adresse, "/v1/collections").await);
    assert!(!cors_accorde(&adresse, "/v1/search").await);
    assert!(cors_accorde(&adresse, "/v1/embeddings").await);
}

/// Toute requête du compte qui porte Origin est refusée.
#[tokio::test]
async fn une_page_web_n_atteint_pas_les_collections() {
    let serveur = MockServer::start().await;
    let (adresse, _) = proxy(&serveur).await;
    let client = reqwest::Client::new();

    let lecture = client
        .get(format!("{adresse}/v1/collections"))
        .header("origin", ORIGINE_TIERCE)
        .send()
        .await
        .expect("réponse");
    assert_eq!(lecture.status(), 403);

    let question = client
        .post(format!("{adresse}/v1/search"))
        .header("origin", ORIGINE_TIERCE)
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
