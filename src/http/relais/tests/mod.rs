//! Le relais de bout en bout : un faux Albert, le vrai routeur sur un port local.
//!
//! Ce fichier monte le proxy de test ; `regulees` couvre les routes qui passent
//! par le régulateur, `nues` celles du compte Albert.

mod nues;
mod regulees;

use crate::backend::albert_client::AlbertBackend;
use crate::config::Config;
use crate::http::{build_router, AppState};
use crate::interceptors::traits::InterceptorPipeline;
use std::sync::Arc;
use wiremock::MockServer;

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

/// Envoie un corps JSON écrit à la main, octet pour octet.
async fn poster_json(adresse: &str, route: &str, corps: &'static str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{adresse}{route}"))
        .header("content-type", "application/json")
        .body(corps)
        .send()
        .await
        .expect("réponse du proxy")
}
