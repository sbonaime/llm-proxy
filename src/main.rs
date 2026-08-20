//! # LLM Proxy - Point d'entrée principal
//!
//! Amorçage seulement. Pose le subscriber `tracing` avant tout le reste, pour
//! que les erreurs de configuration soient elles-mêmes journalisées, charge la
//! configuration, construit le backend Albert, le pipeline de correction des
//! tool calls et le backend de passthrough Anthropic optionnel, puis sert
//! jusqu'à réception de SIGINT ou SIGTERM. Toute la logique des endpoints vit
//! dans le module `http` :
//! - `/v1/chat/completions` (format OpenAI) ;
//! - `/v1/responses` (API Responses d'OpenAI) ;
//! - `/v1/messages` (format Anthropic / Claude Code), avec passthrough optionnel ;
//! - `/v1/messages/count_tokens` ;
//! - `/v1/models` (découverte des modèles Albert).

mod anthropic_streaming;
mod backend;
mod config;
mod flux;
mod http;
mod interceptors;
mod metriques;
mod models;
mod paliers;
mod streaming;
mod telemetry;
mod translate;
mod utils;

use backend::albert_client::AlbertBackend;
use backend::anthropic_client::AnthropicBackend;
use config::Config;
use http::AppState;
use interceptors::{
    tool_call_args_repair::ToolCallArgsRepairInterceptor,
    tool_call_fixer::ToolCallFixerInterceptor, tool_call_sanitizer::ToolCallSanitizerInterceptor,
    traits::InterceptorPipeline,
};
use std::sync::Arc;
use tracing::info;

