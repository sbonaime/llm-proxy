//! Les routes régulées : embeddings et recherche prennent leur place dans la
//! fenêtre et le cache épargne les appels répétés.

use super::{poster_json, proxy};
use crate::backend::albert_client::AlbertBackend;
use std::path::{Path, PathBuf};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Une réponse d'embeddings qui a coûté `jetons` jetons.
fn reponse_embeddings(jetons: u64) -> serde_json::Value {
    serde_json::json!({
        "object": "list", "data": [], "model": "openweight-embeddings",
        "usage": { "prompt_tokens": jetons, "completion_tokens": 0, "total_tokens": jetons }
    })
}

/// Ce que la fenêtre d'openweight-embeddings a compté.
fn jetons_des_embeddings(backend: &AlbertBackend) -> Option<u64> {
    backend
        .instantane_sluicer()
        .fenetres
        .iter()
        .find(|fenetre| fenetre.charge.modele == "openweight-embeddings")
        .map(|fenetre| fenetre.charge.jetons)
}

fn dossier_de_cache(backend: &AlbertBackend) -> PathBuf {
    let dossier = std::env::temp_dir().join(format!("llm-proxy-cache-{}", uuid::Uuid::new_v4()));
    backend.activer_cache(dossier.clone());
    dossier
}

/// L'écriture du cache part en tâche de fond : attend son entrée `.json`, le
/// `.tmp` existant avant le renommage.
async fn attendre_entree_du_cache(dossier: &Path) {
    for _ in 0..100 {
        let mut entrees = std::fs::read_dir(dossier).into_iter().flatten().flatten();
        let ecrite = entrees.any(|entree| {
            entree
                .path()
                .extension()
                .is_some_and(|extension| extension == "json")
        });
        if ecrite {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// Un embeddings sans TPM connu passe sans retenue et ses jetons entrent dans la fenêtre.
#[tokio::test]
async fn une_route_regulee_confirme_ses_jetons() {
    let serveur = MockServer::start().await;
    let requete = serde_json::json!({ "model": "openweight-embeddings", "input": "bonjour" });
    let reponse = reponse_embeddings(42);
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .and(body_json(&requete))
        .respond_with(ResponseTemplate::new(200).set_body_json(&reponse))
        .expect(1)
        .mount(&serveur)
        .await;
    let (adresse, backend) = proxy(&serveur).await;

    let recu = poster_json(
        &adresse,
        "/v1/embeddings",
        r#"{"model":"openweight-embeddings","input":"bonjour"}"#,
    )
    .await;

    assert_eq!(recu.status(), 200);
    let corps: serde_json::Value = recu.json().await.expect("corps JSON");
    assert_eq!(corps, reponse);
    assert_eq!(jetons_des_embeddings(&backend), Some(42));
}

/// Le même corps deux fois : Albert n'est appelé qu'une fois. Un octet de plus
/// le rappelle.
#[tokio::test]
async fn un_embeddings_repete_est_servi_du_cache() {
    let serveur = MockServer::start().await;
    let reponse = reponse_embeddings(42);
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&reponse))
        .expect(2)
        .mount(&serveur)
        .await;
    let (adresse, backend) = proxy(&serveur).await;
    let dossier = dossier_de_cache(&backend);

    let corps = r#"{"model":"openweight-embeddings","input":"bonjour"}"#;
    let espace = r#"{"model":"openweight-embeddings", "input":"bonjour"}"#;
    for (rang, envoye) in [corps, corps, espace].into_iter().enumerate() {
        if rang == 1 {
            attendre_entree_du_cache(&dossier).await;
        }
        let recu = poster_json(&adresse, "/v1/embeddings", envoye).await;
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
    let dossier = dossier_de_cache(&backend);

    let corps = r#"{"collection_ids":[7],"query":"capitale de la Bretagne"}"#;
    for _ in 0..2 {
        let recu = poster_json(&adresse, "/v1/search", corps).await;
        assert_eq!(recu.status(), 200);
    }

    assert_eq!(jetons_des_embeddings(&backend), Some(16));
    assert!(!dossier.exists());
}
