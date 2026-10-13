//! Bornage de la sortie demandée à Albert, vérifié sur le corps réellement
//! envoyé. Le plafond de la config de test est 16384.

use super::{corps_transmis, msg_txt};
use crate::models::openai::ChatCompletionRequest;
use serde_json::{json, Map};

/// Requête minimale d'un tour utilisateur, avec le `max_tokens` donné.
fn requete_avec_max_tokens(max_tokens: Option<u32>) -> ChatCompletionRequest {
    ChatCompletionRequest {
        model: "openweight-small".to_string(),
        messages: vec![msg_txt("user", "salut")],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens,
        stream: Some(false),
        extra: Map::new(),
    }
}

/// Régression du 400 "maximum context length" : Claude Code demande 64000
/// jetons de sortie, qu'Albert décompte de la fenêtre du modèle.
#[tokio::test]
async fn une_demande_au_dessus_du_plafond_est_rabotee() {
    let corps = corps_transmis(requete_avec_max_tokens(Some(64_000))).await;
    assert_eq!(corps["max_tokens"], 16_384);
}

/// Une demande raisonnable passe intacte.
#[tokio::test]
async fn une_demande_sous_le_plafond_part_telle_quelle() {
    let corps = corps_transmis(requete_avec_max_tokens(Some(2_000))).await;
    assert_eq!(corps["max_tokens"], 2_000);
}

/// Rien à borner sans `max_tokens` : mesuré le 16 septembre 2026, Albert ne
/// réserve alors aucune sortie. Lui en imposer une limiterait des réponses qui
/// passent très bien.
#[tokio::test]
async fn une_requete_sans_max_tokens_reste_muette() {
    let corps = corps_transmis(requete_avec_max_tokens(None)).await;
    assert!(corps.get("max_tokens").is_none_or(|v| v.is_null()));
}

/// Requête qui demande sa sortie par `max_completion_tokens`, comme OpenCode 2.
fn requete_avec_max_completion_tokens(demande: u32) -> ChatCompletionRequest {
    let mut requete = requete_avec_max_tokens(None);
    requete
        .extra
        .insert("max_completion_tokens".to_string(), json!(demande));
    requete
}

/// Albert décompte `max_completion_tokens` de la fenêtre comme `max_tokens`
/// (mesuré le 13 octobre 2026).
#[tokio::test]
async fn max_completion_tokens_au_dessus_du_plafond_est_rabote() {
    let corps = corps_transmis(requete_avec_max_completion_tokens(32_768)).await;
    assert_eq!(corps["max_completion_tokens"], 16_384);
}

#[tokio::test]
async fn max_completion_tokens_sous_le_plafond_part_tel_quel() {
    let corps = corps_transmis(requete_avec_max_completion_tokens(2_000)).await;
    assert_eq!(corps["max_completion_tokens"], 2_000);
}
