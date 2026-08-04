//! # Conversion au format SSE Anthropic
//!
//! Ce module transforme une réponse complète (`MessagesResponse`) en un flux
//! d'événements SSE conforme à ce qu'attend Claude Code sur `/v1/messages`.
//! Comme le proxy dispose déjà de la réponse entière (le backend est appelé
//! sans streaming), chaque bloc de contenu est émis d'un seul tenant plutôt
//! que morceau par morceau, ce que le client accepte sans problème.
//!
//! Différence de forme avec le SSE OpenAI (cf. `crate::streaming`) : chaque
//! événement Anthropic porte deux lignes, `event: <nom>` puis `data: <json>`,
//! là où OpenAI n'émet que `data:`.
//!
//! Séquence produite :
//! ```text
//! message_start
//!   content_block_start / content_block_delta / content_block_stop  (par bloc)
//! message_delta
//! message_stop
//! ```

use crate::models::anthropic::{ContentBlock, MessagesResponse};
use serde_json::json;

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
            let debut = json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {"type": "thinking", "thinking": ""}
            });
            ajouter_evenement(flux, "content_block_start", &debut);

            let delta = json!({
                "type": "content_block_delta",
                "index": index,
                "delta": {"type": "thinking_delta", "thinking": thinking}
            });
            ajouter_evenement(flux, "content_block_delta", &delta);

            // Anthropic clôt ses blocs de raisonnement par un `signature_delta`.
            // Le proxy n'en produit pas, mais relaie celle qu'il aurait reçue.
            if let Some(signature) = signature {
                let delta_signature = json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {"type": "signature_delta", "signature": signature}
                });
                ajouter_evenement(flux, "content_block_delta", &delta_signature);
            }

            ajouter_fin_de_bloc(flux, index);
        }
        ContentBlock::Text { text } => {
            let debut = json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {"type": "text", "text": ""}
            });
            ajouter_evenement(flux, "content_block_start", &debut);

            let delta = json!({
                "type": "content_block_delta",
                "index": index,
                "delta": {"type": "text_delta", "text": text}
            });
            ajouter_evenement(flux, "content_block_delta", &delta);

            ajouter_fin_de_bloc(flux, index);
        }
        ContentBlock::ToolUse { id, name, input } => {
            let debut = json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": {}
                }
            });
            ajouter_evenement(flux, "content_block_start", &debut);

            let delta = json!({
                "type": "content_block_delta",
                "index": index,
                "delta": {
                    "type": "input_json_delta",
                    "partial_json": input.to_string()
                }
            });
            ajouter_evenement(flux, "content_block_delta", &delta);

            ajouter_fin_de_bloc(flux, index);
        }
        // Blocs d'entrée uniquement : jamais présents dans une réponse.
        _ => {}
    }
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
mod tests {
    use super::*;
    use crate::models::anthropic::Usage;

    /// Réponse texte simple utilisée par plusieurs tests.
    fn reponse_texte() -> MessagesResponse {
        MessagesResponse {
            id: "msg_1".to_string(),
            message_type: "message".to_string(),
            role: "assistant".to_string(),
            model: "albert-large".to_string(),
            content: vec![ContentBlock::Text {
                text: "Bonjour".to_string(),
            }],
            stop_reason: Some("end_turn".to_string()),
            stop_sequence: None,
            usage: Usage {
                input_tokens: 5,
                output_tokens: 3,
            },
        }
    }

    #[test]
    fn flux_contient_la_sequence_complete() {
        let flux = convert_to_sse(reponse_texte()).unwrap();

        assert!(flux.contains("event: message_start"));
        assert!(flux.contains("event: content_block_start"));
        assert!(flux.contains("event: content_block_delta"));
        assert!(flux.contains("event: content_block_stop"));
        assert!(flux.contains("event: message_delta"));
        assert!(flux.contains("event: message_stop"));
    }

    #[test]
    fn chaque_evenement_a_ligne_event_et_data() {
        let flux = convert_to_sse(reponse_texte()).unwrap();

        // Autant de lignes "event: " que de lignes "data: ".
        let nb_event = flux.matches("event: ").count();
        let nb_data = flux.matches("data: ").count();
        assert_eq!(nb_event, nb_data);
        assert!(nb_event >= 5);
    }

    #[test]
    fn texte_present_dans_le_delta() {
        let flux = convert_to_sse(reponse_texte()).unwrap();
        assert!(flux.contains("\"text_delta\""));
        assert!(flux.contains("Bonjour"));
    }

    #[test]
    fn bloc_thinking_emet_un_thinking_delta_avant_le_texte() {
        let mut reponse = reponse_texte();
        reponse.content = vec![
            ContentBlock::Thinking {
                thinking: "Deux plus deux font quatre.".to_string(),
                signature: None,
            },
            ContentBlock::Text {
                text: "4".to_string(),
            },
        ];

        let flux = convert_to_sse(reponse).unwrap();

        assert!(flux.contains("\"thinking_delta\""));
        assert!(flux.contains("Deux plus deux font quatre."));
        // Sans signature reçue, aucun signature_delta n'est inventé.
        assert!(!flux.contains("signature_delta"));

        let position_raisonnement = flux.find("thinking_delta").expect("thinking_delta attendu");
        let position_texte = flux.find("text_delta").expect("text_delta attendu");
        assert!(position_raisonnement < position_texte);
    }

    /// Le streaming est le mode normal de Claude Code : un bloc de raisonnement
    /// perdu ici ne parviendrait jamais au client, quand bien même la réponse
    /// JSON le porterait.
    #[test]
    fn bloc_thinking_relaie_la_signature_recue() {
        let mut reponse = reponse_texte();
        reponse.content = vec![ContentBlock::Thinking {
            thinking: "réflexion".to_string(),
            signature: Some("sig_abc".to_string()),
        }];

        let flux = convert_to_sse(reponse).unwrap();

        assert!(flux.contains("\"signature_delta\""));
        assert!(flux.contains("sig_abc"));
    }

    #[test]
    fn tool_use_emet_input_json_delta() {
        let mut reponse = reponse_texte();
        reponse.content = vec![ContentBlock::ToolUse {
            id: "toolu_1".to_string(),
            name: "meteo".to_string(),
            input: json!({"ville": "Paris"}),
        }];
        reponse.stop_reason = Some("tool_use".to_string());

        let flux = convert_to_sse(reponse).unwrap();

        assert!(flux.contains("\"type\":\"tool_use\""));
        assert!(flux.contains("\"input_json_delta\""));
        assert!(flux.contains("toolu_1"));
        assert!(flux.contains("meteo"));
    }
}
