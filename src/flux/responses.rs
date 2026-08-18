//! Émetteur SSE au format Responses (`/v1/responses`).
//!
//! Chaque événement est un objet autonome nommé par son champ `type`. Pas de
//! marqueur `[DONE]` à la fin : le client lit chaque ligne `data:` comme du
//! JSON et échouerait dessus.
//!
//! Seuls les événements utiles sont émis (ouverture, deltas de texte,
//! clôture) ; la spécification en prévoit une douzaine d'autres.

use super::{Emetteur, Evenement};
use crate::models::openai::ChatCompletionResponse;
use crate::translate::responses::{
    identifiant_message, identifiant_reponse, items_sortie, openai_to_responses,
};
use serde_json::{json, Value};

/// État de l'émission : l'identité de la réponse, recopiée sur les événements.
#[derive(Default)]
pub(crate) struct EmetteurResponses {
    id: String,
    modele: String,
    created: u64,
}

impl Emetteur for EmetteurResponses {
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
                self.ouverture()
            }
            // Le seul client Responses connu ignore ces événements.
            Evenement::Raisonnement { .. } => Vec::new(),
            Evenement::Texte(morceau) => self.morceau_de_texte(morceau),
            Evenement::Fin {
                reponse,
                texte_emis,
            } => self.clore(reponse, texte_emis),
            Evenement::Erreur(message) => self.erreur(message),
        }
    }
}

impl EmetteurResponses {
    /// Annonce la réponse, encore vide.
    fn ouverture(&self) -> Vec<u8> {
        self.evenement(
            "response.created",
            json!({
                "type": "response.created",
                "response": {
                    "id": identifiant_reponse(&self.id),
                    "object": "response",
                    "created_at": self.created,
                    "status": "in_progress",
                    "model": self.modele,
                    "output": [],
                },
            }),
        )
    }

    /// Un morceau de texte qui s'ajoute au message en cours.
    fn morceau_de_texte(&self, morceau: &str) -> Vec<u8> {
        self.evenement(
            "response.output_text.delta",
            json!({
                "type": "response.output_text.delta",
                "item_id": identifiant_message(&self.id),
                "output_index": 0,
                "content_index": 0,
                "delta": morceau,
            }),
        )
    }

    /// Le texte que le portillon retenait, les appels d'outils corrigés,
    /// puis la réponse complète.
    fn clore(&mut self, reponse: &ChatCompletionResponse, texte_emis: usize) -> Vec<u8> {
        let mut sortie = Vec::new();

        if let Some(reste) = texte_restant(reponse, texte_emis) {
            sortie.extend(self.morceau_de_texte(&reste));
        }

        for (rang, item) in items_sortie(reponse)
            .into_iter()
            .filter(|item| item["type"] == "function_call")
            .enumerate()
        {
            sortie.extend(self.evenement(
                "response.output_item.done",
                json!({
                    "type": "response.output_item.done",
                    "output_index": rang,
                    "item": item,
                }),
            ));
        }

        sortie.extend(self.evenement(
            "response.completed",
            json!({
                "type": "response.completed",
                "response": openai_to_responses(reponse),
            }),
        ));

        sortie
    }

    /// Erreur en cours de flux. Le client la reconnaît au champ `error`.
    fn erreur(&self, message: &str) -> Vec<u8> {
        self.evenement(
            "error",
            json!({
                "type": "error",
                "error": {
                    "type": "upstream_error",
                    "code": "upstream_error",
                    "message": message,
                },
            }),
        )
    }

    /// Sérialise un événement nommé, sous la forme `event:` puis `data:`.
    fn evenement(&self, nom: &str, corps: Value) -> Vec<u8> {
        match serde_json::to_string(&corps) {
            Ok(json) => format!("event: {}\ndata: {}\n\n", nom, json).into_bytes(),
            Err(erreur) => {
                tracing::error!("Événement Responses insérialisable : {}", erreur);
                Vec::new()
            }
        }
    }
}

