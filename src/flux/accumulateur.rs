//! Reconstitution de la réponse complète à partir des deltas.
//!
//! Le flux part chez le client au fil de l'eau, mais le proxy doit malgré tout
//! disposer de la réponse entière à la fin : c'est elle que le pipeline de
//! correction des appels d'outils prend en entrée, et c'est elle qui alimente
//! le log de contexte et les compteurs. L'accumulateur la reconstruit au
//! passage, sans rien retarder.

use super::ChampRaisonnement;
use crate::models::openai::{
    ChatCompletionChunk, ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent,
    ToolCall, Usage,
};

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
    finish_reason: Option<String>,
    usage: Option<Usage>,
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

        // Albert émet deux chunks d'usage : celui de vLLM, puis le sien, qui
        // porte en plus le coût et l'empreinte carbone. Le dernier reçu gagne,
        // c'est la comptabilité d'Albert, celle que le chemin non streamé voit.
        if chunk.usage.is_some() {
            self.usage = chunk.usage;
        }
        if chunk.system_fingerprint.is_some() {
            self.system_fingerprint = chunk.system_fingerprint;
        }

        let Some(choix) = chunk.choices.into_iter().next() else {
            return;
        };

        if let Some(role) = choix.delta.role {
            self.role = Some(role);
        }
        if let Some(contenu) = choix.delta.content {
            self.texte.push_str(&contenu);
        }
        // Les deux noms du raisonnement sont accumulés séparément : Albert n'en
        // renseigne qu'un selon le moteur, et le relayer sous le nom reçu évite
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
    }

    /// Fusionne un fragment d'appel d'outil dans l'appel de même index.
    ///
    /// Le premier fragment porte l'identifiant, le type et le nom ; les suivants
    /// n'apportent que des morceaux d'arguments, à concaténer dans l'ordre.
    fn absorber_outil(&mut self, appel: crate::models::openai::ToolCallDelta) {
        let index = appel.index as usize;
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

    /// Le raisonnement reçu jusqu'ici, et sous quel nom Albert l'a renseigné.
    ///
    /// Un seul des deux champs est jamais alimenté ; `reasoning` sert de
    /// convention par défaut tant qu'aucun raisonnement n'est arrivé.
    pub(crate) fn raisonnement(&self) -> (&str, ChampRaisonnement) {
        if !self.reasoning_content.is_empty() {
            return (&self.reasoning_content, ChampRaisonnement::ReasoningContent);
        }
        (&self.reasoning, ChampRaisonnement::Reasoning)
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
mod tests {
    use super::*;

    /// Construit un chunk portant un unique delta.
    fn chunk(delta: serde_json::Value) -> ChatCompletionChunk {
        serde_json::from_value(serde_json::json!({
            "id": "chatcmpl-1",
            "object": "chat.completion.chunk",
            "created": 1785848033_u64,
            "model": "Qwen/Qwen3-Coder-30B",
            "choices": [{"index": 0, "delta": delta}]
        }))
        .expect("chunk de test valide")
    }

    #[test]
    fn les_fragments_de_texte_sont_recolles_dans_l_ordre() {
        let mut acc = Accumulateur::default();
        acc.absorber(chunk(
            serde_json::json!({"role": "assistant", "content": ""}),
        ));
        acc.absorber(chunk(serde_json::json!({"content": "Bonjour"})));
        acc.absorber(chunk(serde_json::json!({"content": " les amis"})));

        assert_eq!(acc.texte(), "Bonjour les amis");

        let reponse = acc.en_reponse();
        assert_eq!(reponse.id, "chatcmpl-1");
        assert_eq!(
            reponse.choices[0].message.content,
            Some(MessageContent::Text("Bonjour les amis".to_string()))
        );
    }

    /// Le cas observé sur Albert : le premier fragment nomme l'outil, les
    /// suivants n'apportent que des morceaux d'arguments.
    #[test]
    fn les_arguments_d_un_outil_sont_recolles_par_index() {
        let mut acc = Accumulateur::default();
        acc.absorber(chunk(serde_json::json!({
            "tool_calls": [{"id": "call_42", "type": "function", "index": 0,
                            "function": {"name": "lire_fichier", "arguments": ""}}]
        })));
        acc.absorber(chunk(serde_json::json!({
            "tool_calls": [{"index": 0, "function": {"arguments": "{\"chemin\":"}}]
        })));
        acc.absorber(chunk(serde_json::json!({
            "tool_calls": [{"index": 0, "function": {"arguments": " \"/etc/hostname\"}"}}]
        })));

        let reponse = acc.en_reponse();
        let appels = reponse.choices[0]
            .message
            .tool_calls
            .as_ref()
            .expect("un appel d'outil attendu");
        assert_eq!(appels.len(), 1);
        assert_eq!(appels[0].id, "call_42");
        assert_eq!(appels[0].function.name, "lire_fichier");
        assert_eq!(
            appels[0].function.arguments,
            "{\"chemin\": \"/etc/hostname\"}"
        );
    }

    #[test]
    fn deux_outils_paralleles_ne_se_melangent_pas() {
        let mut acc = Accumulateur::default();
        acc.absorber(chunk(serde_json::json!({
            "tool_calls": [{"id": "a", "index": 0, "function": {"name": "un", "arguments": "{\"x\":1}"}}]
        })));
        acc.absorber(chunk(serde_json::json!({
            "tool_calls": [{"id": "b", "index": 1, "function": {"name": "deux", "arguments": "{\"y\":2}"}}]
        })));

        let reponse = acc.en_reponse();
        let appels = reponse.choices[0].message.tool_calls.clone().unwrap();
        assert_eq!(appels.len(), 2);
        assert_eq!(appels[0].function.name, "un");
        assert_eq!(appels[1].function.arguments, "{\"y\":2}");
    }

    /// Albert envoie deux chunks d'usage aux comptes différents : celui qui
    /// compte pour la facturation et les métriques est le dernier.
    #[test]
    fn le_dernier_usage_recu_gagne() {
        let mut acc = Accumulateur::default();
        let mut premier = chunk(serde_json::json!({"content": "x"}));
        premier.usage = Some(Usage {
            prompt_tokens: 15,
            completion_tokens: 5,
            total_tokens: 20,
            cost: None,
            carbon: None,
            requests: None,
        });
        let mut second = chunk(serde_json::json!({}));
        second.choices.clear();
        second.usage = Some(Usage {
            prompt_tokens: 7,
            completion_tokens: 4,
            total_tokens: 11,
            cost: Some(0.0),
            carbon: None,
            requests: Some(1),
        });

        acc.absorber(premier);
        acc.absorber(second);

        let usage = acc.en_reponse().usage.expect("usage attendu");
        assert_eq!(usage.prompt_tokens, 7);
        assert_eq!(usage.requests, Some(1));
    }

    /// Le nom du champ de raisonnement reçu doit être conservé, sans quoi un
    /// client qui ne lit que le sien ne verrait rien.
    #[test]
    fn le_raisonnement_garde_le_nom_de_champ_recu() {
        let mut acc = Accumulateur::default();
        acc.absorber(chunk(serde_json::json!({"reasoning": "Deux plus"})));
        acc.absorber(chunk(
            serde_json::json!({"reasoning": " deux font quatre."}),
        ));

        let message = acc.en_reponse().choices[0].message.clone();
        assert_eq!(
            message.reasoning.as_deref(),
            Some("Deux plus deux font quatre.")
        );
        assert!(message.reasoning_content.is_none());
    }

    #[test]
    fn le_motif_d_arret_est_retenu() {
        let mut acc = Accumulateur::default();
        acc.absorber(chunk(serde_json::json!({"content": "x"})));
        let mut dernier = chunk(serde_json::json!({"content": ""}));
        dernier.choices[0].finish_reason = Some("tool_calls".to_string());
        acc.absorber(dernier);

        assert_eq!(
            acc.en_reponse().choices[0].finish_reason.as_deref(),
            Some("tool_calls")
        );
    }

    /// Un flux vide (Albert coupe avant tout contenu) ne doit pas paniquer.
    #[test]
    fn un_flux_vide_produit_une_reponse_vide_exploitable() {
        let reponse = Accumulateur::default().en_reponse();
        assert_eq!(reponse.choices.len(), 1);
        assert!(reponse.choices[0].message.content.is_none());
        assert!(reponse.choices[0].message.tool_calls.is_none());
    }
}
