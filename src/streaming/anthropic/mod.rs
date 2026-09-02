//! # Conversion au format SSE Anthropic
//!
//! Transforme une réponse complète en flux d'événements SSE, ce qu'attend
//! Claude Code sur `/v1/messages`. La réponse étant déjà entière, chaque bloc
//! part d'un seul tenant, ce que le client accepte.
//!
//! Contrairement au SSE OpenAI, un événement Anthropic porte deux lignes :
//! `event: <nom>` puis `data: <json>`.
//!
//! Séquence produite :
//! ```text
//! message_start
//!   content_block_start / content_block_delta / content_block_stop  (par bloc)
//! message_delta
//! message_stop
//! ```

use crate::models::anthropic::{ContentBlock, MessagesResponse};
use serde_json::{json, Value};

/// Convertit une réponse Anthropic complète en flux SSE.
pub fn convert_to_sse(reponse: MessagesResponse) -> Result<String, anyhow::Error> {
    let mut flux = String::new();

    // Événement d'ouverture : la coquille du message, contenu encore vide.
    let message_start = json!({
        "type": "message_start",
        "message": {
            "id": reponse.id,
            "type": "message",
            "role": "assistant",
            "model": reponse.model,
            "content": [],
            "stop_reason": null,
            "stop_sequence": null,
            "usage": {
                "input_tokens": reponse.usage.input_tokens,
                "output_tokens": 0
            }
        }
    });
    ajouter_evenement(&mut flux, "message_start", &message_start);

    // Un trio start / delta / stop par bloc de contenu.
    for (index, bloc) in reponse.content.iter().enumerate() {
        ajouter_bloc(&mut flux, index, bloc);
    }

    // Événement de clôture : raison d'arrêt et nombre de tokens générés.
    let message_delta = json!({
        "type": "message_delta",
        "delta": {
            "stop_reason": reponse.stop_reason,
            "stop_sequence": reponse.stop_sequence
        },
        "usage": {
            "output_tokens": reponse.usage.output_tokens
        }
    });
    ajouter_evenement(&mut flux, "message_delta", &message_delta);

    let message_stop = json!({ "type": "message_stop" });
    ajouter_evenement(&mut flux, "message_stop", &message_stop);

    Ok(flux)
}

/// Émet les trois événements d'un bloc de contenu (start, delta, stop).
///
/// Un bloc texte porte un `text_delta` ; un bloc `tool_use` porte un
/// `input_json_delta` dont le `partial_json` contient l'objet d'entrée entier
/// sérialisé ; un bloc de raisonnement porte un `thinking_delta`. Les autres
/// variantes de bloc n'apparaissent jamais en réponse et sont ignorées.
fn ajouter_bloc(flux: &mut String, index: usize, bloc: &ContentBlock) {
    match bloc {
        ContentBlock::Thinking {
            thinking,
            signature,
        } => {
            ouvrir_bloc(
                flux,
                index,
                json!({"type": "thinking", "thinking": ""}),
                json!({"type": "thinking_delta", "thinking": thinking}),
            );
            // Anthropic clôt ses blocs de raisonnement par un `signature_delta`.
            // Le proxy n'en produit pas, mais relaie celle qu'il aurait reçue.
            if let Some(signature) = signature {
                ajouter_delta(
                    flux,
                    index,
                    json!({"type": "signature_delta", "signature": signature}),
                );
            }
        }
        ContentBlock::Text { text } => ouvrir_bloc(
            flux,
            index,
            json!({"type": "text", "text": ""}),
            json!({"type": "text_delta", "text": text}),
        ),
        ContentBlock::ToolUse { id, name, input } => ouvrir_bloc(
            flux,
            index,
            json!({"type": "tool_use", "id": id, "name": name, "input": {}}),
            json!({"type": "input_json_delta", "partial_json": input.to_string()}),
        ),
        // Blocs d'entrée uniquement : jamais présents dans une réponse.
        _ => return,
    }
    ajouter_fin_de_bloc(flux, index);
}

/// Émet le `content_block_start` d'un bloc, puis son premier delta.
fn ouvrir_bloc(flux: &mut String, index: usize, contenu: Value, delta: Value) {
    let debut = json!({
        "type": "content_block_start",
        "index": index,
        "content_block": contenu
    });
    ajouter_evenement(flux, "content_block_start", &debut);
    ajouter_delta(flux, index, delta);
}

/// Émet un `content_block_delta` sur le bloc d'indice donné.
fn ajouter_delta(flux: &mut String, index: usize, delta: Value) {
    let evenement = json!({
        "type": "content_block_delta",
        "index": index,
        "delta": delta
    });
    ajouter_evenement(flux, "content_block_delta", &evenement);
}

/// Émet l'événement `content_block_stop` d'un bloc donné.
fn ajouter_fin_de_bloc(flux: &mut String, index: usize) {
    let fin = json!({
        "type": "content_block_stop",
        "index": index
    });
    ajouter_evenement(flux, "content_block_stop", &fin);
}

/// Écrit un événement SSE : ligne `event:`, ligne `data:`, puis ligne vide.
///
/// Partagée avec l'émetteur du chemin streamé ([`crate::flux::anthropic`]) :
/// les deux produisent les mêmes événements, seul le moment diffère.
pub(crate) fn ajouter_evenement(flux: &mut String, nom: &str, donnees: &serde_json::Value) {
    flux.push_str("event: ");
    flux.push_str(nom);
    flux.push('\n');
    flux.push_str("data: ");
    flux.push_str(&donnees.to_string());
    flux.push_str("\n\n");
}

#[cfg(test)]
mod tests;
