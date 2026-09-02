//! Sens OpenAI -> Anthropic (traduction de la réponse sortante).

use super::extraction::texte_du_message;
use super::noter;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use anyhow::Result;
use serde_json::json;
use tracing::warn;

/// Résultat d'une traduction de réponse : la réponse Anthropic et ce que la
/// traduction a laissé de côté.
pub struct ReponseTraduite {
    pub reponse: ant::MessagesResponse,
    pub pertes: Vec<&'static str>,
}

/// Convertit une réponse `/v1/chat/completions` en réponse `/v1/messages`.
///
/// La réponse a déjà traversé le pipeline de correction : ses tool calls sont
/// donc du JSON OpenAI propre, prêts à devenir des blocs `tool_use` Anthropic.
pub fn openai_to_anthropic(reponse: oai::ChatCompletionResponse) -> Result<ReponseTraduite> {
    let mut blocs: Vec<ant::ContentBlock> = Vec::new();
    let mut pertes: Vec<&'static str> = Vec::new();
    let mut appel_outil_present = false;
    let mut finish_reason: Option<String> = None;

    // On ne considère que le premier choix : Claude Code n'en attend qu'un.
    if let Some(choix) = reponse.choices.into_iter().next() {
        finish_reason = choix.finish_reason.clone();
        appel_outil_present = blocs_du_choix(choix, &mut blocs, &mut pertes);
    }

    let stop_reason = raison_arret(appel_outil_present, finish_reason.as_deref());
    let usage = usage_traduit(reponse.usage, &mut pertes);

    Ok(ReponseTraduite {
        reponse: ant::MessagesResponse {
            id: reponse.id,
            message_type: "message".to_string(),
            role: "assistant".to_string(),
            model: reponse.model,
            content: blocs,
            stop_reason: Some(stop_reason),
            stop_sequence: None,
            usage,
        },
        pertes,
    })
}

/// Empile les blocs Anthropic d'un choix OpenAI et dit s'il portait un appel
/// d'outil. Le raisonnement précède la réponse, comme chez Anthropic.
fn blocs_du_choix(
    choix: oai::Choice,
    blocs: &mut Vec<ant::ContentBlock>,
    pertes: &mut Vec<&'static str>,
) -> bool {
    if let Some(raisonnement) = choix.message.raisonnement() {
        blocs.push(ant::ContentBlock::Thinking {
            thinking: raisonnement.to_string(),
            // Anthropic signe ses blocs de raisonnement pour les authentifier ;
            // le proxy n'a rien à signer. Claude Code affiche le bloc sans, puis
            // le renvoie dans l'historique, où la traduction l'écarte.
            signature: None,
        });
    }

    if let Some(texte) = texte_du_message(&choix.message.content) {
        if !texte.is_empty() {
            blocs.push(ant::ContentBlock::Text { text: texte });
        }
    }

    let Some(appels) = choix.message.tool_calls else {
        return false;
    };
    let present = !appels.is_empty();
    for appel in appels {
        blocs.push(bloc_tool_use(appel, pertes));
    }
    present
}

/// Traduit le bloc `usage`. Sans lui la consommation est inconnue : on rend
/// zéro, mais on le signale, sinon le client croirait la requête gratuite.
fn usage_traduit(usage: Option<oai::Usage>, pertes: &mut Vec<&'static str>) -> ant::Usage {
    match usage {
        Some(u) => ant::Usage {
            input_tokens: u.prompt_tokens,
            output_tokens: u.completion_tokens,
        },
        None => {
            warn!("Réponse OpenAI sans bloc `usage` : tokens comptabilisés à 0.");
            noter(pertes, "usage_absent");
            ant::Usage {
                input_tokens: 0,
                output_tokens: 0,
            }
        }
    }
}

/// Convertit un tool call OpenAI (arguments chaîne) en bloc `tool_use`
/// Anthropic (input objet).
///
/// Si les arguments ne sont pas du JSON valide (cas résiduel malgré le
/// pipeline de correction), on renvoie un objet vide plutôt que d'échouer.
fn bloc_tool_use(appel: oai::ToolCall, pertes: &mut Vec<&'static str>) -> ant::ContentBlock {
    let input = serde_json::from_str(&appel.function.arguments).unwrap_or_else(|_| {
        tracing::warn!(
            "Arguments de tool call non-JSON pour '{}', objet vide utilisé",
            appel.function.name
        );
        noter(pertes, "arguments_non_json");
        json!({})
    });

    ant::ContentBlock::ToolUse {
        id: appel.id,
        name: appel.function.name,
        input,
    }
}

/// Traduit le `finish_reason` OpenAI en `stop_reason` Anthropic.
///
/// La présence d'un appel d'outil prime : Claude Code attend `tool_use` pour
/// enchaîner sur l'exécution de l'outil. Sinon, `length` (limite `max_tokens`
/// atteinte) devient `max_tokens` pour que le client sache que la réponse est
/// tronquée ; tout le reste (`stop`, absent...) devient `end_turn`.
fn raison_arret(appel_outil_present: bool, finish_reason: Option<&str>) -> String {
    if appel_outil_present {
        return "tool_use".to_string();
    }
    match finish_reason {
        Some("length") => "max_tokens".to_string(),
        _ => "end_turn".to_string(),
    }
}
