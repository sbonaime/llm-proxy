//! # Conversion au format SSE (Server-Sent Events)
//!
//! Ce module contient la logique de conversion d'une réponse complète
//! (`ChatCompletionResponse`) en format de streaming SSE compatible avec
//! l'API OpenAI.
//!
//! ## Format SSE
//!
//! Le format SSE est un flux de texte où chaque événement est préfixé par
//! `data: ` :
//! ```text
//! data: {"id":"...", "object":"chat.completion.chunk", ...}
//!
//! data: {"id":"...", ...}
//!
//! data: [DONE]
//!
//! ```
//!
//! ## Structure des chunks
//!
//! 1. **Chunk initial** : Contient uniquement le rôle de l'assistant
//! 2. **Chunks de contenu** : Contiennent le texte ou les tool_calls
//! 3. **Chunk final** : Contient le `finish_reason` et les métadonnées d'usage
//! 4. **Marqueur de fin** : Message `[DONE]` signalant la fin du flux

use crate::models::openai::{
    ChatCompletionChunk, ChatCompletionResponse, Choice, ChunkChoice, Delta, FunctionCallDelta,
    MessageContent, ToolCallDelta,
};

/// Convertit une ChatCompletionResponse en format SSE (Server-Sent Events)
///
/// Cette fonction transforme une réponse complète en un flux SSE compatible avec l'API OpenAI.
/// Chaque événement est formaté selon le protocole SSE avec le préfixe `data: `.
///
/// # Arguments
/// * `reponse` - La réponse complète à convertir en flux SSE
///
/// # Retour
/// Une chaîne de caractères contenant tous les événements SSE formatés
///
/// # Format généré
/// - Un chunk initial avec le rôle
/// - Un ou plusieurs chunks avec le contenu/tool_calls
/// - Un chunk final avec `finish_reason` et statistiques d'usage
/// - Un marqueur `[DONE]` de fin de flux
pub fn convert_to_sse(reponse: ChatCompletionResponse) -> Result<String, anyhow::Error> {
    let mut sortie_sse = String::new();

    for choix in &reponse.choices {
        ecrire_evenement(&mut sortie_sse, &chunk_de_role(&reponse, choix))?;

        // Le raisonnement précède la réponse, dans son propre chunk : c'est
        // l'ordre dans lequel le modèle l'a produit, et celui qu'un client qui
        // l'affiche à part attend.
        if let Some(chunk) = chunk_de_raisonnement(&reponse, choix) {
            ecrire_evenement(&mut sortie_sse, &chunk)?;
        }

        if let Some(chunk) = chunk_de_contenu(&reponse, choix) {
            ecrire_evenement(&mut sortie_sse, &chunk)?;
        }

        ecrire_evenement(&mut sortie_sse, &chunk_final(&reponse, choix))?;
    }

    // Message de terminaison SSE.
    sortie_sse.push_str("data: [DONE]\n\n");

    Ok(sortie_sse)
}

/// Sérialise un chunk et l'ajoute au flux sous la forme `data: <json>` suivie
/// d'une ligne vide, comme l'exige le format SSE.
fn ecrire_evenement(sortie: &mut String, chunk: &ChatCompletionChunk) -> Result<(), anyhow::Error> {
    sortie.push_str("data: ");
    sortie.push_str(&serde_json::to_string(chunk)?);
    sortie.push_str("\n\n");
    Ok(())
}

/// Enveloppe commune aux trois chunks d'un même choix.
///
/// Les champs d'identité (`id`, `created`, `model`) sont recopiés de la réponse
/// complète : un client qui rassemble le flux retrouve ainsi la même identité
/// sur chaque morceau.
fn enveloppe(reponse: &ChatCompletionResponse, index: u32, delta: Delta) -> ChatCompletionChunk {
    ChatCompletionChunk {
        id: reponse.id.clone(),
        object: "chat.completion.chunk".to_string(),
        created: reponse.created,
        model: reponse.model.clone(),
        choices: vec![ChunkChoice {
            index,
            delta,
            finish_reason: None,
            logprobs: None,
        }],
        usage: None,
        system_fingerprint: None,
    }
}

/// Premier chunk : le rôle seul, sans contenu.
fn chunk_de_role(reponse: &ChatCompletionResponse, choix: &Choice) -> ChatCompletionChunk {
    enveloppe(
        reponse,
        choix.index,
        Delta {
            role: Some(choix.message.role.clone()),
            content: None,
            tool_calls: None,
            reasoning: None,
            reasoning_content: None,
        },
    )
}

