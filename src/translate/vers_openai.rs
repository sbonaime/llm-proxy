//! Sens Anthropic -> OpenAI (traduction de la requête entrante).

use super::extraction::{extraire_texte_systeme, extraire_texte_valeur, message_texte};
use super::noter;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;
use anyhow::Result;
use serde_json::{json, Map};
use tracing::warn;

/// Résultat d'une traduction de requête : la requête OpenAI, ce que la
/// traduction a laissé de côté, et l'expansion du nombre de messages.
pub struct RequeteTraduite {
    pub requete: oai::ChatCompletionRequest,
    pub pertes: Vec<&'static str>,
    /// Messages reçus du client, avant traduction.
    pub messages_entrants: u64,
    /// Messages transmis à Albert. Le pontage d'un tour `tool` vers `user` et
    /// l'éclatement des `tool_result` en font un nombre supérieur : l'écart
    /// mesure ce que la traduction ajoute au contexte de chaque requête.
    pub messages_sortants: u64,
}

/// Convertit une requête `/v1/messages` en requête `/v1/chat/completions`.
///
/// `raisonnement` est la politique du palier vers lequel la requête a été
/// routée. Elle décide, avec le champ `thinking` de la requête, de ce que le
/// proxy demande à Albert.
pub fn anthropic_to_openai(
    req: ant::MessagesRequest,
    raisonnement: Raisonnement,
) -> Result<RequeteTraduite> {
    let mut messages: Vec<oai::Message> = Vec::new();
    let mut pertes: Vec<&'static str> = Vec::new();
    let messages_entrants = req.messages.len() as u64;

    if req.stop_sequences.is_some() {
        noter(&mut pertes, "stop_sequences_ignorees");
    }

    // Le prompt système Anthropic devient le premier message OpenAI (rôle system).
    if let Some(system) = req.system {
        let texte_systeme = extraire_texte_systeme(&system);
        if !texte_systeme.is_empty() {
            messages.push(message_texte("system", texte_systeme));
        }
    }

    // Chaque message Anthropic est traduit et ajouté à la suite.
    for message in req.messages {
        traduire_message(message, &mut messages, &mut pertes);
    }

    // Les stop_sequences Anthropic ne sont pas transmises : la requête OpenAI
    // du proxy ne porte pas de champ `stop`. Claude Code n'en dépend pas pour
    // fonctionner ; on les ignore volontairement plutôt que d'élargir le type
    // partagé ChatCompletionRequest.
    let mut extra = Map::new();
    if let Some(actif) = encoder_raisonnement(raisonnement, req.thinking.as_ref()) {
        extra.insert(
            "chat_template_kwargs".to_string(),
            json!({ "thinking": actif }),
        );
    }

    // Les outils sont traduits avant la construction de la requête : le filtrage
    // des outils serveur alimente les pertes, et son résultat décide du sort du
    // tool_choice.
    let outils = req
        .tools
        .and_then(|outils| traduire_outils(outils, &mut pertes));

    // Un tool_choice sans aucun outil déclaré est un 400 côté backend, et c'est
    // exactement ce que devient une requête dont le seul outil était web_search.
    let choix_outil = match &outils {
        Some(_) => req.tool_choice.map(traduire_choix_outil),
        None => None,
    };

    let requete = oai::ChatCompletionRequest {
        model: req.model,
        messages,
        tools: outils,
        tool_choice: choix_outil,
        temperature: req.temperature,
        max_tokens: Some(req.max_tokens),
        // Le backend force de toute façon stream=false ; le handler gère le SSE.
        stream: None,
        extra,
    };

    Ok(RequeteTraduite {
        messages_entrants,
        messages_sortants: requete.messages.len() as u64,
        requete,
        pertes,
    })
}

