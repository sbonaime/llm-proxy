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
            // Commentaire SSE, que tout parseur ignore.
            Evenement::Ping => b": ping\n\n".to_vec(),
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
mod tests;