/// Chunk de raisonnement, ou `None` si le modèle n'en a pas produit.
///
/// Les deux champs sont recopiés tels quels : Albert renseigne l'un ou l'autre
/// selon le moteur, et un client qui ne lit que le sien le retrouve sous le nom
/// qu'il attend. Sans ce chunk, le raisonnement n'atteignait le client qu'en
/// réponse non streamée, c'est-à-dire presque jamais.
fn chunk_de_raisonnement(
    reponse: &ChatCompletionResponse,
    choix: &Choice,
) -> Option<ChatCompletionChunk> {
    choix.message.raisonnement()?;

    Some(enveloppe(
        reponse,
        choix.index,
        Delta {
            role: None,
            content: None,
            tool_calls: None,
            reasoning: choix.message.reasoning.clone(),
            reasoning_content: choix.message.reasoning_content.clone(),
        },
    ))
}

/// Chunk de contenu, ou `None` quand il n'y a rien à émettre.
///
/// Se fier à `content.is_some()` émettrait un chunk vide, donc un message perdu,
/// quand le contenu est multimodal sans appel d'outil : le test porte sur le
/// texte réellement extrait.
fn chunk_de_contenu(
    reponse: &ChatCompletionResponse,
    choix: &Choice,
) -> Option<ChatCompletionChunk> {
    let texte = texte_du_message(choix);
    let outils = deltas_outils(choix);

    if texte.is_none() && outils.is_none() {
        return None;
    }

    Some(enveloppe(
        reponse,
        choix.index,
        Delta {
            role: None,
            content: texte,
            tool_calls: outils,
            reasoning: None,
            reasoning_content: None,
        },
    ))
}

/// Extrait le texte du message.
///
/// Albert renvoie toujours du `Text` en réponse ; le format `Parts`
/// (multimodal) n'apparaît qu'en entrée et n'a pas de représentation SSE, d'où
/// le `None` dans ce cas.
fn texte_du_message(choix: &Choice) -> Option<String> {
    choix
        .message
        .content
        .as_ref()
        .and_then(|contenu| match contenu {
            MessageContent::Text(texte) => Some(texte.clone()),
            MessageContent::Parts(_) => None,
        })
}

/// Traduit les appels d'outils en deltas de streaming, numérotés dans l'ordre.
///
/// Partagée avec l'émetteur du chemin streamé ([`crate::flux::openai`]) : les
/// deux découpent les mêmes appels d'outils de la même façon, seul le moment
/// diffère.
pub(crate) fn deltas_outils(choix: &Choice) -> Option<Vec<ToolCallDelta>> {
    choix.message.tool_calls.as_ref().map(|appels| {
        appels
            .iter()
            .enumerate()
            .map(|(i, appel)| ToolCallDelta {
                index: i as u32,
                id: Some(appel.id.clone()),
                tool_type: Some(appel.tool_type.clone()),
                function: Some(FunctionCallDelta {
                    name: Some(appel.function.name.clone()),
                    arguments: Some(appel.function.arguments.clone()),
                }),
            })
            .collect()
    })
}

