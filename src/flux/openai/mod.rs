//! Émetteur SSE au format OpenAI (`/v1/chat/completions`).
//!
//! Même forme de chunks que [`crate::streaming::openai`], à ceci près qu'ils partent au
//! fil de l'eau au lieu d'être découpés depuis une réponse déjà complète.

use super::{ChampRaisonnement, Emetteur, Evenement};
use crate::models::openai::{
    ChatCompletionChunk, ChatCompletionResponse, ChunkChoice, Delta, MessageContent,
};

/// État de l'émission : l'identité de la réponse, recopiée sur chaque chunk.
#[derive(Default)]
pub(crate) struct EmetteurOpenAi {
    id: String,
    modele: String,
    created: u64,
    /// Logprobs en attente du prochain morceau de raisonnement ou de texte.
    logprobs: Vec<serde_json::Value>,
}

impl Emetteur for EmetteurOpenAi {
    fn joindre_logprobs(&mut self, entrees: Vec<serde_json::Value>) {
        self.logprobs.extend(entrees);
    }

    fn rendre(&mut self, evenement: Evenement<'_>) -> Vec<u8> {
        match evenement {
            Evenement::Debut {
                id,
                modele,
                created,
            } => {
                self.id = id.to_string();
                self.modele = modele.to_string();
                self.created = created;
                self.evenement(self.chunk(
                    Delta {
                        role: Some("assistant".to_string()),
                        ..vide()
                    },
                    None,
                ))
            }
            Evenement::Raisonnement { morceau, champ } => {
                let morceau = Some(morceau.to_string());
                let delta = match champ {
                    ChampRaisonnement::Reasoning => Delta {
                        reasoning: morceau,
                        ..vide()
                    },
                    ChampRaisonnement::ReasoningContent => Delta {
                        reasoning_content: morceau,
                        ..vide()
                    },
                };
                let logprobs = self.prendre_logprobs();
                self.evenement(self.chunk(delta, logprobs))
            }
            Evenement::Texte(morceau) => {
                let delta = Delta {
                    content: Some(morceau.to_string()),
                    ..vide()
                };
                let logprobs = self.prendre_logprobs();
                self.evenement(self.chunk(delta, logprobs))
            }
            // Commentaire SSE, que tout parseur ignore : le protocole OpenAI ne
            // prévoit pas d'événement vide.
            Evenement::Ping => b": ping\n\n".to_vec(),
            Evenement::Fin {
                reponse,
                texte_emis,
            } => self.clore(reponse, texte_emis),
            Evenement::Erreur(message) => self.erreur(message),
        }
    }
}

impl EmetteurOpenAi {
    /// Retire les logprobs en attente, sous la forme qu'Albert leur donne.
    fn prendre_logprobs(&mut self) -> Option<serde_json::Value> {
        let entrees = std::mem::take(&mut self.logprobs);
        (!entrees.is_empty()).then(|| serde_json::json!({ "content": entrees }))
    }

    /// Enveloppe un delta dans un chunk portant l'identité de la réponse.
    fn chunk(&self, delta: Delta, logprobs: Option<serde_json::Value>) -> ChatCompletionChunk {
        ChatCompletionChunk {
            id: self.id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: self.created,
            model: self.modele.clone(),
            choices: vec![ChunkChoice {
                index: 0,
                delta,
                finish_reason: None,
                logprobs,
            }],
            usage: None,
            system_fingerprint: None,
        }
    }

    /// Sérialise un chunk sous la forme `data: <json>`, suivie d'une ligne vide.
    fn evenement(&self, chunk: ChatCompletionChunk) -> Vec<u8> {
        match serde_json::to_string(&chunk) {
            Ok(json) => format!("data: {}\n\n", json).into_bytes(),
            Err(erreur) => {
                tracing::error!("Chunk OpenAI insérialisable : {}", erreur);
                Vec::new()
            }
        }
    }

    /// Dernier acte : le texte que le portillon retenait, les appels d'outils
    /// corrigés, le motif d'arrêt et l'usage, puis le marqueur de fin.
    fn clore(&mut self, reponse: &ChatCompletionResponse, texte_emis: usize) -> Vec<u8> {
        let mut sortie = Vec::new();
        let Some(choix) = reponse.choices.first() else {
            sortie.extend_from_slice(b"data: [DONE]\n\n");
            return sortie;
        };

        // Les derniers logprobs suivent le texte restant ; à défaut ils partent
        // avec le motif d'arrêt, là où Albert met celui du jeton de fin.
        let mut logprobs = self.prendre_logprobs();

        if let Some(reste) = texte_restant(&choix.message.content, texte_emis) {
            sortie.extend(self.evenement(self.chunk(
                Delta {
                    content: Some(reste),
                    ..vide()
                },
                logprobs.take(),
            )));
        }

        if let Some(outils) = crate::streaming::openai::deltas_outils(choix) {
            sortie.extend(self.evenement(self.chunk(
                Delta {
                    tool_calls: Some(outils),
                    ..vide()
                },
                None,
            )));
        }

        let mut final_ = self.chunk(vide(), logprobs);
        final_.choices[0].finish_reason = choix.finish_reason.clone();
        final_.usage = reponse.usage.clone();
        final_.system_fingerprint = reponse.system_fingerprint.clone();
        sortie.extend(self.evenement(final_));

        sortie.extend_from_slice(b"data: [DONE]\n\n");
        sortie
    }

    /// Le protocole OpenAI ne prévoit pas d'événement d'erreur en cours de
    /// flux. On relaie tout de même le motif, sous une forme que les clients
    /// savent au moins journaliser, puis on ferme proprement : sans le marqueur
    /// de fin, un client attendrait la suite indéfiniment.
    fn erreur(&self, message: &str) -> Vec<u8> {
        let corps = serde_json::json!({
            "error": {"type": "upstream_error", "message": message}
        });
        format!("data: {}\n\ndata: [DONE]\n\n", corps).into_bytes()
    }
}

/// Delta sans aucun champ renseigné, base des deltas partiels.
fn vide() -> Delta {
    Delta {
        role: None,
        content: None,
        tool_calls: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Le texte de la réponse corrigée que le client n'a pas encore reçu.
///
/// Vaut `None` quand tout est déjà parti, mais aussi quand l'intercepteur a
/// retiré le contenu au profit d'un appel d'outil : la borne devient alors
/// hors du texte restant et il n'y a effectivement plus rien à envoyer.
fn texte_restant(contenu: &Option<MessageContent>, texte_emis: usize) -> Option<String> {
    let Some(MessageContent::Text(texte)) = contenu else {
        return None;
    };
    let reste = texte.get(texte_emis..)?;
    (!reste.is_empty()).then(|| reste.to_string())
}

#[cfg(test)]
mod tests;
