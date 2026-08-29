//! Émetteur SSE au format Anthropic (`/v1/messages`).
//!
//! Mêmes événements que [`crate::streaming::anthropic`], émis au fil de l'eau.
//! La différence de fond tient à l'usage : Anthropic l'annonce dans
//! `message_start`, or Albert ne le livre qu'à la fin du flux. Le
//! `message_start` part donc avec des compteurs à zéro et le `message_delta`
//! final porte les deux comptes.

use super::{Emetteur, Evenement};
use crate::metriques::Metriques;
use crate::models::anthropic as ant;
use crate::models::openai::ChatCompletionResponse;
use crate::streaming::anthropic::ajouter_evenement;
use crate::translate;
use serde_json::json;

/// Nature du bloc de contenu actuellement ouvert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bloc {
    Raisonnement,
    Texte,
}

/// État de l'émission : identité de la réponse et indexation des blocs.
pub(crate) struct EmetteurAnthropic {
    metriques: Metriques,
    /// Index du prochain bloc à ouvrir. Anthropic numérote les blocs dans leur
    /// ordre d'ouverture, et le client s'en sert pour les recoller.
    prochain_index: usize,
    bloc_ouvert: Option<(usize, Bloc)>,
}

impl EmetteurAnthropic {
    pub(crate) fn nouveau(metriques: Metriques) -> Self {
        Self {
            metriques,
            prochain_index: 0,
            bloc_ouvert: None,
        }
    }
}

impl Emetteur for EmetteurAnthropic {
    fn rendre(&mut self, evenement: Evenement<'_>) -> Vec<u8> {
        let mut flux = String::new();

        match evenement {
            Evenement::Debut { id, modele, .. } => {
                let message_start = json!({
                    "type": "message_start",
                    "message": {
                        "id": id,
                        "type": "message",
                        "role": "assistant",
                        "model": modele,
                        "content": [],
                        "stop_reason": null,
                        "stop_sequence": null,
                        // L'usage n'arrive qu'en fin de flux chez Albert : les
                        // vrais comptes partent dans le `message_delta` final.
                        "usage": {"input_tokens": 0, "output_tokens": 0}
                    }
                });
                ajouter_evenement(&mut flux, "message_start", &message_start);
            }
            Evenement::Raisonnement { morceau, champ: _ } => {
                let index = self.ouvrir_bloc(&mut flux, Bloc::Raisonnement);
                ajouter_delta(
                    &mut flux,
                    index,
                    json!({"type": "thinking_delta", "thinking": morceau}),
                );
            }
            Evenement::Texte(morceau) => {
                let index = self.ouvrir_bloc(&mut flux, Bloc::Texte);
                ajouter_delta(
                    &mut flux,
                    index,
                    json!({"type": "text_delta", "text": morceau}),
                );
            }
            // Le protocole Anthropic prévoit le ping, les clients le connaissent.
            Evenement::Ping => {
                ajouter_evenement(&mut flux, "ping", &json!({"type": "ping"}));
            }
            Evenement::Fin {
                reponse,
                texte_emis,
            } => self.clore(&mut flux, reponse, texte_emis),
            Evenement::Erreur(message) => {
                self.fermer_bloc(&mut flux);
                let erreur = json!({
                    "type": "error",
                    "error": {"type": "api_error", "message": message}
                });
                ajouter_evenement(&mut flux, "error", &erreur);
            }
        }

        flux.into_bytes()
    }
}

impl EmetteurAnthropic {
    /// Ouvre le bloc demandé s'il ne l'est pas déjà, en fermant l'autre au
    /// besoin, et rend son index.
    fn ouvrir_bloc(&mut self, flux: &mut String, nature: Bloc) -> usize {
        if let Some((index, ouvert)) = self.bloc_ouvert {
            if ouvert == nature {
                return index;
            }
            self.fermer_bloc(flux);
        }

        let index = self.prochain_index;
        self.prochain_index += 1;
        let contenu = match nature {
            Bloc::Raisonnement => json!({"type": "thinking", "thinking": ""}),
            Bloc::Texte => json!({"type": "text", "text": ""}),
        };
        ajouter_evenement(
            flux,
            "content_block_start",
            &json!({"type": "content_block_start", "index": index, "content_block": contenu}),
        );
        self.bloc_ouvert = Some((index, nature));
        index
    }

