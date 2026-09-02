//! # LLM Proxy - Point d'entrée principal
//!
//! Amorçage seulement : subscriber `tracing` d'abord, pour que les erreurs de
//! configuration soient journalisées, puis configuration, backends, pipeline
//! de correction et service jusqu'à SIGINT ou SIGTERM.
//!
//! Les endpoints vivent dans `http`.

mod backend;
mod config;
mod flux;
mod http;
mod interceptors;
mod metriques;
mod models;
mod paliers;
mod sluicer;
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

/// Ligne de version, celle de la bannière de démarrage.
fn ligne_version() -> String {
    format!(
        "llm-proxy v{} ({}, build {})",
        env!("CARGO_PKG_VERSION"),
        env!("GIT_SHA"),
        env!("BUILD_DATE"),
    )
}

/// Traite `--version` et `--help`, rend `false` s'il n'y a plus rien à faire.
///
/// Avant tout le reste : `llm-proxy --version` démarrait le proxy, le binaire
/// ignorant ses arguments, et échouait à prendre un port déjà tenu.
fn poursuivre_apres_arguments() -> bool {
    let Some(arg) = std::env::args().nth(1) else {
        return true;
    };
    match arg.as_str() {
        "-V" | "--version" => {
            println!("{}", ligne_version());
            false
        }
        "-h" | "--help" => {
            println!("{}", ligne_version());
            println!();
            println!("Usage : llm-proxy");
            println!();
            println!("Le proxy ne prend aucun argument. Il se règle par des");
            println!("variables d'environnement, lues dans le fichier .env de son");
            println!("répertoire de travail. Voir .env.example et documentation.pdf.");
            false
        }
        autre => {
            eprintln!("Argument inconnu : {autre}");
            eprintln!("Le proxy n'en attend aucun. `llm-proxy --help` pour en savoir plus.");
            std::process::exit(2);
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if !poursuivre_apres_arguments() {
        return Ok(());
    }

    // Charge `.env` AVANT d'initialiser le subscriber tracing. Le module
    // telemetry lit RUST_LOG, OTLP_ENABLED et OTLP_ENDPOINT depuis
    // l'environnement à sa création ; charger `.env` plus tard (par exemple
    // depuis Config::from_env) écrirait ces variables trop tard. Le chargement
    // de `.env` est donc la responsabilité de l'exécutable, fait ici une seule
    // fois avant tout le reste.
    // Le chemin est retenu pour que la page d'état affiche le fichier lu.
    if let Ok(chemin) = dotenvy::dotenv() {
        config::memoriser_fichier_config(chemin);
    }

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

    // Relève les plafonds TPM sur le compte, puis toutes les six heures.
    // Sans TPM_LIMITES=auto, ne fait rien.
    backend.surveiller_plafonds();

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

    if config.proxy_api_key.is_some() {
        info!("🔐 Jeton d'accès exigé sur l'API (PROXY_API_KEY)");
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
        proxy_api_key: config.proxy_api_key.clone(),
    };

    let app = http::build_router(state);

    let addr = format!("{}:{}", config.proxy_host, config.proxy_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    info!("🚀 Serveur démarré sur http://{}", addr);
    annoncer_routes(&config);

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

/// Liste les routes montées dans le journal de démarrage.
///
/// Écrite à la main, faute de pouvoir énumérer les routes d'un `Router` axum :
/// un test compare cette liste à celle du routeur.
fn annoncer_routes(config: &Config) {
    info!("   Routes disponibles:");
    info!("     POST /v1/chat/completions   (format OpenAI)");
    info!("     POST /v1/responses          (API Responses d'OpenAI)");
    info!("     POST /v1/messages           (format Anthropic / Claude Code)");
    info!("     POST /v1/messages/count_tokens  (estimation du nombre de tokens)");
    info!("     POST /v1/audio/transcriptions   (relais de la transcription audio)");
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
    info!("     GET  /api/v1/models         (même liste, sous le chemin d'Albert)");
    info!("     GET  /v1/me/info            (relais du compte Albert : plafonds)");
    info!("     GET  /v1/me/usage           (relais du compte Albert : consommation)");

    if !config.status_enabled {
        return;
    }
    // Adresse en dur sur le bouclage, et non celle d'écoute : ces pages refusent
    // tout pair non local, même quand PROXY_HOST ouvre l'écoute sur le réseau.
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

#[cfg(test)]
mod tests {
    /// L'annonce des routes au démarrage est écrite à la main : rien ne la relie
    /// au routeur et trois routes y ont déjà manqué. Les deux côtés sont donc
    /// lus à la source, faute de pouvoir énumérer les routes d'un `Router` axum.
    /// Même procédé que `les_pages_locales_ne_citent_que_des_routes_montees`.
    #[test]
    fn le_demarrage_annonce_toutes_les_routes_de_l_api() {
        const ROUTEUR: &str = include_str!("http/mod.rs");
        const DEMARRAGE: &str = include_str!("main.rs");

        // Seules les routes de l'API : celles des pages locales sont annoncées
        // à part, avec leur URL complète et leurs alimentations JSON
        // (`/status`, `/journal`, `/maj`) n'ont pas à figurer dans la liste.
        let debut = ROUTEUR.find("fn routes_api").expect("fn routes_api");
        let fin = ROUTEUR.find("fn routes_etat").expect("fn routes_etat");
        let corps = &ROUTEUR[debut..fin];

        // Sur `.route(` et non `.route("` : rustfmt renvoie le chemin à la ligne
        // dès que l'appel est trop long et les deux formes coexistent.
        let routes: Vec<&str> = corps
            .split(".route(")
            .skip(1)
            .map(|morceau| {
                let apres_guillemet = morceau.split_once('"').expect("chemin de route").1;
                apres_guillemet.split('"').next().expect("chemin de route")
            })
            .collect();

        // Sans ce garde-fou, une réécriture de `routes_api` qui changerait la
        // forme des appels viderait la boucle et le test passerait à vide.
        assert!(
            routes.len() >= 8,
            "extraction des routes cassée, {} trouvée(s)",
            routes.len()
        );

        for route in routes {
            assert!(
                DEMARRAGE.contains(&format!(" {}", route)),
                "le routeur monte {}, que l'annonce de démarrage ne cite pas",
                route
            );
        }
    }
}
