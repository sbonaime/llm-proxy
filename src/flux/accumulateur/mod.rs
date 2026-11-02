//! Reconstitution de la réponse complète à partir des deltas.
//!
//! Le flux part chez le client au fil de l'eau, mais le proxy doit malgré tout
//! disposer de la réponse entière à la fin : c'est elle que le pipeline de
//! correction des appels d'outils prend en entrée et c'est elle qui alimente
//! le log de contexte et les compteurs. L'accumulateur la reconstruit au
//! passage, sans rien retarder.

use super::ChampRaisonnement;
use crate::models::openai::{
    ChatCompletionChunk, ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent,
    ToolCall, Usage,
};

/// Nombre maximal d'appels d'outils dans une réponse. Au-delà, l'index vient
/// d'un flux aberrant : le suivre ferait allouer sans limite.
const MAX_OUTILS: usize = 64;

/// Ce que le premier chunk fixe pour toute la réponse.
struct Identite {
    id: String,
    modele: String,
    created: u64,
}

/// Un appel d'outil en cours de réception, dont les arguments arrivent par
/// fragments successifs.
#[derive(Default)]
struct OutilEnCours {
    id: String,
    tool_type: String,
    nom: String,
    arguments: String,
}

/// Assemble les deltas d'un flux en une réponse complète.
#[derive(Default)]
pub(crate) struct Accumulateur {
    identite: Option<Identite>,
    role: Option<String>,
    texte: String,
    reasoning: String,
    reasoning_content: String,
    outils: Vec<OutilEnCours>,
    /// Logprobs pas encore émis, chacun avec la longueur du texte à l'arrivée
    /// de son chunk : il sort avec le morceau qui porte ce texte.
    logprobs: Vec<(usize, serde_json::Value)>,
    finish_reason: Option<String>,
    usage: Option<Usage>,
    /// Jetons d'entrée du dernier bloc d'usage non nul : le compte d'Albert,
    /// celui que son limiteur TPM applique.
    jetons_factures: Option<u32>,
    system_fingerprint: Option<String>,
}

impl Accumulateur {
    /// Intègre un chunk du flux.
    ///
    /// Seul le premier choix est suivi : le proxy ne demande jamais `n > 1` et
    /// les deux clients qu'il sert n'en attendent qu'un.
    pub(crate) fn absorber(&mut self, chunk: ChatCompletionChunk) {
        if self.identite.is_none() {
            self.identite = Some(Identite {
                id: chunk.id,
                modele: chunk.model,
                created: chunk.created,
            });
        }

        // Avant sa 0.9.1, Albert émettait deux chunks d'usage : celui de vLLM,
        // puis le sien. Le plus grand compte d'entrée va au client, c'est ce
        // que le modèle a lu ; le dernier non nul au régulateur, c'est ce
        // qu'Albert facture. Depuis, il n'en émet qu'un, qui sert aux deux.
        if let Some(mut usage) = chunk.usage {
            if usage.prompt_tokens > 0 {
                self.jetons_factures = Some(usage.prompt_tokens);
            }
            let deja_vu = self.usage.as_ref().map_or(0, |u| u.prompt_tokens);
            if deja_vu > usage.prompt_tokens {
                usage.prompt_tokens = deja_vu;
                usage.total_tokens = deja_vu + usage.completion_tokens;
            }
            // Même règle pour le détail du cache : si le dernier chunk ne le
            // porte pas, on garde celui du chunk de vLLM.
            if usage.prompt_tokens_details.is_none() {
                usage.prompt_tokens_details = self
                    .usage
                    .as_mut()
                    .and_then(|precedent| precedent.prompt_tokens_details.take());
            }
            self.usage = Some(usage);
        }
        if chunk.system_fingerprint.is_some() {
            self.system_fingerprint = chunk.system_fingerprint;
        }

        let Some(mut choix) = chunk.choices.into_iter().next() else {
            return;
        };

        if let Some(role) = choix.delta.role {
            self.role = Some(role);
        }
        if let Some(contenu) = choix.delta.content {
            self.texte.push_str(&contenu);
        }
        // Les deux noms du raisonnement sont accumulés séparément : Albert n'en
        // renseigne qu'un selon le moteur et le relayer sous le nom reçu évite
        // qu'un client qui lit les deux l'affiche en double.
        if let Some(morceau) = choix.delta.reasoning {
            self.reasoning.push_str(&morceau);
        }
        if let Some(morceau) = choix.delta.reasoning_content {
            self.reasoning_content.push_str(&morceau);
        }
        if let Some(appels) = choix.delta.tool_calls {
            for appel in appels {
                self.absorber_outil(appel);
            }
        }
        if choix.finish_reason.is_some() {
            self.finish_reason = choix.finish_reason;
        }
        // Albert en joint aussi au raisonnement et au chunk d'arrêt.
        if let Some(serde_json::Value::Array(entrees)) = choix
            .logprobs
            .as_mut()
            .and_then(|logprobs| logprobs.get_mut("content"))
            .map(serde_json::Value::take)
        {
            let fin = self.texte.len();
            self.logprobs
                .extend(entrees.into_iter().map(|entree| (fin, entree)));
        }
    }

