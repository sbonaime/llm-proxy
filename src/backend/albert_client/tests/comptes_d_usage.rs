//! En flux, Albert donnait deux comptes de jetons d'entrée avant sa 0.9.1 : le
//! régulateur prend celui qu'Albert facture, pas celui de vLLM. La sortie
//! (4 jetons) s'y ajoute.

use super::config_vers;
use crate::backend::albert_client::AlbertBackend;
use crate::models::openai::{ChatCompletionResponse, Usage};
use std::time::Duration;

/// Réponse sans choix, dont l'usage annonce ce compte d'entrée.
fn reponse_avec_entree(prompt_tokens: u32) -> ChatCompletionResponse {
    ChatCompletionResponse {
        id: "chatcmpl-test".to_string(),
        object: "chat.completion".to_string(),
        created: 0,
        model: "m".to_string(),
        choices: Vec::new(),
        usage: Some(Usage {
            prompt_tokens,
            completion_tokens: 4,
            total_tokens: prompt_tokens + 4,
            cost: None,
            carbon: None,
            impacts: None,
            requests: None,
            prompt_tokens_details: None,
        }),
        system_fingerprint: None,
        service_tier: None,
    }
}

/// Ce que la fenêtre de "m" porte après un appel dont l'usage annonce 15 000
/// jetons d'entrée, journalisé avec ces jetons facturés.
async fn jetons_en_fenetre(jetons_factures: Option<u32>) -> u64 {
    let backend =
        AlbertBackend::new(config_vers("http://127.0.0.1:1/v1")).expect("backend de test");
    let place = backend.sluicer.attendre_sa_place("m", 100, 1).await;
    backend.journaliser(
        "m",
        "client",
        &reponse_avec_entree(15_000),
        Duration::ZERO,
        &place,
        jetons_factures,
    );
    backend
        .sluicer
        .instantane()
        .fenetres
        .iter()
        .find(|fenetre| fenetre.charge.modele == "m")
        .map_or(0, |fenetre| fenetre.charge.jetons)
}

#[tokio::test]
async fn le_regulateur_prend_le_compte_facture() {
    assert_eq!(jetons_en_fenetre(Some(7_000)).await, 7_004);
}

/// Hors flux, Albert ne donne qu'un compte : il sert aux deux.
#[tokio::test]
async fn sans_compte_a_part_l_usage_sert_au_regulateur() {
    assert_eq!(jetons_en_fenetre(None).await, 15_004);
}
