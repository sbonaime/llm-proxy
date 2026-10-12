//! Endpoint `/v1/messages/count_tokens` : estimation locale du nombre de tokens.

use super::{AppError, AppState};
use crate::models::anthropic::{ContentBlock, CountTokensRequest, Message, MessageContent, System};
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use tracing::info;

/// Handler pour `/v1/messages/count_tokens`.
///
/// Claude Code appelle cet endpoint avant certaines requêtes pour estimer la
/// taille du contexte. Le proxy renvoie une estimation grossière (environ
/// 4 caractères par token), suffisante pour empêcher le client d'échouer.
///
/// Note : même sous passthrough, on renvoie l'estimation locale plutôt que
/// d'interroger l'API Anthropic. C'est approximatif pour un modèle Claude,
/// mais sans conséquence sur le fonctionnement du client.
pub(super) async fn count_tokens_handler(
    State(state): State<AppState>,
    Json(request): Json<CountTokensRequest>,
) -> Result<Response, AppError> {
    state
        .backend
        .metriques()
        .enregistrer_endpoint("/v1/messages/count_tokens");

    let tokens_estimes = estimer_tokens(&request.system, &request.messages);
    info!("🔢 count_tokens: estimation={}", tokens_estimes);
    Ok(Json(json!({ "input_tokens": tokens_estimes })).into_response())
}

/// Estime le nombre de tokens à partir du prompt système et des messages.
///
/// Heuristique volontairement simple : on additionne la longueur du texte,
/// puis on divise par quatre (environ quatre caractères par token). On ne
/// compte que le texte : les images base64, très volumineuses, fausseraient
/// l'estimation sans correspondre à des tokens.
fn estimer_tokens(system: &Option<System>, messages: &[Message]) -> u32 {
    let mut nb_caracteres = compter_caracteres_systeme(system);

    for message in messages {
        nb_caracteres += compter_caracteres_contenu(&message.content);
    }

    (nb_caracteres / 4) as u32
}

/// Compte les caractères de texte du prompt système.
fn compter_caracteres_systeme(system: &Option<System>) -> usize {
    match system {
        None => 0,
        Some(System::Text(texte)) => texte.chars().count(),
        Some(System::Blocks(blocs)) => blocs.iter().map(compter_caracteres_bloc).sum(),
    }
}

/// Compte les caractères de texte d'un contenu de message.
fn compter_caracteres_contenu(contenu: &MessageContent) -> usize {
    match contenu {
        MessageContent::Text(texte) => texte.chars().count(),
        MessageContent::Blocks(blocs) => blocs.iter().map(compter_caracteres_bloc).sum(),
    }
}

/// Compte les caractères de texte d'un bloc de contenu.
///
/// Les blocs texte et les résultats d'outils comptent leur texte ; les appels
/// d'outils comptent leur objet d'entrée sérialisé ; les images sont ignorées.
///
/// Le raisonnement des tours précédents compte pour zéro : la traduction ne le
/// rejoue pas vers Albert, il n'occupe donc aucune place dans le contexte réel.
fn compter_caracteres_bloc(bloc: &ContentBlock) -> usize {
    match bloc {
        ContentBlock::Text { text } => text.chars().count(),
        ContentBlock::ToolUse { input, .. } => input.to_string().chars().count(),
        ContentBlock::ToolResult { content, .. } => content.to_string().chars().count(),
        ContentBlock::Image { .. }
        | ContentBlock::Document { .. }
        | ContentBlock::Thinking { .. }
        | ContentBlock::Unknown => 0,
    }
}
