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
}

impl Emetteur for EmetteurOpenAi {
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
                self.evenement(self.chunk(Delta {
                    role: Some("assistant".to_string()),
                    ..vide()
                }))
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
                self.evenement(self.chunk(delta))
            }
            Evenement::Texte(morceau) => self.evenement(self.chunk(Delta {
                content: Some(morceau.to_string()),
                ..vide()
            })),
            Evenement::Fin {
                reponse,
                texte_emis,
            } => self.clore(reponse, texte_emis),
            Evenement::Erreur(message) => self.erreur(message),
        }
    }
}

impl EmetteurOpenAi {
    /// Enveloppe un delta dans un chunk portant l'identité de la réponse.
    fn chunk(&self, delta: Delta) -> ChatCompletionChunk {
        ChatCompletionChunk {
            id: self.id.clone(),
            object: "chat.completion.chunk".to_string(),
            created: self.created,
            model: self.modele.clone(),
            choices: vec![ChunkChoice {
                index: 0,
                delta,
                finish_reason: None,
                logprobs: None,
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

        if let Some(reste) = texte_restant(&choix.message.content, texte_emis) {
            sortie.extend(self.evenement(self.chunk(Delta {
                content: Some(reste),
                ..vide()
            })));
        }

        if let Some(outils) = crate::streaming::openai::deltas_outils(choix) {
            sortie.extend(self.evenement(self.chunk(Delta {
                tool_calls: Some(outils),
                ..vide()
            })));
        }

        let mut final_ = self.chunk(vide());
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
/// hors du texte restant, et il n'y a effectivement plus rien à envoyer.
fn texte_restant(contenu: &Option<MessageContent>, texte_emis: usize) -> Option<String> {
    let Some(MessageContent::Text(texte)) = contenu else {
        return None;
    };
    let reste = texte.get(texte_emis..)?;
    (!reste.is_empty()).then(|| reste.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Choice, FunctionCall, Message, ToolCall, Usage};

    fn reponse(message: Message, finish_reason: &str) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "c1".to_string(),
            object: "chat.completion".to_string(),
            created: 1,
            model: "m".to_string(),
            choices: vec![Choice {
                index: 0,
                message,
                finish_reason: Some(finish_reason.to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 7,
                completion_tokens: 4,
                total_tokens: 11,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
            service_tier: None,
        }
    }

    fn message_texte(texte: &str) -> Message {
        Message {
            role: "assistant".to_string(),
            content: Some(MessageContent::Text(texte.to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: None,
            reasoning_content: None,
        }
    }

    fn en_chaine(octets: Vec<u8>) -> String {
        String::from_utf8(octets).expect("sortie SSE en UTF-8")
    }

    #[test]
    fn le_debut_annonce_le_role() {
        let mut emetteur = EmetteurOpenAi::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Debut {
            id: "c1",
            modele: "m",
            created: 42,
        }));

        assert!(sortie.starts_with("data: "));
        assert!(sortie.contains("\"role\":\"assistant\""));
        assert!(sortie.contains("\"id\":\"c1\""));
        assert!(sortie.ends_with("\n\n"));
    }

    #[test]
    fn un_morceau_de_texte_part_tel_quel() {
        let mut emetteur = EmetteurOpenAi::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Texte("Bonjour")));

        assert!(sortie.contains("\"content\":\"Bonjour\""));
    }

    /// Le nom du champ de raisonnement reçu doit être celui qui repart.
    #[test]
    fn le_raisonnement_garde_son_champ() {
        let mut emetteur = EmetteurOpenAi::default();

        let sortie = en_chaine(emetteur.rendre(Evenement::Raisonnement {
            morceau: "je réfléchis",
            champ: ChampRaisonnement::ReasoningContent,
        }));

        assert!(sortie.contains("\"reasoning_content\":\"je réfléchis\""));
        assert!(!sortie.contains("\"reasoning\":\""));
    }

    /// Ce que le portillon retenait doit sortir à la clôture, et une seule fois.
    #[test]
    fn la_cloture_emet_le_texte_restant_puis_le_marqueur_de_fin() {
        let mut emetteur = EmetteurOpenAi::default();
        let reponse = reponse(message_texte("Bonjour les amis"), "stop");

        let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
            reponse: &reponse,
            texte_emis: "Bonjour".len(),
        }));

        assert!(sortie.contains("\"content\":\" les amis\""));
        assert!(sortie.contains("\"finish_reason\":\"stop\""));
        assert!(sortie.contains("\"prompt_tokens\":7"));
        assert!(sortie.ends_with("data: [DONE]\n\n"));
    }

    /// Texte entièrement parti : la clôture ne doit pas le réémettre.
    #[test]
    fn un_texte_deja_entierement_emis_n_est_pas_repete() {
        let mut emetteur = EmetteurOpenAi::default();
        let reponse = reponse(message_texte("Bonjour"), "stop");

        let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
            reponse: &reponse,
            texte_emis: "Bonjour".len(),
        }));

        assert!(!sortie.contains("Bonjour"));
    }

    #[test]
    fn les_appels_d_outils_partent_a_la_cloture() {
        let mut emetteur = EmetteurOpenAi::default();
        let mut message = message_texte("");
        message.content = None;
        message.tool_calls = Some(vec![ToolCall {
            id: "call_1".to_string(),
            tool_type: "function".to_string(),
            function: FunctionCall {
                name: "lire_fichier".to_string(),
                arguments: "{\"chemin\":\"/etc/hostname\"}".to_string(),
            },
        }]);
        let reponse = reponse(message, "tool_calls");

        let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
            reponse: &reponse,
            texte_emis: 0,
        }));

        assert!(sortie.contains("\"tool_calls\""));
        assert!(sortie.contains("\"name\":\"lire_fichier\""));
        assert!(sortie.contains("\"finish_reason\":\"tool_calls\""));
    }

    /// Une erreur en cours de flux doit tout de même fermer le flux, sans quoi
    /// le client attendrait la suite indéfiniment.
    #[test]
    fn une_erreur_ferme_le_flux() {
        let mut emetteur = EmetteurOpenAi::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Erreur("connexion coupée")));

        assert!(sortie.contains("connexion coupée"));
        assert!(sortie.ends_with("data: [DONE]\n\n"));
    }
}