/// Dernier chunk : le motif d'arrêt et les statistiques d'usage.
fn chunk_final(reponse: &ChatCompletionResponse, choix: &Choice) -> ChatCompletionChunk {
    let mut chunk = enveloppe(
        reponse,
        choix.index,
        Delta {
            role: None,
            content: None,
            tool_calls: None,
            reasoning: None,
            reasoning_content: None,
        },
    );

    chunk.choices[0].finish_reason = choix.finish_reason.clone();
    chunk.usage = reponse.usage.clone();
    chunk.system_fingerprint = reponse.system_fingerprint.clone();
    chunk
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{
        ChatCompletionResponse, Choice, FunctionCall, Message, MessageContent, ToolCall, Usage,
    };

    #[test]
    fn test_convert_simple_text_response() {
        let response = ChatCompletionResponse {
            id: "test-123".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "test-model".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: Some(MessageContent::Text("Hello!".to_string())),
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
                    reasoning: None,
                    reasoning_content: None,
                },
                finish_reason: Some("stop".to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 10,
                completion_tokens: 5,
                total_tokens: 15,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
            service_tier: None,
        };

        let sse = convert_to_sse(response).unwrap();

        // Vérifier la présence des éléments clés
        assert!(sse.contains("data: "));
        assert!(sse.contains("\"object\":\"chat.completion.chunk\""));
        assert!(sse.contains("\"role\":\"assistant\""));
        assert!(sse.contains("Hello!"));
        assert!(sse.contains("\"finish_reason\":\"stop\""));
        assert!(sse.ends_with("data: [DONE]\n\n"));

        // Vérifier qu'il y a bien 3 chunks + [DONE] (4 "data:" au total)
        assert_eq!(sse.matches("data: ").count(), 4);
    }

    /// Construit une réponse d'un seul message, pour les tests de raisonnement.
    fn reponse_avec(message: Message) -> ChatCompletionResponse {
        ChatCompletionResponse {
            id: "test-raisonnement".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "openweight-code-2".to_string(),
            choices: vec![Choice {
                index: 0,
                message,
                finish_reason: Some("stop".to_string()),
                logprobs: None,
            }],
            usage: None,
            system_fingerprint: None,
            service_tier: None,
        }
    }

    #[test]
    fn le_raisonnement_est_emis_dans_son_propre_chunk_avant_le_contenu() {
        let response = reponse_avec(Message {
            role: "assistant".to_string(),
            content: Some(MessageContent::Text("4".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: Some("Deux plus deux font quatre.".to_string()),
            reasoning_content: None,
        });

        let sse = convert_to_sse(response).unwrap();

        assert!(sse.contains("\"reasoning\":\"Deux plus deux font quatre.\""));
        // Rôle, raisonnement, contenu, chunk final, puis [DONE].
        assert_eq!(sse.matches("data: ").count(), 5);

        let position_raisonnement = sse.find("Deux plus deux").expect("raisonnement attendu");
        let position_contenu = sse.find("\"content\":\"4\"").expect("contenu attendu");
        assert!(position_raisonnement < position_contenu);
    }

    /// Le nom du champ reçu est conservé : un client qui ne lit que
    /// `reasoning_content` le retrouve sous ce nom, et rien n'est émis en double.
    #[test]
    fn le_nom_du_champ_de_raisonnement_est_conserve() {
        let response = reponse_avec(Message {
            role: "assistant".to_string(),
            content: Some(MessageContent::Text("4".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: None,
            reasoning_content: Some("Deux plus deux font quatre.".to_string()),
        });

        let sse = convert_to_sse(response).unwrap();

        assert!(sse.contains("\"reasoning_content\":\"Deux plus deux font quatre.\""));
        assert!(!sse.contains("\"reasoning\":\""));
    }

    #[test]
    fn sans_raisonnement_le_flux_est_inchange() {
        let response = reponse_avec(Message {
            role: "assistant".to_string(),
            content: Some(MessageContent::Text("4".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: None,
            reasoning_content: None,
        });

        let sse = convert_to_sse(response).unwrap();

        assert!(!sse.contains("reasoning"));
        assert_eq!(sse.matches("data: ").count(), 4);
    }

    #[test]
    fn test_convert_tool_calls_response() {
        let response = ChatCompletionResponse {
            id: "test-456".to_string(),
            object: "chat.completion".to_string(),
            created: 1234567890,
            model: "test-model".to_string(),
            choices: vec![Choice {
                index: 0,
                message: Message {
                    role: "assistant".to_string(),
                    content: None,
                    tool_calls: Some(vec![ToolCall {
                        id: "call_123".to_string(),
                        tool_type: "function".to_string(),
                        function: FunctionCall {
                            name: "get_weather".to_string(),
                            arguments: r#"{"city":"Paris"}"#.to_string(),
                        },
                    }]),
                    tool_call_id: None,
                    name: None,
                    reasoning: None,
                    reasoning_content: None,
                },
                finish_reason: Some("tool_calls".to_string()),
                logprobs: None,
            }],
            usage: Some(Usage {
                prompt_tokens: 20,
                completion_tokens: 10,
                total_tokens: 30,
                cost: None,
                carbon: None,
                requests: None,
            }),
            system_fingerprint: None,
            service_tier: None,
        };

        let sse = convert_to_sse(response).unwrap();

        // Vérifier la présence des tool_calls
        assert!(sse.contains("\"tool_calls\""));
        assert!(sse.contains("\"name\":\"get_weather\""));
        assert!(sse.contains("\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\""));
        assert!(sse.contains("\"finish_reason\":\"tool_calls\""));
        assert!(sse.ends_with("data: [DONE]\n\n"));
    }
}
