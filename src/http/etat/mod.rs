//! # Pages locales du proxy
//!
//! Expose ce que le proxy sait de lui-même : version, durée de fonctionnement,
//! modèles connus, consommation par modèle et état de la résilience 429. Deux
//! routes, `GET /status` qui renvoie du JSON et `GET /` qui sert une page HTML
//! autonome lisant ce JSON.
//!
//! Une troisième, `GET /chat`, sert un bac à sable : de quoi envoyer un message
//! au proxy depuis le navigateur, sans écrire de JSON ni exposer la clé Albert,
//! pour vérifier une installation en quelques secondes.
//!
//! Une quatrième, `GET /log`, montre les dernières lignes du journal, qu'elle
//! lit sur `GET /journal`. Elle vaut là où le journal du service n'est pas
//! consultable : la tâche planifiée Windows n'écrit sa sortie nulle part, et
//! une machine sans terminal sous la main n'offre pas `journalctl`. Le tampon
//! et sa borne de niveau vivent dans `telemetry::journal_web`.
//!
//! ## Deux protections, pour deux menaces distinctes
//!
//! La première est la **garde sur le bouclage** : la route refuse tout pair
//! dont l'adresse n'est pas locale. Elle vaut même si `PROXY_HOST` est ouvert
//! sur le réseau, puisque la vérification porte sur l'adresse réelle du
//! client et non sur l'interface d'écoute. Elle écarte le réseau local.
//!
//! La seconde est l'**absence de CORS** sur ces routes. Elle ne fait pas
//! double emploi avec la première : une page web ouverte dans le navigateur de
//! l'utilisateur s'adresse elle aussi au bouclage, et la garde la laisserait
//! donc passer. C'est l'absence d'en-tête `Access-Control-Allow-Origin` qui
//! empêche cette page de lire la réponse. Le reste du proxy conserve son CORS
//! permissif, ces routes en sont simplement tenues à l'écart (voir
//! `super::build_router`).
//!
//! Ni l'une ni l'autre ne remplace la seconde, et la page reste en lecture
//! seule : aucune route n'agit sur le proxy, redémarrage compris. `systemctl
//! --user restart llm-proxy` fait déjà ce travail, sans ouvrir de surface.

mod assemblage;

use assemblage::{chat_assemblee, log_assemblee, page_assemblee};
use super::AppState;
use axum::{
    extract::{ConnectInfo, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::net::SocketAddr;

/// Renvoie la réponse de refus si le pair n'est pas sur l'interface locale, et
/// `None` s'il peut être servi.
///
/// La comparaison porte sur l'adresse du pair, pas sur celle d'écoute : un
/// proxy exposé par `PROXY_HOST=0.0.0.0` continue donc de réserver ces routes
/// à la machine elle-même.
pub(super) fn refus_hors_bouclage(pair: SocketAddr) -> Option<Response> {
    if pair.ip().is_loopback() {
        return None;
    }

    tracing::warn!(
        "🚫 Page d'état refusée à {} : réservée à l'interface locale",
        pair.ip()
    );
    Some(
        (
            StatusCode::FORBIDDEN,
            "Page d'état réservée à l'interface locale.\n",
        )
            .into_response(),
    )
}

/// Handler de `GET /status` : l'état du proxy en JSON.
pub(super) async fn status_handler(
    State(state): State<AppState>,
    ConnectInfo(pair): ConnectInfo<SocketAddr>,
) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }

    let corps = CorpsStatus {
        proxy: json!({
            "version": env!("CARGO_PKG_VERSION"),
            "commit": env!("GIT_SHA"),
            "compile_le": env!("BUILD_DATE"),
            "nom": state.proxy_nom,
        }),
        backend: json!({
            "url": state.backend.url_backend(),
            "retry_actif": state.backend.retry_actif(),
        }),
        // Réglages en vigueur, tels que la configuration les a fixés au
        // démarrage. Aucune clé ici, ni entière ni tronquée : la route est
        // locale, mais une capture d'écran voyage.
        config: json!({
            "flux": state.stream_enabled,
            "prefixe_modeles": state.anthropic_modeles_prefixe,
            "passthrough": state.passthrough.is_some(),
            "repli_defaut": state.paliers.defaut().modele,
            "raisonnement": state.paliers.defaut().raisonnement.to_string(),
            "timeout_secs": state.backend.timeout_secs(),
        }),
        // Dénominateur des jauges de quota. Nul, la page n'en affiche aucune.
        tpm_plafond: json!(state.backend.tpm_plafond()),
        throttle: state.backend.instantane_throttle(),
        fenetres_contexte: fenetres_en_json(&state),
        activite: state.backend.metriques().instantane(),
    };

    Json(corps).into_response()
}