    /// Ferme le bloc ouvert, s'il y en a un.
    fn fermer_bloc(&mut self, flux: &mut String) {
        if let Some((index, _)) = self.bloc_ouvert.take() {
            ajouter_evenement(
                flux,
                "content_block_stop",
                &json!({"type": "content_block_stop", "index": index}),
            );
        }
    }

    /// Dernier acte : le texte que le portillon retenait, les appels d'outils
    /// corrigés, le motif d'arrêt et l'usage.
    ///
    /// La réponse corrigée est retraduite par le chemin habituel plutôt que
    /// démontée à la main : les blocs `tool_use`, le motif d'arrêt et les pertes
    /// de traduction sont ainsi calculés exactement comme sur le chemin non
    /// streamé.
    fn clore(&mut self, flux: &mut String, reponse: &ChatCompletionResponse, texte_emis: usize) {
        let traduite = match translate::openai_to_anthropic(reponse.clone()) {
            Ok(traduite) => traduite,
            Err(erreur) => {
                tracing::error!("Retraduction de fin de flux en échec : {:#}", erreur);
                self.fermer_bloc(flux);
                ajouter_evenement(flux, "message_stop", &json!({"type": "message_stop"}));
                return;
            }
        };
        self.metriques.enregistrer_traduction(&traduite.pertes);
        if let Some(motif) = &traduite.reponse.stop_reason {
            self.metriques.enregistrer_stop_reason(motif);
        }

        // Le texte que le portillon retenait encore.
        if let Some(reste) = texte_restant(&traduite.reponse.content, texte_emis) {
            let index = self.ouvrir_bloc(flux, Bloc::Texte);
            ajouter_delta(flux, index, json!({"type": "text_delta", "text": reste}));
        }
        self.fermer_bloc(flux);

        // Les appels d'outils n'ont pas été relayés au fil de l'eau : ils
        // sortent ici, une fois corrigés, chacun dans son propre bloc.
        for bloc in &traduite.reponse.content {
            if let ant::ContentBlock::ToolUse { id, name, input } = bloc {
                let index = self.prochain_index;
                self.prochain_index += 1;
                ajouter_evenement(
                    flux,
                    "content_block_start",
                    &json!({
                        "type": "content_block_start",
                        "index": index,
                        "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}
                    }),
                );
                ajouter_delta(
                    flux,
                    index,
                    json!({"type": "input_json_delta", "partial_json": input.to_string()}),
                );
                ajouter_evenement(
                    flux,
                    "content_block_stop",
                    &json!({"type": "content_block_stop", "index": index}),
                );
            }
        }

        let message_delta = json!({
            "type": "message_delta",
            "delta": {
                "stop_reason": traduite.reponse.stop_reason,
                "stop_sequence": traduite.reponse.stop_sequence
            },
            "usage": {
                "input_tokens": traduite.reponse.usage.input_tokens,
                "output_tokens": traduite.reponse.usage.output_tokens
            }
        });
        ajouter_evenement(flux, "message_delta", &message_delta);
        ajouter_evenement(flux, "message_stop", &json!({"type": "message_stop"}));
    }
}

/// Écrit un `content_block_delta` portant le delta donné.
fn ajouter_delta(flux: &mut String, index: usize, delta: serde_json::Value) {
    ajouter_evenement(
        flux,
        "content_block_delta",
        &json!({"type": "content_block_delta", "index": index, "delta": delta}),
    );
}

/// La part du bloc texte que le client n'a pas encore reçue.
///
/// Vaut `None` quand tout est déjà parti, mais aussi quand l'intercepteur a
/// remplacé le texte par un appel d'outil : il ne reste alors aucun bloc texte.
fn texte_restant(blocs: &[ant::ContentBlock], texte_emis: usize) -> Option<String> {
    let texte = blocs.iter().find_map(|bloc| match bloc {
        ant::ContentBlock::Text { text } => Some(text),
        _ => None,
    })?;
    let reste = texte.get(texte_emis..)?;
    (!reste.is_empty()).then(|| reste.to_string())
}

#[cfg(test)]
mod tests;