    /// Fusionne un fragment d'appel d'outil dans l'appel de même index.
    ///
    /// Le premier fragment porte l'identifiant, le type et le nom ; les suivants
    /// n'apportent que des morceaux d'arguments, à concaténer dans l'ordre.
    fn absorber_outil(&mut self, appel: crate::models::openai::ToolCallDelta) {
        let index = appel.index as usize;
        if index >= MAX_OUTILS {
            tracing::warn!(
                "Fragment d'appel d'outil ignoré : index {} hors borne",
                index
            );
            return;
        }
        if self.outils.len() <= index {
            self.outils.resize_with(index + 1, OutilEnCours::default);
        }
        let en_cours = &mut self.outils[index];

        if let Some(id) = appel.id {
            en_cours.id = id;
        }
        if let Some(tool_type) = appel.tool_type {
            en_cours.tool_type = tool_type;
        }
        if let Some(fonction) = appel.function {
            if let Some(nom) = fonction.name {
                en_cours.nom = nom;
            }
            if let Some(arguments) = fonction.arguments {
                en_cours.arguments.push_str(&arguments);
            }
        }
    }

    /// Le texte reçu jusqu'ici, tel que le portillon doit l'examiner.
    pub(crate) fn texte(&self) -> &str {
        &self.texte
    }

    /// Le raisonnement reçu jusqu'ici et sous quel nom Albert l'a renseigné.
    ///
    /// Un seul des deux champs est jamais alimenté ; `reasoning` sert de
    /// convention par défaut tant qu'aucun raisonnement n'est arrivé.
    pub(crate) fn raisonnement(&self) -> (&str, ChampRaisonnement) {
        if !self.reasoning_content.is_empty() {
            return (&self.reasoning_content, ChampRaisonnement::ReasoningContent);
        }
        (&self.reasoning, ChampRaisonnement::Reasoning)
    }

    /// Retire et rend les logprobs dont le texte est émis jusqu'à `limite`.
    pub(crate) fn prendre_logprobs(&mut self, limite: usize) -> Vec<serde_json::Value> {
        let nombre = self
            .logprobs
            .iter()
            .take_while(|(fin, _)| *fin <= limite)
            .count();
        self.logprobs
            .drain(..nombre)
            .map(|(_, entree)| entree)
            .collect()
    }

    /// Identité de la réponse, fixée par le premier chunk reçu.
    pub(crate) fn identite(&self) -> (&str, &str, u64) {
        match &self.identite {
            Some(identite) => (&identite.id, &identite.modele, identite.created),
            None => ("", "", 0),
        }
    }

    /// Construit la réponse complète, telle que le pipeline de correction et le
    /// log de contexte l'attendent.
    /// Jetons d'entrée qu'Albert facture pour ce flux, quand il les a donnés.
    pub(crate) fn jetons_factures(&self) -> Option<u32> {
        self.jetons_factures
    }

    pub(crate) fn en_reponse(self) -> ChatCompletionResponse {
        let identite = self.identite.unwrap_or_else(|| Identite {
            id: String::new(),
            modele: String::new(),
            created: 0,
        });

        let tool_calls: Vec<ToolCall> = self
            .outils
            .into_iter()
            .map(|outil| ToolCall {
                id: outil.id,
                // Albert ne renseigne le type qu'au premier fragment ; à défaut,
                // `function` est la seule valeur que la spécification prévoit.
                tool_type: if outil.tool_type.is_empty() {
                    "function".to_string()
                } else {
                    outil.tool_type
                },
                function: FunctionCall {
                    name: outil.nom,
                    arguments: outil.arguments,
                },
            })
            .collect();

        let message = Message {
            role: self.role.unwrap_or_else(|| "assistant".to_string()),
            content: (!self.texte.is_empty()).then_some(MessageContent::Text(self.texte)),
            tool_calls: (!tool_calls.is_empty()).then_some(tool_calls),
            tool_call_id: None,
            name: None,
            reasoning: (!self.reasoning.is_empty()).then_some(self.reasoning),
            reasoning_content: (!self.reasoning_content.is_empty())
                .then_some(self.reasoning_content),
        };

        ChatCompletionResponse {
            id: identite.id,
            object: "chat.completion".to_string(),
            created: identite.created,
            model: identite.modele,
            choices: vec![Choice {
                index: 0,
                message,
                finish_reason: self.finish_reason,
                logprobs: None,
            }],
            usage: self.usage,
            system_fingerprint: self.system_fingerprint,
            service_tier: None,
        }
    }
}

#[cfg(test)]
mod tests;
