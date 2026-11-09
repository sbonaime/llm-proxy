//! L'empreinte qu'Albert joint à l'usage est cumulée telle quelle : sous
//! `impacts` (nombres simples, depuis OpenGateLLM 0.9) comme sous `carbon`
//! (fourchettes, où le majorant est retenu).

use super::config_vers;
use crate::backend::albert_client::AlbertBackend;
use crate::models::openai::{ChatCompletionResponse, Usage};
use std::time::Duration;

/// Réponse sans choix dont l'usage est le JSON donné, complété des jetons.
fn reponse_avec_usage(extra: serde_json::Value) -> ChatCompletionResponse {
    let mut usage = serde_json::json!({
        "prompt_tokens": 66, "completion_tokens": 48, "total_tokens": 114
    });
    usage
        .as_object_mut()
        .expect("objet")
        .extend(extra.as_object().expect("objet").clone());
    ChatCompletionResponse {
        id: "chatcmpl-test".to_string(),
        object: "chat.completion".to_string(),
        created: 0,
        model: "m".to_string(),
        choices: Vec::new(),
        usage: Some(serde_json::from_value::<Usage>(usage).expect("usage")),
        system_fingerprint: None,
        service_tier: None,
    }
}

/// Journalise un appel portant `extra` et rend (kWh, kgCO2eq, appels).
async fn empreinte_apres(extra: serde_json::Value) -> (f64, f64, u64) {
    let backend =
        AlbertBackend::new(config_vers("http://127.0.0.1:1/v1")).expect("backend de test");
    let place = backend.sluicer.attendre_sa_place("m", 100, 1).await;
    backend.journaliser(
        "m",
        "client",
        &reponse_avec_usage(extra),
        Duration::ZERO,
        &place,
        None,
    );
    let vue = backend.metriques.instantane();
    (
        vue.empreinte_kwh,
        vue.empreinte_kgco2,
        vue.appels_avec_empreinte,
    )
}

#[tokio::test]
async fn impacts_en_nombres_simples_sont_cumules() {
    let extra = serde_json::json!({"impacts": {"kWh": 0.000013, "kgCO2eq": 0.000001}});
    assert_eq!(empreinte_apres(extra).await, (0.000013, 0.000001, 1));
}

#[tokio::test]
async fn carbon_en_fourchette_garde_le_majorant() {
    let extra = serde_json::json!({"carbon": {
        "kWh": {"min": 0.1, "max": 0.4}, "kgCO2eq": {"min": 0.01, "max": 0.02}
    }});
    assert_eq!(empreinte_apres(extra).await, (0.4, 0.02, 1));
}

#[tokio::test]
async fn sans_empreinte_rien_n_est_compte() {
    assert_eq!(empreinte_apres(serde_json::json!({})).await, (0.0, 0.0, 0));
}

/// Albert 0.8 portait les deux : le cumul prend `impacts`, pas la fourchette.
#[tokio::test]
async fn avec_les_deux_cles_le_cumul_prend_impacts() {
    let extra = serde_json::json!({
        "carbon": {"kWh": {"min": 0.1, "max": 0.9}, "kgCO2eq": {"min": 0.01, "max": 0.09}},
        "impacts": {"kWh": 0.4, "kgCO2eq": 0.02}
    });
    assert_eq!(empreinte_apres(extra).await, (0.4, 0.02, 1));
}

/// Une grandeur manquante ne doit pas fausser le cumul avec un zéro.
#[tokio::test]
async fn impacts_incomplets_sont_ignores() {
    let extra = serde_json::json!({"impacts": {"kWh": 0.5}});
    assert_eq!(empreinte_apres(extra).await, (0.0, 0.0, 0));
}
