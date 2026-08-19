//! # Initialisation du logging et des traces OTLP
//!
//! Construit le subscriber `tracing` de tout le proxy : une couche console
//! toujours active et, si `OTLP_ENABLED=true`, une couche OpenTelemetry qui
//! exporte spans et événements vers un collecteur OTLP (Grafana Alloy,
//! Jaeger, collecteur OpenTelemetry...).
//!
//! L'intérêt de l'export : chaque requête HTTP ouvre un span racine (couche
//! `TraceLayer` posée dans `http::build_router`), et tous les événements déjà
//! émis par le proxy (pourcentage de contexte, corrections de tool calls,
//! retries 429) s'y rattachent. Le collecteur permet alors de lire une requête
//! complète comme une seule trace, au lieu de lignes de log séparées.
//!
//! Comme `RUST_LOG`, les variables `OTLP_ENABLED` et `OTLP_ENDPOINT` sont
//! lues ici directement (et non via `Config`) : le subscriber doit exister
//! avant le chargement de la configuration, pour que la bannière de version
//! et les erreurs de config soient déjà journalisées.
//!
//! Chaque couche porte son propre filtre :
//! - console : `RUST_LOG` (défaut `info`), comme historiquement ;
//! - OTLP : `info` fixe, pour que baisser la verbosité console
//!   (`RUST_LOG=warn`) ne coupe pas silencieusement l'export des traces.

pub(super) mod champs_console;
mod format_console;
pub mod journal_web;

use crate::config::{env_ou_defaut, parse_bool_env};
use champs_console::ChampsConsole;
use format_console::FormatConsole;
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::trace::SdkTracerProvider;
use opentelemetry_sdk::Resource;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

/// URL par défaut de réception des traces (HTTP/protobuf, port
/// conventionnel 4318). C'est l'URL complète, chemin inclus : elle est
/// transmise telle quelle à l'exporteur, contrairement à la variable
/// standard `OTEL_EXPORTER_OTLP_ENDPOINT` qui est une URL de base à
/// laquelle les SDK ajoutent eux-mêmes `/v1/traces`.
const OTLP_ENDPOINT_DEFAUT: &str = "http://127.0.0.1:4318/v1/traces";

/// Initialise le subscriber `tracing` global (console et, si activé, OTLP).
///
/// Ne fait jamais échouer le démarrage : si l'exporteur OTLP ne peut pas
/// être construit (URL malformée...), le proxy démarre avec les logs console
/// seuls et un avertissement. Un collecteur injoignable à l'exécution est de
/// toute façon toléré par l'exporteur (erreur d'export en arrière-plan).
///
/// Retourne le provider OTLP quand l'export est actif : `main` doit le
/// conserver et appeler [`arreter`] à l'extinction pour vider le tampon
/// d'export. `None` quand seuls les logs console sont actifs.
pub fn initialiser() -> Option<SdkTracerProvider> {
    // Filtre console : lit RUST_LOG (trace, debug, info, warn, error) ;
    // tombe sur `info` si la variable est absente ou invalide. Sans cet
    // EnvFilter, le filtre resterait figé à `info` et on ne pourrait pas
    // activer `debug` ou `trace` à chaud via le `.env`.
    let filtre_console =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    // Couche console. Deux formatteurs maison la gouvernent, chacun documenté
    // dans son module : `ChampsConsole` trie les champs du préfixe, pour que
    // les attributs normalisés destinés à l'export n'encombrent pas la ligne,
    // et `FormatConsole` dispose les éléments, notamment l'icône du message
    // qu'il remonte au contact du niveau. Les spans gardent tous leurs
    // attributs dans les deux cas : l'export OTLP reste complet.
    //
    // Les réglages `with_target`, `with_level` et `with_thread_ids` du
    // constructeur ne s'appliquent qu'au formatteur par défaut : ils seraient
    // sans effet ici, d'où leur absence.
    let console = tracing_subscriber::fmt::layer()
        .fmt_fields(ChampsConsole)
        .event_format(FormatConsole::default())
        .with_filter(filtre_console);

    // Couche du tampon web : mêmes formatteurs que la console, sans couleurs
    // et sans filtre `RUST_LOG`. Le niveau est figé à `info` : au-delà, le
    // proxy journalise les corps de requête et de réponse, que la page `/log`
    // n'a pas à publier. Voir `journal_web`.
    let tampon_web = tracing_subscriber::fmt::layer()
        .fmt_fields(ChampsConsole)
        .event_format(FormatConsole::default())
        .with_ansi(false)
        .with_writer(journal_web::EcrivainJournal)
        .with_filter(EnvFilter::new("info"));

    // Couche OTLP optionnelle. `Layer` est implémenté pour `Option<L>` :
    // un seul assemblage du subscriber couvre les deux cas.
    let (couche_otlp, provider, erreur_otlp) = construire_couche_otlp();

    // try_init : un second appel (tests d'intégration, par exemple) est
    // ignoré au lieu de paniquer.
    tracing_subscriber::registry()
        .with(couche_otlp)
        .with(tampon_web)
        .with(console)
        .try_init()
        .ok();

    // Les messages sur l'état de l'export sont émis après l'init, pour
    // passer par le subscriber tout juste posé.
    if let Some(erreur) = erreur_otlp {
        tracing::warn!(
            "⚠  Export OTLP désactivé (exporteur non construit) : {:#}",
            erreur
        );
    } else if provider.is_some() {
        tracing::info!(
            "📡 Export OTLP activé vers {}",
            env_ou_defaut("OTLP_ENDPOINT", OTLP_ENDPOINT_DEFAUT)
        );
    }

    provider
}

