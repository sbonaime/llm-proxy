//! # LLM Proxy - Point d'entrée principal
//!
//! Enchaîne les étapes d'amorçage, qui vivent dans [`demarrage`] : subscriber
//! `tracing` d'abord, pour que les erreurs de configuration soient
//! journalisées, puis configuration, backends, routeur et service.

mod backend;
mod config;
mod demarrage;
mod flux;
mod http;
mod interceptors;
mod metriques;
mod models;
mod paliers;
mod persistance;
mod sluicer;
mod streaming;
mod telemetry;
mod translate;
mod utils;

use config::Config;
use tracing::info;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if !demarrage::poursuivre_apres_arguments() {
        return Ok(());
    }

    // Charge `.env` AVANT d'initialiser le subscriber tracing : telemetry lit
    // RUST_LOG, OTLP_ENABLED et OTLP_ENDPOINT dans l'environnement à sa
    // création. Le chemin est retenu pour que la page d'état l'affiche.
    let erreur_env = match dotenvy::dotenv() {
        Ok(chemin) => {
            config::memoriser_fichier_config(chemin);
            None
        }
        Err(erreur) if erreur.not_found() => None,
        Err(erreur) => Some(erreur),
    };

    // Logs console et, si `OTLP_ENABLED=true`, export des traces. Le provider
    // rendu doit vivre jusqu'à l'extinction, pour les derniers spans.
    let provider_otlp = telemetry::initialiser();

    info!(
        "🚀 llm-proxy v{} ({}, build {})",
        env!("CARGO_PKG_VERSION"),
        env!("GIT_SHA"),
        env!("BUILD_DATE"),
    );

    // dotenvy s'arrête à la première ligne illisible et ignore la suite.
    if let Some(erreur) = erreur_env {
        tracing::warn!(
            "⚠  .env : {erreur}. Lignes suivantes ignorées ; une valeur avec des espaces se met entre guillemets."
        );
    }

    let config = Config::from_env()?;
    if config::parse_bool_env("ALBERT_API_KEY_CRYPT", false) {
        config::encoder_dans_env();
    }
    info!("✅ Configuration chargée avec succès");
    info!("   Proxy: {}:{}", config.proxy_host, config.proxy_port);
    info!("   Backend: {}", config.albert_api_url);

    let state = demarrage::construire_etat(&config).await?;
    // Avant l'ouverture du port : la page ne montre jamais un compte à zéro.
    let backend = state.backend.clone();
    let etat_json = persistance::demarrer(&backend);
    let app = http::build_router(state);

    let addr = format!("{}:{}", config.proxy_host, config.proxy_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!("🚀 Serveur démarré sur http://{}", addr);
    demarrage::annoncer_routes(&config);

    demarrage::servir(app, listener).await?;

    // La minute de quota part en premier : le prochain démarrage la reprend.
    persistance::ecrire_fenetre(&backend);
    if let Some(chemin) = &etat_json {
        persistance::ecrire_ou_signaler(&backend, chemin);
    }
    info!("🛑 Serveur arrêté, export des derniers spans OTLP...");
    telemetry::arreter(provider_otlp);

    Ok(())
}
