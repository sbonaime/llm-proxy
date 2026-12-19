//! # Routeur axum
//!
//! Monte les routes de l'API, celles du compte Albert et celles des pages
//! locales, chacune avec ses couches : jeton, CORS, trace et délai de lecture.

use super::{
    anthropic, attente, audio, count_tokens, etat, jeton, maj, me, models, openai, relais,
    responses, AppState,
};
use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post},
    Router,
};
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

/// Délai maximal de lecture du corps d'une requête entrante (en secondes).
///
/// Borne le temps qu'un client peut mettre à transmettre sa requête, sans
/// toucher à la durée des réponses en streaming (qui peuvent, elles, être
/// longues). Protège contre un client qui immobiliserait une connexion en
/// envoyant son corps au compte-gouttes (slow loris). Généreux pour ne jamais
/// couper une requête légitime, même volumineuse sur un lien lent.
const LECTURE_CORPS_TIMEOUT_SECS: u64 = 60;

/// Assemble le routeur axum avec ses routes et l'état partagé.
pub(crate) fn build_router(state: AppState) -> Router {
    // CORS permissif sur l'API seulement : la page d'état est montée sans,
    // pour qu'une page web tierce ne puisse pas la lire (voir `etat`).
    // Le jeton sous le CORS, sinon le préflight OPTIONS se prend le 401.
    let api = avec_jeton(routes_api(), &state).layer(cors_permissif());

    // L'état du compte Albert : jeton exigé, pas de CORS.
    let relais_nus = avec_jeton(relais::routes_nues(), &state);

    let mut routeur = Router::new().merge(api).merge(relais_nus);

    if state.status_enabled {
        // Pas de journalisation ici : `main` annonce ces deux routes avec leur
        // URL complète, au moment où le port est connu.
        routeur = routeur.merge(routes_etat());
    }

    avec_trace(routeur)
        // Timeout de lecture du corps de la requête (protection slow loris).
        // Ne borne que la réception de la requête, pas la réponse : le
        // streaming SSE reste libre de durer.
        .layer(tower_http::timeout::RequestBodyTimeoutLayer::new(
            std::time::Duration::from_secs(LECTURE_CORPS_TIMEOUT_SECS),
        ))
        .with_state(state)
}

fn cors_permissif() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        // `Any` émet `*`, que Fetch n'étend pas à `Authorization` :
        // un client web ne pourrait pas présenter son jeton. Non
        // vérifié en navigateur.
        .allow_headers(tower_http::cors::AllowHeaders::mirror_request())
}

/// Exige le jeton du proxy sur ces routes.
///
/// `route_layer` et non `layer`, pour ne pas répondre 401 sur un 404.
fn avec_jeton(routes: Router<AppState>, state: &AppState) -> Router<AppState> {
    routes.route_layer(axum::middleware::from_fn_with_state(
        state.clone(),
        jeton::verifier_jeton,
    ))
}

/// Ouvre un span par requête, auquel se rattachent tous les événements du
/// traitement : une requête se lit comme une seule trace à l'export et le
/// préfixe console distingue les requêtes concurrentes.
///
/// Les attributs suivent les conventions OpenTelemetry pour que les dashboards
/// standards les reconnaissent. `otel.name` porte le nom d'opération
/// (`POST /v1/messages`) à la place du nom statique que les macros imposent.
fn avec_trace(routeur: Router<AppState>) -> Router<AppState> {
    routeur.layer(
        // Span compact plutôt que le span par défaut de TraceLayer, trop
        // verbeux pour les logs console (version HTTP, en-têtes...).
        TraceLayer::new_for_http()
            .make_span_with(|requete: &axum::http::Request<_>| {
                tracing::info_span!(
                    "http",
                    "otel.name" = %format!("{} {}", requete.method(), requete.uri().path()),
                    "http.request.method" = %requete.method(),
                    "url.path" = %requete.uri().path(),
                    // Renseigné par on_response, une fois le statut connu.
                    "http.response.status_code" = tracing::field::Empty,
                )
            })
            .on_response(
                |reponse: &axum::http::Response<_>,
                 _duree: std::time::Duration,
                 span: &tracing::Span| {
                    span.record("http.response.status_code", reponse.status().as_u16());
                },
            )
            // En DEBUG : le handler d'erreur du proxy journalise déjà
            // chaque échec en ERROR, la ligne "response failed" de
            // TraceLayer ferait doublon au niveau par défaut.
            .on_failure(tower_http::trace::DefaultOnFailure::new().level(tracing::Level::DEBUG)),
    )
}

/// Les routes de l'API, celles qui reçoivent le CORS permissif.
///
/// Ce CORS autorise les widgets web (origine `file://` ou autre) à appeler le
/// proxy en repli quand l'API Albert, elle, n'émet aucun en-tête CORS. Pas de
/// credentials (cookies) : l'authentification passe par la clé du `.env`, côté
/// proxy.
fn routes_api() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/chat/completions",
            post(openai::chat_completions_handler),
        )
        .route("/v1/responses", post(responses::responses_handler))
        .route("/v1/messages", post(anthropic::messages_handler))
        .route(
            "/v1/messages/count_tokens",
            post(count_tokens::count_tokens_handler),
        )
        .route(
            "/v1/audio/transcriptions",
            post(audio::transcriptions_handler),
        )
        .route("/v1/models", get(models::models_handler))
        // Un nom d'Albert peut contenir une barre oblique.
        .route("/v1/models/{*nom}", get(models::modele_handler))
        .route("/api/v1/models", get(models::api_models_handler))
        .route("/v1/me", get(me::info_handler))
        .route("/v1/me/info", get(me::info_handler))
        .route("/v1/limits", get(me::limites_handler))
        .route("/v1/usage", get(me::usage_handler))
        .route("/v1/me/usage", get(me::usage_handler))
        .route("/proxy/attente", get(attente::attente_handler))
        .merge(relais::routes_regulees())
        // Sur toutes les routes de l'API : le défaut d'axum, 2 Mo, refusait un
        // enregistrement audio comme une longue conversation, par un 413 muet
        // au journal puisque le refus a lieu avant les handlers.
        .layer(DefaultBodyLimit::max(audio::TAILLE_MAX_CORPS))
}

/// Les routes des pages locales, état et bac à sable, montées sans CORS et
/// gardées par une vérification d'adresse locale dans leurs handlers.
fn routes_etat() -> Router<AppState> {
    Router::new()
        .route("/", get(etat::page_handler))
        .route("/status", get(etat::status_handler))
        .route("/chat", get(etat::chat_handler))
        .route("/log", get(etat::log_handler))
        .route("/journal", get(etat::journal_handler))
        .route("/maj", get(maj::maj_handler))
}