/// Couche OTLP en boîte : le type concret (couche + filtre) dépend de sa
/// position dans la pile du subscriber, `boxed()` évite de le nommer.
type CoucheOtlp = Box<dyn Layer<tracing_subscriber::Registry> + Send + Sync>;

/// Construit la couche OTLP si `OTLP_ENABLED=true`.
///
/// Retourne (couche, provider, erreur) : au plus un des deux derniers est
/// renseigné. Une erreur de construction (URL malformée...) est rapportée
/// sans interrompre le démarrage.
fn construire_couche_otlp() -> (
    Option<CoucheOtlp>,
    Option<SdkTracerProvider>,
    Option<anyhow::Error>,
) {
    if !parse_bool_env("OTLP_ENABLED", false) {
        return (None, None, None);
    }

    // Exporteur HTTP/protobuf vers le collecteur. Le client bloquant tourne
    // sur le thread dédié du batch processor, pas sur le runtime tokio.
    let exporteur = match opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_endpoint(env_ou_defaut("OTLP_ENDPOINT", OTLP_ENDPOINT_DEFAUT))
        .build()
    {
        Ok(exporteur) => exporteur,
        Err(erreur) => return (None, None, Some(erreur.into())),
    };

    // Le batch processor regroupe les spans en lots sur un thread dédié
    // avant envoi ; le Resource étiquette toutes les traces au nom du
    // service pour les distinguer dans le collecteur.
    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporteur)
        .with_resource(
            Resource::builder()
                .with_service_name(env!("CARGO_PKG_NAME"))
                .build(),
        )
        .build();

    // Filtre propre à l'export : `info` fixe, indépendant de RUST_LOG,
    // pour que baisser la verbosité console ne coupe pas les traces.
    let couche = tracing_opentelemetry::layer()
        .with_tracer(provider.tracer(env!("CARGO_PKG_NAME")))
        .with_filter(EnvFilter::new("info"))
        .boxed();

    (Some(couche), Some(provider), None)
}

/// Vide le tampon d'export et arrête proprement le provider OTLP.
///
/// Appelé par `main` après l'extinction propre du serveur (signal SIGINT ou
/// SIGTERM) : sans cet appel, les spans encore en lot au moment de l'arrêt
/// seraient perdus.
pub fn arreter(provider: Option<SdkTracerProvider>) {
    if let Some(provider) = provider {
        if let Err(erreur) = provider.shutdown() {
            // L'extinction est déjà engagée : on signale sans échouer.
            eprintln!("Arrêt du provider OTLP en erreur : {erreur}");
        }
    }
}