/// Décide s'il faut demander le raisonnement à Albert, et sous quelle forme.
///
/// `None` signifie "ne rien envoyer" : la requête part alors sans
/// `chat_template_kwargs`, ce qui est le seul comportement sûr pour les modèles
/// à tokenizer Mistral, qui refusent ce champ par un 400.
///
/// La politique du palier prime sur la demande du client, sauf en mode
/// [`Raisonnement::Client`] où c'est le champ `thinking` de la requête qui
/// tranche. Le budget de jetons qui accompagne `enabled` est sans emploi ici :
/// Albert n'offre pas de réglage d'intensité, seulement un interrupteur.
fn encoder_raisonnement(politique: Raisonnement, demande: Option<&ant::Thinking>) -> Option<bool> {
    match politique {
        Raisonnement::Defaut => None,
        Raisonnement::Actif => Some(true),
        Raisonnement::Coupe => Some(false),
        Raisonnement::Client => match demande {
            Some(ant::Thinking::Enabled {}) => Some(true),
            Some(ant::Thinking::Disabled) => Some(false),
            // Client muet ou valeur non reconnue : rien à demander.
            Some(ant::Thinking::Unknown) | None => None,
        },
    }
}

/// Traduit un message Anthropic en un ou plusieurs messages OpenAI, ajoutés
/// à `sortie`.
///
/// Un message à contenu simple donne un seul message OpenAI. Un message à
/// blocs peut en produire plusieurs : d'abord les résultats d'outils (rôle
/// `tool`), puis le message du rôle d'origine (texte et/ou appels d'outils).
fn traduire_message(
    message: ant::Message,
    sortie: &mut Vec<oai::Message>,
    pertes: &mut Vec<&'static str>,
) {
    match message.content {
        ant::MessageContent::Text(texte) => {
            sortie.push(message_texte(&message.role, texte));
        }
        ant::MessageContent::Blocks(blocs) => {
            let mut morceaux_texte: Vec<String> = Vec::new();
            let mut images: Vec<oai::ContentPart> = Vec::new();
            let mut appels_outils: Vec<oai::ToolCall> = Vec::new();
            let mut resultats_outils: Vec<oai::Message> = Vec::new();

            for bloc in blocs {
                match bloc {
                    ant::ContentBlock::Text { text } => morceaux_texte.push(text),
                    ant::ContentBlock::Image { source } => {
                        // Une source d'image inexploitable est simplement ignorée.
                        match image_openai(source) {
                            Some(partie) => images.push(partie),
                            None => noter(pertes, "image_inexploitable"),
                        }
                    }
                    ant::ContentBlock::ToolUse { id, name, input } => {
                        appels_outils.push(appel_outil_openai(id, name, &input));
                    }
                    ant::ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        is_error,
                    } => {
                        resultats_outils.push(message_resultat_outil(
                            tool_use_id,
                            &content,
                            is_error,
                        ));
                    }
                    // Le raisonnement des tours précédents n'est pas rejoué
                    // vers Albert. Ce n'est pas un oubli : l'API ne prévoit
                    // aucun champ pour le recevoir, et le réinjecter dans le
                    // texte de l'assistant le ferait passer pour une réponse.
                    // C'est aussi la convention de l'API DeepSeek, qui écarte
                    // elle-même le raisonnement qu'on lui renvoie. Le bloc
                    // reste modélisé pour être reconnu plutôt que subi.
                    ant::ContentBlock::Thinking { .. } => {
                        noter(pertes, "raisonnement_non_rejoue");
                    }
                    // Bloc de type non modélisé : ignoré.
                    ant::ContentBlock::Unknown => noter(pertes, "bloc_non_modelise"),
                }
            }

            // 1. Les résultats d'outils répondent à l'appel de l'assistant
            //    précédent : ils doivent précéder tout nouveau texte utilisateur.
            for resultat in resultats_outils {
                sortie.push(resultat);
            }

            // 2. Le contenu propre au rôle (texte assemblé et/ou images).
            let contenu = construire_contenu(morceaux_texte, images);

            if message.role == "assistant" && !appels_outils.is_empty() {
                sortie.push(oai::Message {
                    role: "assistant".to_string(),
                    content: contenu,
                    tool_calls: Some(appels_outils),
                    tool_call_id: None,
                    name: None,
                    reasoning: None,
                    reasoning_content: None,
                });
            } else if contenu.is_some() {
                sortie.push(oai::Message {
                    role: message.role,
                    content: contenu,
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
                    reasoning: None,
                    reasoning_content: None,
                });
            }
            // Un message user ne contenant que des tool_result n'ajoute rien
            // de plus : ses résultats ont déjà été poussés à l'étape 1.
        }
    }
}