/// Fabrique le flux depuis une réponse déjà entière.
///
/// Sert quand `STREAM_ENABLED=false` : le client veut un flux, Albert a
/// répondu d'un bloc.
pub(crate) fn flux_depuis_reponse(reponse: &ChatCompletionResponse) -> String {
    let mut emetteur = EmetteurResponses::default();
    let mut sortie = emetteur.rendre(Evenement::Debut {
        id: &reponse.id,
        modele: &reponse.model,
        created: reponse.created,
    });
    sortie.extend(emetteur.rendre(Evenement::Fin {
        reponse,
        texte_emis: 0,
    }));

    String::from_utf8(sortie).unwrap_or_default()
}

/// Le texte de la réponse corrigée que le client n'a pas encore reçu.
fn texte_restant(reponse: &ChatCompletionResponse, texte_emis: usize) -> Option<String> {
    let choix = reponse.choices.first()?;
    let texte = crate::translate::responses::texte_du_message(&choix.message);
    let reste = texte.get(texte_emis..)?;
    (!reste.is_empty()).then(|| reste.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Choice, FunctionCall, Message, MessageContent, ToolCall, Usage};

    fn message(texte: &str) -> Message {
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

    fn reponse(message: Message) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "abc".to_string(),
            object: "chat.completion".to_string(),
            created: 1234,
            model: "openweight-medium".to_string(),
            choices: vec![Choice {
                index: 0,
                message,
                finish_reason: Some("stop".to_string()),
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

    fn en_chaine(octets: Vec<u8>) -> String {
        String::from_utf8(octets).expect("sortie SSE en UTF-8")
    }

    #[test]
    fn l_ouverture_annonce_la_reponse() {
        let mut emetteur = EmetteurResponses::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Debut {
            id: "abc",
            modele: "m",
            created: 42,
        }));

        assert!(sortie.starts_with("event: response.created\ndata: "));
        assert!(sortie.contains("\"id\":\"resp_abc\""));
        assert!(sortie.ends_with("\n\n"));
    }

    #[test]
    fn un_morceau_de_texte_part_en_delta() {
        let mut emetteur = EmetteurResponses::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Texte("Bonjour")));

        assert!(sortie.contains("\"type\":\"response.output_text.delta\""));
        assert!(sortie.contains("\"delta\":\"Bonjour\""));
    }

    /// Un `[DONE]` ferait échouer la lecture JSON du client.
    #[test]
    fn la_cloture_ne_pose_aucun_marqueur_de_fin() {
        let mut emetteur = EmetteurResponses::default();
        let reponse = reponse(message("Bonjour les amis"));

        let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
            reponse: &reponse,
            texte_emis: "Bonjour".len(),
        }));

        assert!(sortie.contains("\"delta\":\" les amis\""));
        assert!(sortie.contains("\"type\":\"response.completed\""));
        assert!(sortie.contains("\"inputTokens\":7"));
        assert!(!sortie.contains("[DONE]"));
    }

    #[test]
    fn les_appels_d_outils_sortent_a_la_cloture() {
        let mut message = message("");
        message.content = None;
        message.tool_calls = Some(vec![ToolCall {
            id: "call_1".to_string(),
            tool_type: "function".to_string(),
            function: FunctionCall {
                name: "lire_fichier".to_string(),
                arguments: "{\"chemin\":\"/etc/hostname\"}".to_string(),
            },
        }]);
        let reponse = reponse(message);

        let mut emetteur = EmetteurResponses::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Fin {
            reponse: &reponse,
            texte_emis: 0,
        }));

        assert!(sortie.contains("event: response.output_item.done"));
        assert!(sortie.contains("\"name\":\"lire_fichier\""));
        assert!(sortie.contains("\"callId\":\"call_1\""));
    }

    /// Même séquence que le relais au fil de l'eau.
    #[test]
    fn le_flux_depuis_une_reponse_entiere_est_complet() {
        let sortie = flux_depuis_reponse(&reponse(message("Bonjour")));

        assert!(sortie.starts_with("event: response.created\n"));
        assert!(sortie.contains("\"delta\":\"Bonjour\""));
        assert!(sortie.contains("\"type\":\"response.completed\""));
    }

    #[test]
    fn une_erreur_est_annoncee_par_le_champ_error() {
        let mut emetteur = EmetteurResponses::default();
        let sortie = en_chaine(emetteur.rendre(Evenement::Erreur("connexion coupée")));

        assert!(sortie.starts_with("event: error\n"));
        assert!(sortie.contains("connexion coupée"));
        assert!(!sortie.contains("[DONE]"));
    }
}
