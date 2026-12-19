//! # Amorçage du proxy
//!
//! Une fonction par étape : arguments, état applicatif, annonce des routes,
//! service jusqu'au signal d'arrêt. `main` ne fait que les enchaîner.

use crate::backend::albert_client::AlbertBackend;
use crate::backend::anthropic_client::AnthropicBackend;
use crate::config::Config;
use crate::http::{AppState, ALIAS_MODELE_ALBERT};
use crate::interceptors::{
    tool_call_args_repair::ToolCallArgsRepairInterceptor,
    tool_call_fixer::ToolCallFixerInterceptor, tool_call_sanitizer::ToolCallSanitizerInterceptor,
    traits::InterceptorPipeline,
};
use anyhow::Result;
use axum::Router;
use std::collections::HashMap;
use std::sync::Arc;
use tracing::info;

/// Délai de grâce accordé aux requêtes en cours après un signal d'arrêt. Au-delà
/// le processus sort en forçant, plutôt que de rester bloqué par un flux qui ne
/// se ferme jamais et de finir en SIGKILL.
const GRACE_SHUTDOWN_SECS: u64 = 10;

/// Monte les intercepteurs de réponse.
///
/// L'ordre compte : le fixer convertit les appels d'outil écrits dans le texte,
/// le sanitizer filtre les noms corrompus, y compris ceux que le fixer vient de
/// produire ; la réparation d'arguments ne travaille que sur ce qui reste.
fn construire_pipeline(corriger_appels_texte: bool) -> InterceptorPipeline {
    let mut pipeline = InterceptorPipeline::new();
    if corriger_appels_texte {
        pipeline = pipeline.add(ToolCallFixerInterceptor::new());
    } else {
        // ponytail: en flux, le portillon retient encore ce texte jusqu'à la fin.
        info!("🔧 Correction des appels d'outil écrits dans le texte coupée");
    }
    pipeline
        .add(ToolCallSanitizerInterceptor::new())
        .add(ToolCallArgsRepairInterceptor::new())
}

/// Ligne de version, celle de la bannière de démarrage.
fn ligne_version() -> String {
    format!(
        "llm-proxy v{} ({}, build {})",
        env!("CARGO_PKG_VERSION"),
        env!("GIT_SHA"),
        env!("BUILD_DATE"),
    )
}

/// Traite `--version`, `--help` et `--key`, rend `false` s'il n'y a plus rien
/// à faire.
/// Avant tout le reste : `llm-proxy --version` démarrait le proxy et échouait à
/// prendre un port déjà tenu.
pub fn poursuivre_apres_arguments() -> bool {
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
            println!("Usage : llm-proxy [--key]");
            println!();
            println!("Le proxy se règle par des variables d'environnement, lues");
            println!("dans le fichier .env de son répertoire de travail. Voir");
            println!(".env.example et documentation.pdf.");
            println!();
            println!("  --key  affiche la clé Albert en clair, même encodée.");
            false
        }
        "--key" => {
            // Même lecture qu'au démarrage : .env du répertoire, puis environnement.
            let _ = dotenvy::dotenv();
            match crate::config::lire_cle_albert() {
                Ok(cle) => {
                    println!("{cle}");
                    false
                }
                Err(erreur) => {
                    eprintln!("{erreur:#}");
                    std::process::exit(1);
                }
            }
        }
        autre => {
            eprintln!("Argument inconnu : {autre}");
            eprintln!("`llm-proxy --help` pour en savoir plus.");
            std::process::exit(2);
        }
    }
}

