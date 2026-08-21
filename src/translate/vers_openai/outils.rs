//! Traduction de la déclaration d'outils et du choix d'outil.

use super::super::noter;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use tracing::warn;

/// Traduit la liste d'outils Anthropic vers le format OpenAI.
///
/// Les outils dépourvus de schéma sont écartés : ce sont les outils serveur
/// d'Anthropic, exécutés par son infrastructure et non par le client, dont
/// Albert n'a pas d'équivalent. Les transmettre sans schéma n'aurait aucun sens
/// pour le backend, et les déclarer quand même ferait croire au modèle qu'il
/// peut chercher sur le web. Le renoncement est nommé plutôt que muet.
///
/// Renvoie `None` si rien ne subsiste : un tableau `tools` vide est refusé par
/// certains backends, alors que le champ absent est toujours accepté.
pub(super) fn traduire_outils(
    outils: Vec<ant::Tool>,
    pertes: &mut Vec<&'static str>,
) -> Option<Vec<oai::Tool>> {
    let traduits: Vec<oai::Tool> = outils
        .into_iter()
        .filter_map(|outil| {
            let Some(schema) = outil.input_schema else {
                warn!(
                    "🧰 Outil serveur \"{}\" écarté : sans schéma, il n'a pas d'équivalent Albert",
                    outil.name
                );
                noter(pertes, "outil_serveur_ignore");
                return None;
            };
            Some(oai::Tool {
                tool_type: "function".to_string(),
                function: oai::FunctionDefinition {
                    name: outil.name,
                    description: outil.description.unwrap_or_default(),
                    parameters: schema,
                },
            })
        })
        .collect();

    (!traduits.is_empty()).then_some(traduits)
}

/// Traduit la stratégie de choix d'outil vers le format OpenAI.
pub(super) fn traduire_choix_outil(choix: ant::ToolChoice) -> oai::ToolChoice {
    match choix {
        // Un type non reconnu rejoint le comportement par défaut d'Anthropic :
        // le modèle décide librement.
        ant::ToolChoice::Auto | ant::ToolChoice::Unknown => {
            oai::ToolChoice::String("auto".to_string())
        }
        // OpenAI nomme "required" l'obligation d'appeler un outil.
        ant::ToolChoice::Any => oai::ToolChoice::String("required".to_string()),
        ant::ToolChoice::None => oai::ToolChoice::String("none".to_string()),
        ant::ToolChoice::Tool { name } => oai::ToolChoice::Object {
            tool_type: "function".to_string(),
            function: oai::ToolChoiceFunction { name },
        },
    }
}