/// Corps de `GET /status`.
///
/// L'instantané des métriques est aplati plutôt que recopié champ par champ :
/// une mesure ajoutée à `Instantane` paraît alors dans le JSON sans rien
/// modifier ici. La recopie manuelle avait déjà laissé passer un oubli, les
/// compteurs de traduction n'atteignant pas la page alors qu'ils étaient
/// mesurés.
#[derive(serde::Serialize)]
struct CorpsStatus {
    proxy: serde_json::Value,
    backend: serde_json::Value,
    config: serde_json::Value,
    tpm_plafond: serde_json::Value,
    throttle: Vec<crate::backend::retry::InstantaneThrottle>,
    fenetres_contexte: Vec<serde_json::Value>,
    #[serde(flatten)]
    activite: crate::metriques::Instantane,
}

/// Handler de `GET /` : la page HTML.
pub(super) async fn page_handler(ConnectInfo(pair): ConnectInfo<SocketAddr>) -> Response {
    servir_page(pair, page_assemblee())
}

/// Handler de `GET /chat` : le bac à sable.
///
/// Il n'ajoute aucune capacité au proxy, la page se contentant d'appeler
/// `/v1/chat/completions` comme n'importe quel client. Elle évite d'avoir à
/// écrire un JSON à la main pour vérifier une installation.
pub(super) async fn chat_handler(ConnectInfo(pair): ConnectInfo<SocketAddr>) -> Response {
    servir_page(pair, chat_assemblee())
}

/// Handler de `GET /log` : la page du journal.
pub(super) async fn log_handler(ConnectInfo(pair): ConnectInfo<SocketAddr>) -> Response {
    servir_page(pair, log_assemblee())
}

/// Handler de `GET /journal` : les dernières lignes, en JSON.
///
/// `apres` est le rang de la dernière ligne reçue, pour ne redemander que la
/// suite ; sans lui, le tampon entier.
///
/// Ne journalise rien, volontairement : une ligne par relevé se verrait
/// elle-même au relevé suivant.
pub(super) async fn journal_handler(
    ConnectInfo(pair): ConnectInfo<SocketAddr>,
    Query(filtre): Query<FiltreJournal>,
) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }

    let lignes = crate::telemetry::journal_web::journal().depuis(filtre.apres);
    Json(json!({ "lignes": lignes })).into_response()
}

/// Paramètres de `GET /journal`.
#[derive(serde::Deserialize)]
pub(super) struct FiltreJournal {
    apres: Option<u64>,
}

/// Sert une page embarquée, sous la même garde que le reste du module.
fn servir_page(pair: SocketAddr, html: String) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }

    // `no-store` : la page est embarquée dans le binaire, donc elle change à
    // chaque redéploiement. Sans cet en-tête, un onglet rouvert peut servir la
    // version précédente depuis le cache du navigateur, avec des chiffres à
    // jour dans un script périmé. Le cas s'est produit pendant la mise au point.
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}

/// Met les modèles connus en forme pour le JSON.
///
/// Une entrée par modèle, et non par nom : Albert en déclare deux ou trois pour
/// le même, et la page en montrait autant de lignes.
fn fenetres_en_json(state: &AppState) -> Vec<serde_json::Value> {
    state
        .backend
        .instantane_fenetres()
        .into_iter()
        .map(|m| {
            json!({
                "modele": m.nom,
                "autres_noms": m.autres_noms,
                "fenetre": m.fenetre,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
