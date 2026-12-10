//! Reprise du chargement des fenêtres de contexte quand Albert est indisponible
//! au démarrage.
//!
//! Régression : le proxy démarrait avant qu'Albert ne soit joignable, la table
//! restait vide et la seule reprise partait du chemin d'une requête de
//! conversation aboutie. Albert étant down, aucune requête n'aboutissait, donc
//! aucune reprise n'avait jamais lieu et il fallait relancer le proxy à la main.
//!
//! Les tests d'état de la table (verrouillage, délai, liste vide) vivent dans
//! [`super::super::fenetres_contexte`] ; ceux-ci vérifient que la boucle de fond
//! rappelle Albert quand il le faut et pas plus.

use super::super::AlbertBackend;
use crate::config::Config;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Une réponse `/v1/models` d'Albert, réduite à un modèle de conversation.
fn liste_modeles() -> serde_json::Value {
    serde_json::json!({
        "data": [{
            "id": "deepseek-v4-flash",
            "type": "text-generation",
            "aliases": ["openweight-code"],
            "max_context_length": 393_216,
        }]
    })
}

/// Config minimale visant le serveur de mock.
fn config_vers(uri: &str) -> Config {
    Config {
        proxy_host: "127.0.0.1".to_string(),
        proxy_port: 8080,
        proxy_api_key: None,
        albert_api_url: format!("{uri}/v1"),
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
        alias_modeles: std::collections::HashMap::new(),
        stream_enabled: true,
        albert_rpm: std::collections::HashMap::new(),
        spreader_enabled: false,
        spreader_message: false,
        spreader_lissage: 0,
        tpm_remise_cache: 80,
        proxy_nom: String::new(),
        max_tokens_plafond: 16_384,
        etat_persistant: false,
        retrait_tool_calls_vides: false,
        tool_call_id_rewrite: false,
        tool_user_bridge: false,
        correction_appels_texte: true,
        refus_dans_fenetre: false,
    }
}

/// Attend que la boucle de fond remplisse la table.
///
/// La cadence de reprise est ramenée à 50 ms en test (voir
/// `fenetres_contexte::DELAI_ENTRE_TENTATIVES`), quelques tours suffisent donc.
/// La borne évite qu'un échec se traduise par un test qui tourne sans fin.
async fn attendre_chargement(backend: &AlbertBackend) -> bool {
    for _ in 0..200 {
        if backend.fenetres.chargee() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// Albert refuse au démarrage puis se rétablit : la table doit se remplir seule,
/// sans redémarrage du proxy et sans la moindre requête de conversation.
#[tokio::test]
async fn la_table_se_remplit_apres_le_retour_d_albert() {
    let serveur = MockServer::start().await;

    // Albert down au moment du préchargement.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&serveur)
        .await;

    // Puis rétabli.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(liste_modeles()))
        .mount(&serveur)
        .await;

    let backend = AlbertBackend::new(config_vers(&serveur.uri())).expect("backend");
    backend.warm_context_lengths().await;

    // Le préchargement a échoué : rien ne doit être connu à cet instant.
    assert!(!backend.fenetres.chargee());

    assert!(
        attendre_chargement(&backend).await,
        "la reprise de fond n'a jamais rempli la table"
    );
    assert_eq!(
        backend.fenetres.instantane().len(),
        1,
        "le modèle déclaré par Albert doit apparaître après la reprise"
    );
}

/// Une passerelle qui répond 200 avec zéro modèle pendant qu'Albert redémarre ne
/// doit pas être prise pour un chargement abouti : la reprise doit continuer
/// jusqu'à la vraie liste.
#[tokio::test]
async fn une_liste_vide_ne_met_pas_fin_a_la_reprise() {
    let serveur = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": []})))
        .up_to_n_times(2)
        .mount(&serveur)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(liste_modeles()))
        .mount(&serveur)
        .await;

    let backend = AlbertBackend::new(config_vers(&serveur.uri())).expect("backend");
    backend.warm_context_lengths().await;

    assert!(!backend.fenetres.chargee());
    assert!(
        attendre_chargement(&backend).await,
        "la reprise s'est arrêtée sur une liste vide"
    );
}

/// Albert joignable au démarrage : la table est prête et n'est pas relue tant
/// qu'elle est récente.
#[tokio::test]
async fn une_table_recente_n_est_pas_relue() {
    let serveur = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(liste_modeles()))
        .expect(1) // Une seule interrogation : pas de relecture inutile.
        .mount(&serveur)
        .await;

    let backend = AlbertBackend::new(config_vers(&serveur.uri())).expect("backend");
    backend.warm_context_lengths().await;

    assert!(backend.fenetres.chargee());
    assert_eq!(
        backend.fenetres.fenetre_de("openweight-code"),
        Some(393_216)
    );

    // Laisse tourner la boucle plusieurs fois : `expect(1)`, vérifié à la fin
    // du test, échouerait si elle relisait.
    tokio::time::sleep(Duration::from_millis(500)).await;
}

/// Sans trafic, une table périmée se relit seule.
#[tokio::test]
async fn une_table_perimee_se_relit_sans_trafic() {
    let serveur = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(liste_modeles()))
        .up_to_n_times(1)
        .mount(&serveur)
        .await;

    // À la relecture, Albert déclare un autre modèle.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [{
                "id": "gemma-4-31b-it",
                "type": "image-text-to-text",
                "aliases": [],
                "max_context_length": 262_144,
            }]
        })))
        .mount(&serveur)
        .await;

    let backend = AlbertBackend::new(config_vers(&serveur.uri())).expect("backend");
    backend.warm_context_lengths().await;
    assert_eq!(backend.fenetres.fenetre_de("gemma-4-31b-it"), None);

    backend.fenetres.perimer();

    for _ in 0..200 {
        if backend.fenetres.fenetre_de("gemma-4-31b-it").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        backend.fenetres.fenetre_de("gemma-4-31b-it"),
        Some(262_144),
        "la table périmée n'a pas été relue"
    );
}
