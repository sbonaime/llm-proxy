//! # Pages locales du proxy
//!
//! Quatre routes : `GET /status` rend l'état en JSON, `GET /` la page qui le
//! lit, `GET /chat` un bac à sable pour vérifier une installation sans écrire
//! de JSON, `GET /log` les dernières lignes du journal servies par
//! `GET /journal` (tampon dans `telemetry::journal_web`), utile là où
//! `journalctl` n'existe pas et où la tâche planifiée Windows n'écrit rien.
//!
//! Deux protections, contre deux menaces :
//!
//! - la garde sur le bouclage refuse tout pair non local, même si
//!   `PROXY_HOST` ouvre l'écoute sur le réseau ;
//! - l'absence de CORS empêche une page web, elle aussi locale et donc admise
//!   par la garde, de lire la réponse. Le reste du proxy garde son CORS
//!   permissif (voir `super::build_router`).
//!
//! Les pages restent en lecture seule : aucune route n'agit sur le proxy.

mod assemblage;

use super::AppState;
use crate::backend::albert_client::{DemandeCharge, ModeleDeclare, VueCharge};
use crate::backend::sante::{VueReponse, VueSante};
use assemblage::{chat_assemblee, log_assemblee, page_assemblee};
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
    Query(parametres): Query<ParametresStatus>,
) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }
    let demande = DemandeCharge::depuis_parametre(parametres.charge.as_deref());

    let corps = CorpsStatus {
        proxy: json!({
            "version": env!("CARGO_PKG_VERSION"),
            "commit": env!("GIT_SHA"),
            "compile_le": env!("BUILD_DATE"),
            "nom": state.proxy_nom,
        }),
        backend: backend_en_json(&state),
        config: config_en_json(&state),
        // Dénominateur des jauges de quota. Nul, la page n'en affiche aucune.
        tpm_plafond: json!(state.backend.tpm_plafond()),
        sluicer: state.backend.instantane_sluicer(),
        throttle: state.backend.instantane_throttle(),
        fenetres_contexte: fenetres_en_json(&state, demande),
        activite: state.backend.metriques().instantane(),
    };

    Json(corps).into_response()
}

/// Paramètres de `GET /status`.
#[derive(serde::Deserialize)]
pub(super) struct ParametresStatus {
    /// Posé par la page carte modèles ouverte : `relire` ou vide.
    charge: Option<String>,
}

/// L'adresse d'Albert, la reprise 429 et une éventuelle panne générale.
fn backend_en_json(state: &AppState) -> serde_json::Value {
    json!({
        "url": state.backend.config.albert_api_url,
        "retry_actif": state.backend.config.retry_enabled,
        // Une panne du frontal touche tout Albert, pas seulement le modèle
        // sur lequel elle a été vue : elle mérite sa ligne à part.
        "panne": state
            .backend
            .instantane_sante()
            .iter()
            .find(|panne| panne.touche_tout_albert())
            .map(panne_en_json),
        // Toutes les pannes en cours : le tableau des fenêtres, qui les porte
        // aussi, reste vide quand Albert ne liste plus ses modèles.
        "pannes": state
            .backend
            .instantane_sante()
            .iter()
            .map(panne_en_json)
            .collect::<Vec<_>>(),
        // Les vingt dernières pannes, la plus récente en tête.
        "incidents": state.backend.incidents(),
    })
}