/// Délai de grâce (en secondes) accordé aux requêtes en cours après un signal
/// d'arrêt. Au-delà, le processus sort en forçant, pour ne pas rester bloqué
/// par une connexion en streaming qui ne se ferme jamais (auquel cas systemd
/// finirait par envoyer un SIGKILL après `TimeoutStopSec`).
const GRACE_SHUTDOWN_SECS: u64 = 10;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Charge `.env` AVANT d'initialiser le subscriber tracing. Le module
    // telemetry lit RUST_LOG, OTLP_ENABLED et OTLP_ENDPOINT depuis
    // l'environnement à sa création ; charger `.env` plus tard (par exemple
    // depuis Config::from_env) écrirait ces variables trop tard. Le chargement
    // de `.env` est donc la responsabilité de l'exécutable, fait ici une seule
    // fois avant tout le reste.
    dotenvy::dotenv().ok();

    // Initialise les logs console et, si `OTLP_ENABLED=true`, l'export des
    // traces vers le collecteur. Le provider retourné doit vivre jusqu'à
    // l'extinction pour que les derniers spans soient exportés.
    let provider_otlp = telemetry::initialiser();

    info!(
        "🚀 llm-proxy v{} ({}, build {})",
        env!("CARGO_PKG_VERSION"),
        env!("GIT_SHA"),
        env!("BUILD_DATE"),
    );

    let config = Config::from_env()?;

    info!("✅ Configuration chargée avec succès");
    info!("   Proxy: {}:{}", config.proxy_host, config.proxy_port);
    info!("   Backend: {}", config.albert_api_url);

    let backend = AlbertBackend::new(config.clone())?;

    // Précharge les fenêtres de contexte des modèles (pour afficher le
    // pourcentage de contexte utilisé dans les logs). Non bloquant : en cas
    // d'échec, les logs omettent simplement le pourcentage.
    backend.warm_context_lengths().await;

    // Avertit si TPM_LIMITES ne correspond plus aux plafonds du compte. En
    // tâche de fond : c'est un contrôle, pas une condition de démarrage.
    let controle_limites = backend.clone();
    tokio::spawn(async move { controle_limites.verifier_limites_tpm().await });

    // Ordre du pipeline :
    //   1. ToolCallFixer convertit les tool_calls XML (parser proxy) en JSON.
    //   2. ToolCallSanitizer filtre les tool_calls natifs Albert dont le name
    //      est corrompu (parser greedy côté vLLM sur du markdown). Placé après
    //      le fixer pour aussi sanitiser ce que le fixer a pu générer.
    //   3. ToolCallArgsRepair rétablit un JSON valide dans les arguments des
    //      tool_calls natifs (troncature, virgule surnuméraire). En dernier :
    //      inutile de réparer les arguments d'un tool call que le sanitizer
    //      va écarter.
    let pipeline = Arc::new(
        InterceptorPipeline::new()
            .add(ToolCallFixerInterceptor::new())
            .add(ToolCallSanitizerInterceptor::new())
            .add(ToolCallArgsRepairInterceptor::new()),
    );

    // Passthrough Anthropic optionnel : présent seulement si activé et si une
    // clé Anthropic est configurée. Sinon, tout /v1/messages passe par Albert.
    if config.stream_enabled {
        info!("🌊 Relais du flux activé : les réponses partent au fil de l'eau");
    } else {
        info!("🧱 Relais du flux désactivé (STREAM_ENABLED=false) : réponses complètes");
    }

    let passthrough = AnthropicBackend::new(&config)?;
    if passthrough.is_some() {
        info!(
            "↪  Passthrough Anthropic activé : modèles '{}*' relayés vers {}",
            config.passthrough_prefix, config.anthropic_api_url
        );
    }

    let state = AppState {
        backend,
        pipeline,
        passthrough,
        passthrough_prefix: config.passthrough_prefix.to_lowercase(),
        paliers: config.paliers.clone(),
        status_enabled: config.status_enabled,
        proxy_nom: config.proxy_nom.clone(),
        stream_enabled: config.stream_enabled,
        anthropic_modeles_prefixe: config.anthropic_modeles_prefixe,
    };

    let app = http::build_router(state);

    let addr = format!("{}:{}", config.proxy_host, config.proxy_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    info!("🚀 Serveur démarré sur http://{}", addr);
    info!("   Routes disponibles:");
    info!("     POST /v1/chat/completions   (format OpenAI)");
    info!("     POST /v1/responses          (API Responses d'OpenAI)");
    info!("     POST /v1/messages           (format Anthropic / Claude Code)");
    info!("     POST /v1/messages/count_tokens  (estimation du nombre de tokens)");
    // Annoncé dans les deux cas : le préfixe décide si Claude Code voit les
    // modèles ou non.
    let prefixe = if config.anthropic_modeles_prefixe {
        "avec"
    } else {
        "sans"
    };
    info!(
        "     GET  /v1/models             (découverte des modèles Albert, {} préfixe anthropic)",
        prefixe
    );

    // Adresse en dur sur le bouclage, et non `addr` : ces pages refusent
    // tout pair non local, même quand PROXY_HOST ouvre l'écoute sur le réseau.
    // Afficher l'adresse d'écoute enverrait alors l'utilisateur sur une URL
    // qui lui répondrait 403.
    if config.status_enabled {
        info!(
            "     GET  http://127.0.0.1:{}/       (page d'état, interface locale)",
            config.proxy_port
        );
        info!(
            "     GET  http://127.0.0.1:{}/chat   (bac à sable, interface locale)",
            config.proxy_port
        );
        info!(
            "     GET  http://127.0.0.1:{}/log    (journal en direct, interface locale)",
            config.proxy_port
        );
    }

    // L'extinction propre sur SIGINT/SIGTERM est indispensable à l'export
    // OTLP : sans elle, axum::serve ne retourne jamais et le tampon de spans
    // (jusqu'à 5 s de requêtes, les dernières avant l'arrêt) serait perdu à
    // chaque `systemctl stop` ou Ctrl-C.
    // `into_make_service_with_connect_info` transmet l'adresse du pair aux
    // handlers. La page d'état s'en sert pour n'accepter que l'interface
    // locale, quelle que soit la valeur de PROXY_HOST.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        signal_extinction().await;
        // Signal reçu : on arme un délai de grâce. Si les connexions en
        // cours (par exemple un streaming qui ne se ferme pas) dépassent ce
        // délai, on force la sortie plutôt que de laisser systemd envoyer un
        // SIGKILL après TimeoutStopSec.
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_secs(GRACE_SHUTDOWN_SECS)).await;
            tracing::warn!(
                "Arrêt gracieux dépassé ({}s), sortie forcée.",
                GRACE_SHUTDOWN_SECS
            );
            std::process::exit(0);
        });
    })
    .await?;

    info!("🛑 Serveur arrêté, export des derniers spans OTLP...");
    telemetry::arreter(provider_otlp);

    Ok(())
}

/// Résout quand un signal d'arrêt est reçu : SIGINT (Ctrl-C) partout,
/// SIGTERM en plus sous Unix (c'est le signal d'arrêt de systemd).
async fn signal_extinction() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(sigterm) => sigterm,
            Err(_) => {
                // Impossible d'écouter SIGTERM : on retombe sur Ctrl-C seul.
                tokio::signal::ctrl_c().await.ok();
                return;
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = sigterm.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await.ok();
    }
}
