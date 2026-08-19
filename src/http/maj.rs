//! # `GET /maj` : y a-t-il une version plus récente ?
//!
//! Le proxy se déploie en copiant un exécutable : rien ne prévient qu'une
//! version est sortie. Cette route demande à la forge et compare.
//!
//! L'appel part au clic sur le bouton du bandeau, après confirmation, jamais
//! au démarrage. Le proxy ne se met pas à jour lui-même.
//!
//! C'est le proxy qui appelle, pas la page : l'API de la forge n'émet aucun
//! en-tête CORS, et les pages locales ne chargent rien d'externe.
//!
//! Requête GET anonyme, sans jeton, `User-Agent` réduit au nom du projet : la
//! forge n'apprend pas la version installée, la comparaison se faisant ici.

use super::AppState;
use axum::{
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::net::SocketAddr;
use std::time::Duration;

/// Dernière version publiée, au format de l'API Forgejo.
const URL_DERNIERE_VERSION: &str =
    "https://codeberg.org/api/v1/repos/jbousquie/llm-proxy/releases/latest";

/// La page attend la réponse, bouton grisé : mieux vaut un échec rapide.
const DELAI_SECS: u64 = 8;

/// Handler de `GET /maj`.
pub(super) async fn maj_handler(
    State(_state): State<AppState>,
    ConnectInfo(pair): ConnectInfo<SocketAddr>,
) -> Response {
    if let Some(refus) = super::etat::refus_hors_bouclage(pair) {
        return refus;
    }

    let locale = env!("CARGO_PKG_VERSION");
    match interroger_la_forge().await {
        Ok((publiee, url)) => Json(json!({
            "locale": locale,
            "publiee": publiee,
            "a_jour": !est_plus_recente(&publiee, locale),
            "url": url,
        }))
        .into_response(),
        Err(e) => {
            tracing::warn!("⚠  Vérification de version impossible : {:#}", e);
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "locale": locale, "erreur": format!("{:#}", e) })),
            )
                .into_response()
        }
    }
}

/// Demande à la forge sa dernière version publiée, et l'URL de sa page.
///
/// Client construit à la volée : l'appel est rare, et un client de plus dans
/// `AppState` se paierait à chaque requête d'agent.
async fn interroger_la_forge() -> anyhow::Result<(String, String)> {
    let reponse = reqwest::Client::builder()
        .timeout(Duration::from_secs(DELAI_SECS))
        .user_agent("llm-proxy")
        .build()?
        .get(URL_DERNIERE_VERSION)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;

    let publiee = reponse
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("réponse de la forge sans tag_name"))?;
    let url = reponse
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://codeberg.org/jbousquie/llm-proxy/releases");

    Ok((publiee.to_string(), url.to_string()))
}

/// Compare deux versions, nombre par nombre : une comparaison de chaînes
/// dirait que `0.10.0` précède `0.9.0`. Sens strict, un binaire compilé depuis
/// les sources devançant la dernière publication ne doit pas s'annoncer périmé.
fn est_plus_recente(publiee: &str, locale: &str) -> bool {
    nombres(publiee) > nombres(locale)
}

/// Découpe `v1.2.3` en `[1, 2, 3]`. Ce qui n'est pas un nombre vaut zéro.
fn nombres(version: &str) -> Vec<u32> {
    version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|morceau| {
            morceau
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap_or("")
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_version_publiee_plus_haute_est_reconnue() {
        assert!(est_plus_recente("v0.9.0", "0.8.0"));
        assert!(est_plus_recente("v0.8.1", "0.8.0"));
        assert!(est_plus_recente("v1.0.0", "0.99.0"));
    }

    #[test]
    fn la_meme_version_n_en_est_pas_une_nouvelle() {
        assert!(!est_plus_recente("v0.8.0", "0.8.0"));
        assert!(!est_plus_recente("0.8.0", "0.8.0"));
    }

    /// Un binaire compilé depuis les sources devance la dernière version
    /// publiée : il ne doit pas s'annoncer périmé.
    #[test]
    fn un_binaire_en_avance_n_est_pas_perime() {
        assert!(!est_plus_recente("v0.8.0", "0.9.0"));
    }

    /// Le piège de la comparaison de chaînes : `0.10.0` vient après `0.9.0`.
    #[test]
    fn la_comparaison_est_numerique_et_non_alphabetique() {
        assert!(est_plus_recente("v0.10.0", "0.9.0"));
        assert!(!est_plus_recente("v0.9.0", "0.10.0"));
    }

    #[test]
    fn une_version_exotique_ne_fait_pas_echouer_la_comparaison() {
        assert_eq!(nombres("v1.2.3-rc1"), vec![1, 2, 3]);
        assert_eq!(nombres("bricolage"), vec![0]);
    }
}