/// Réglages en vigueur, tels que la configuration les a fixés au démarrage.
///
/// Aucune clé ici ni entière ni tronquée : la route est locale, mais une
/// capture d'écran voyage.
fn config_en_json(state: &AppState) -> serde_json::Value {
    json!({
        "flux": state.stream_enabled,
        "prefixe_modeles": state.anthropic_modeles_prefixe,
        "passthrough": state.passthrough.is_some(),
        "jeton_api": state.proxy_api_key.is_some(),
        "repli_defaut": state.paliers.defaut().modele,
        "raisonnement": state.paliers.defaut().raisonnement.to_string(),
        "timeout_secs": state.backend.config.albert_timeout_secs,
        "lissage": state.backend.config.spreader_lissage,
        "spreader": state.backend.config.spreader_enabled,
        "reprise_panne_secs": state.backend.config.retry_panne_intervalle_secs,
        "plafond_max_tokens": state.backend.config.max_tokens_plafond,
        "etat_persistant": state.backend.config.etat_persistant,
        "retrait_tool_calls_vides": state.backend.config.retrait_tool_calls_vides,
        "tool_call_id_rewrite": state.backend.config.tool_call_id_rewrite,
        "tool_user_bridge": state.backend.config.tool_user_bridge,
        "correction_appels_texte": state.backend.config.correction_appels_texte,
        // Réglage à portée de sécurité : hors de la boucle locale, le proxy
        // sert la clé Albert à qui atteint le port.
        "ecoute": state.backend.ecoute(),
        // Nul si aucun `.env` n'a été trouvé.
        "fichier": crate::config::fichier_config_affiche(),
    })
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
    /// Ce que le portillon retient à l'instant et ce qu'il a retenu.
    sluicer: crate::sluicer::InstantaneSluicer,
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

    // `no-store` : la page est embarquée dans le binaire et change à chaque
    // redéploiement. Sans cet en-tête, un onglet rouvert sert le script périmé
    // du cache avec des chiffres à jour (constaté pendant la mise au point).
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
/// Une entrée par modèle et non par nom : Albert en déclare deux ou trois pour
/// le même et la page en montrait autant de lignes.
fn fenetres_en_json(state: &AppState, demande: DemandeCharge) -> Vec<serde_json::Value> {
    let pannes = state.backend.instantane_sante();
    let reponses = state.backend.instantane_reponses();
    let charge = state.backend.charge_modeles(demande);

    state
        .backend
        .instantane_fenetres()
        .into_iter()
        .map(|modele| fenetre_en_json(modele, &pannes, &reponses, &charge))
        .collect()
}

/// Un modèle de la table, avec sa panne, sa dernière réponse et sa couleur
/// chez Albert s'il en a.
fn fenetre_en_json(
    modele: ModeleDeclare,
    pannes: &[VueSante],
    reponses: &[VueReponse],
    charge: &VueCharge,
) -> serde_json::Value {
    // Tant que la table n'est pas chargée, la santé retient le nom demandé :
    // un alias doit quand même allumer la pastille.
    let porte_ce_nom =
        |nom: &str| nom == modele.nom || modele.autres_noms.iter().any(|autre| autre == nom);

    let panne = pannes.iter().find(|panne| porte_ce_nom(&panne.modele));
    let reponse = reponses
        .iter()
        .find(|reponse| porte_ce_nom(&reponse.modele));
    // Albert nomme ses modèles par le nom long, la table par l'alias court.
    let couleur = charge
        .couleurs
        .iter()
        .find(|(nom, _)| porte_ce_nom(nom))
        .map(|(_, couleur)| couleur);

    json!({
        "modele": modele.nom,
        "autres_noms": modele.autres_noms,
        "fenetre": modele.fenetre,
        "declaree": modele.declaree,
        "conversation": modele.conversation,
        "vision": modele.vision,
        "vision_table": modele.vision_table,
        "panne": panne.map(panne_en_json),
        // Nul tant que le modèle n'a jamais été appelé : le proxy ne
        // sonde pas Albert et "inconnu" n'est pas "sain".
        "online": reponse.map(|vue| json!({ "depuis_secs": vue.depuis.as_secs() })),
        // `green`, `yellow` ou `red` lu sur `/health/models`, avec son âge ;
        // nul sans lecture aboutie.
        "charge": couleur.map(|couleur| json!({
            "couleur": couleur,
            "depuis_secs": charge.depuis.map(|depuis| depuis.as_secs()),
        })),
    })
}

/// Une panne, telle que la page la lira.
fn panne_en_json(panne: &VueSante) -> serde_json::Value {
    json!({
        "modele": panne.modele,
        "statut": panne.statut,
        "motif": panne.motif,
        "depuis_secs": panne.depuis.as_secs(),
        "tentatives": panne.tentatives,
        "tout_albert": panne.touche_tout_albert(),
    })
}

#[cfg(test)]
mod tests;