/// Signale un palier ou un alias qui vise un modèle inconnu d'Albert, sinon
/// on ne le voit qu'au premier 404.
fn verifier_modeles<'a>(
    backend: &AlbertBackend,
    reglage: &str,
    modeles: impl IntoIterator<Item = &'a str>,
) {
    let connus = backend.instantane_fenetres();
    if connus.is_empty() {
        return; // Rien à comparer : /v1/models dit déjà qu'Albert n'a pas répondu.
    }

    let declares: Vec<&str> = connus
        .iter()
        .flat_map(|modele| {
            std::iter::once(modele.nom.as_str())
                .chain(modele.autres_noms.iter().map(String::as_str))
        })
        .collect();

    for modele in modeles {
        if !declares.contains(&modele) {
            tracing::warn!(
                "⚠  {} réglé sur {}, qu'Albert ne déclare pas : 404 au \
                 premier appel. Modèles servis : {}",
                reglage,
                modele,
                connus
                    .iter()
                    .filter(|m| m.conversation)
                    .map(|m| m.nom.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
}

/// Alias qui ne marcheront pas : préfixe écrit dans la variable ou nom pris
/// par le passthrough.
fn anomalies_alias(
    alias: &HashMap<String, String>,
    prefixe_passthrough: Option<&str>,
) -> Vec<String> {
    let mut anomalies = Vec::new();
    for (nom, modele) in alias {
        if nom.starts_with(ALIAS_MODELE_ALBERT) || modele.starts_with(ALIAS_MODELE_ALBERT) {
            anomalies.push(format!(
                "{nom}={modele} : retirer {ALIAS_MODELE_ALBERT}, le proxy l'enlève de lui-même"
            ));
        }
        if let Some(debut) = prefixe_passthrough {
            if nom.to_lowercase().starts_with(debut) {
                anomalies.push(format!(
                    "{nom} commence par {debut} : le passthrough l'envoie à Anthropic"
                ));
            }
        }
    }
    anomalies.sort();
    anomalies
}

/// Liste les alias au démarrage et signale ceux qui ne marcheront pas.
fn annoncer_alias(config: &Config, passthrough_actif: bool) {
    if config.alias_modeles.is_empty() {
        return;
    }

    let mut paires: Vec<String> = Vec::new();
    for (nom, modele) in &config.alias_modeles {
        paires.push(format!("{modele}:{nom}"));
    }
    paires.sort();
    info!(
        "🔀 Alias de modèles (ALIAS_MODELES) : {}",
        paires.join(", ")
    );

    let prefixe = config.passthrough_prefix.to_lowercase();
    let prefixe_passthrough = passthrough_actif.then_some(prefixe.as_str());
    for anomalie in anomalies_alias(&config.alias_modeles, prefixe_passthrough) {
        tracing::warn!("⚠  ALIAS_MODELES : {anomalie}");
    }
}

/// Monte les backends et le pipeline de correction, puis rend l'état partagé par
/// tous les handlers.
pub async fn construire_etat(config: &Config) -> Result<AppState> {
    let backend = AlbertBackend::new(config.clone())?;

    // Précharge les fenêtres de contexte des modèles, pour le pourcentage de
    // contexte dans les logs. Non bloquant : un échec ne coûte que ce chiffre.
    backend.warm_context_lengths().await;

    // La liste chargée, on peut dire si un palier ou un alias vise un modèle disparu.
    verifier_modeles(&backend, "Palier", config.paliers.modeles());
    verifier_modeles(
        &backend,
        "Alias",
        config.alias_modeles.values().map(String::as_str),
    );

    // Relève les plafonds du compte, puis toutes les six heures.
    backend.surveiller_plafonds();

    let pipeline = Arc::new(construire_pipeline(config.correction_appels_texte));

    if config.stream_enabled {
        info!("🌊 Relais du flux activé : les réponses partent au fil de l'eau");
    } else {
        info!("🧱 Relais du flux désactivé (STREAM_ENABLED=false) : réponses complètes");
    }

    // Passthrough Anthropic optionnel : présent seulement si activé et si une
    // clé Anthropic est configurée. Sinon, tout /v1/messages passe par Albert.
    let passthrough = AnthropicBackend::new(config)?;
    if passthrough.is_some() {
        info!(
            "↪  Passthrough Anthropic activé : modèles '{}*' relayés vers {}",
            config.passthrough_prefix, config.anthropic_api_url
        );
    }

    if config.proxy_api_key.is_some() {
        info!("🔐 Jeton d'accès exigé sur l'API (PROXY_API_KEY)");
    }

    annoncer_alias(config, passthrough.is_some());

    Ok(AppState {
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
    })
}

/// Liste les routes montées dans le journal de démarrage. Écrite à la main,
/// faute de pouvoir énumérer les routes d'un `Router` axum : un test compare
/// cette liste à celle du routeur.
pub fn annoncer_routes(config: &Config) {
    info!("   Routes disponibles:");
    info!("     POST /v1/chat/completions   (format OpenAI)");
    info!("     POST /v1/responses          (API Responses d'OpenAI)");
    info!("     POST /v1/messages           (format Anthropic / Claude Code)");
    info!(
        "     POST /v1/messages/count_tokens  (format Anthropic, estimation du nombre de tokens)"
    );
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
    info!("{}", "     GET  /v1/models/{*nom}      (un seul modèle)");
    info!("     GET  /api/v1/models         (même liste, sous le chemin d'Albert)");
    info!("     GET  /v1/me, /v1/me/info    (relais du compte Albert : titulaire)");
    info!("     GET  /v1/limits             (relais du compte Albert : plafonds)");
    info!("     GET  /v1/usage, /v1/me/usage  (relais du compte Albert : consommation)");
    info!("     GET  /proxy/attente         (attentes de quota sur un modèle)");
    info!("     POST /v1/embeddings, /v1/rerank  (relais Albert, régulés)");
    info!("     POST /v1/search             (relais Albert, régulé, sans CORS)");
    info!("     *    /v1/collections, /v1/documents  (relais Albert, sans CORS)");

    if !config.status_enabled {
        return;
    }
    // Adresse en dur sur le bouclage et non celle d'écoute : ces pages refusent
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

/// Sert jusqu'au signal d'arrêt. L'extinction propre est indispensable à
/// l'export OTLP ; `connect_info` transmet l'adresse du pair, dont les pages
/// locales se servent pour filtrer.
pub async fn servir(app: Router, listener: tokio::net::TcpListener) -> Result<()> {
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        signal_extinction().await;
        // Signal reçu : délai de grâce armé. Passé ce délai on force la sortie,
        // plutôt que de laisser systemd envoyer un SIGKILL.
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

#[cfg(test)]
mod tests {
    use super::anomalies_alias;
    use std::collections::HashMap;

    #[test]
    fn anomalies_alias_signale_le_prefixe_et_le_passthrough() {
        let alias = |paires: &[(&str, &str)]| -> HashMap<String, String> {
            paires
                .iter()
                .map(|(nom, modele)| (nom.to_string(), modele.to_string()))
                .collect()
        };
        assert!(
            anomalies_alias(&alias(&[("flash", "deepseek-v4-flash")]), Some("claude")).is_empty()
        );
        assert_eq!(
            anomalies_alias(
                &alias(&[("anthropic-albert/flash", "deepseek-v4-flash")]),
                None
            )
            .len(),
            1
        );
        assert_eq!(
            anomalies_alias(
                &alias(&[("flash", "anthropic-albert/deepseek-v4-flash")]),
                None
            )
            .len(),
            1
        );
        // Capté seulement si le passthrough est actif.
        assert!(anomalies_alias(&alias(&[("Claude-flash", "deepseek-v4-flash")]), None).is_empty());
        assert_eq!(
            anomalies_alias(
                &alias(&[("Claude-flash", "deepseek-v4-flash")]),
                Some("claude")
            )
            .len(),
            1
        );
    }

    #[test]
    fn la_correction_des_appels_texte_se_coupe() {
        let reponse = || -> crate::models::openai::ChatCompletionResponse {
            serde_json::from_value(serde_json::json!({
                "id": "x", "object": "chat.completion", "created": 1, "model": "m",
                "choices": [{
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": "<tool_call>\n<function=lire>\n</function>\n</tool_call>"
                    },
                    "finish_reason": "stop"
                }]
            }))
            .expect("réponse de test")
        };
        let outils = ["lire".to_string()];

        let corrigee = super::construire_pipeline(true)
            .apply(reponse(), &outils)
            .expect("pipeline");
        assert!(corrigee.reponse.choices[0].message.tool_calls.is_some());

        let intacte = super::construire_pipeline(false)
            .apply(reponse(), &outils)
            .expect("pipeline");
        assert!(intacte.reponse.choices[0].message.tool_calls.is_none());
    }

    /// L'annonce des routes est écrite à la main et trois routes y ont déjà
    /// manqué. Les deux côtés sont donc lus à la source, faute de pouvoir
    /// énumérer les routes d'un `Router` axum.
    #[test]
    fn le_demarrage_annonce_toutes_les_routes_de_l_api() {
        const ROUTEUR: &str = include_str!("http/routeur.rs");
        const DEMARRAGE: &str = include_str!("demarrage.rs");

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