/// Assemble le texte et les images d'un message en un contenu OpenAI.
///
/// Sans image, le contenu est une simple chaîne. Avec au moins une image, il
/// devient une liste de parties (`text` + `image_url`), format multimodal OpenAI.
fn construire_contenu(
    morceaux_texte: Vec<String>,
    images: Vec<oai::ContentPart>,
) -> Option<oai::MessageContent> {
    let texte = morceaux_texte.join("\n");

    if images.is_empty() {
        if texte.is_empty() {
            return None;
        }
        return Some(oai::MessageContent::Text(texte));
    }

    let mut parties: Vec<oai::ContentPart> = Vec::new();
    if !texte.is_empty() {
        parties.push(oai::ContentPart {
            part_type: "text".to_string(),
            text: Some(texte),
            image_url: None,
        });
    }
    parties.extend(images);
    Some(oai::MessageContent::Parts(parties))
}

/// Construit un message OpenAI de rôle `tool` à partir d'un `tool_result`.
///
/// Le contenu d'un `tool_result` peut être une chaîne ou une liste de blocs ;
/// on n'en extrait que le texte (les images de résultat, rares, sont ignorées).
///
/// Le format OpenAI n'a pas de champ équivalent à `is_error`. Quand l'outil a
/// échoué, on préfixe donc le texte par un marqueur explicite : sans lui, le
/// backend ne saurait pas que l'appel a échoué et pourrait poursuivre comme
/// s'il avait réussi.
fn message_resultat_outil(
    tool_use_id: String,
    contenu: &serde_json::Value,
    is_error: Option<bool>,
) -> oai::Message {
    let mut texte = extraire_texte_valeur(contenu);
    if is_error == Some(true) {
        texte = format!("[ERREUR OUTIL] {texte}");
    }
    oai::Message {
        role: "tool".to_string(),
        content: Some(oai::MessageContent::Text(texte)),
        tool_calls: None,
        tool_call_id: Some(tool_use_id),
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Traduit un appel d'outil Anthropic (input objet) en tool call OpenAI
/// (arguments chaîne JSON).
fn appel_outil_openai(id: String, name: String, input: &serde_json::Value) -> oai::ToolCall {
    oai::ToolCall {
        id,
        tool_type: "function".to_string(),
        function: oai::FunctionCall {
            name,
            arguments: input.to_string(),
        },
    }
}

/// Convertit une image Anthropic en partie image OpenAI, ou `None` si la source
/// n'est pas exploitable.
///
/// Deux formes acceptées : base64 (`media_type` + `data`) -> data URI, ou `url`
/// directe (le format OpenAI `image_url` accepte l'une comme l'autre).
fn image_openai(source: ant::ImageSource) -> Option<oai::ContentPart> {
    let url = match (source.media_type, source.data, source.url) {
        (Some(media_type), Some(data), _) => format!("data:{};base64,{}", media_type, data),
        (_, _, Some(url)) => url,
        _ => return None,
    };
    Some(oai::ContentPart {
        part_type: "image_url".to_string(),
        text: None,
        image_url: Some(oai::ImageUrl { url, detail: None }),
    })
}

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
fn traduire_outils(
    outils: Vec<ant::Tool>,
    pertes: &mut Vec<&'static str>,
) -> Option<Vec<oai::Tool>> {
    let traduits: Vec<oai::Tool> = outils
        .into_iter()
        .filter_map(|outil| {
            let Some(schema) = outil.input_schema else {
                warn!(
                    "🧰 Outil serveur « {} » écarté : sans schéma, il n'a pas d'équivalent Albert",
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
fn traduire_choix_outil(choix: ant::ToolChoice) -> oai::ToolChoice {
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
