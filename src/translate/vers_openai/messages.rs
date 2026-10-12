//! Traduction des messages Anthropic vers les messages OpenAI : rôles,
//! contenus multimodaux, résultats d'outils.

use super::super::noter;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::translate::extraction::{extraire_texte_valeur, message_texte};

/// Traduit un message Anthropic en un ou plusieurs messages OpenAI, ajoutés
/// à `sortie`.
///
/// Un message à contenu simple donne un seul message OpenAI. Un message à
/// blocs peut en produire plusieurs : d'abord les résultats d'outils (rôle
/// `tool`), puis le message du rôle d'origine (texte et/ou appels d'outils).
pub(super) fn traduire_message(
    message: ant::Message,
    sortie: &mut Vec<oai::Message>,
    pertes: &mut Vec<&'static str>,
) {
    match message.content {
        ant::MessageContent::Text(texte) => {
            sortie.push(message_texte(&message.role, texte));
        }
        ant::MessageContent::Blocks(blocs) => {
            let Trie {
                morceaux_texte,
                images,
                appels_outils,
                resultats_outils,
            } = trier_blocs(blocs, pertes);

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

/// Les blocs d'un message, rangés par nature.
#[derive(Default)]
struct Trie {
    morceaux_texte: Vec<String>,
    images: Vec<oai::ContentPart>,
    appels_outils: Vec<oai::ToolCall>,
    resultats_outils: Vec<oai::Message>,
}

/// Range les blocs par nature et note au passage ce qui se perd.
fn trier_blocs(blocs: Vec<ant::ContentBlock>, pertes: &mut Vec<&'static str>) -> Trie {
    let mut trie = Trie::default();
    for bloc in blocs {
        match bloc {
            ant::ContentBlock::Text { text } => trie.morceaux_texte.push(text),
            ant::ContentBlock::Image { source } => {
                // Une source d'image inexploitable est simplement ignorée.
                match image_openai(source) {
                    Some(partie) => trie.images.push(partie),
                    None => noter(pertes, "image_inexploitable"),
                }
            }
            ant::ContentBlock::Document { source } => match document_openai(source) {
                Some(partie) => trie.images.push(partie),
                None => noter(pertes, "bloc_non_modelise"),
            },
            ant::ContentBlock::ToolUse { id, name, input } => {
                trie.appels_outils
                    .push(appel_outil_openai(id, name, &input));
            }
            ant::ContentBlock::ToolResult {
                tool_use_id,
                content,
                is_error,
            } => {
                trie.resultats_outils
                    .push(message_resultat_outil(tool_use_id, &content, is_error));
            }
            // Le raisonnement des tours précédents n'est pas rejoué : l'API
            // n'a aucun champ pour lui et le remettre dans le texte le ferait
            // passer pour une réponse. Même convention que l'API DeepSeek.
            ant::ContentBlock::Thinking { .. } => noter(pertes, "raisonnement_non_rejoue"),
            // Bloc de type non modélisé : ignoré.
            ant::ContentBlock::Unknown => noter(pertes, "bloc_non_modelise"),
        }
    }
    trie
}

/// Assemble le texte et les images d'un message en un contenu OpenAI.
///
/// Sans image, le contenu est une simple chaîne. Avec au moins une image, il
/// devient une liste de parties (`text` + `image_url`), format multimodal OpenAI.
pub(super) fn construire_contenu(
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
            file: None,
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
pub(super) fn message_resultat_outil(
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
pub(super) fn appel_outil_openai(
    id: String,
    name: String,
    input: &serde_json::Value,
) -> oai::ToolCall {
    oai::ToolCall {
        id,
        tool_type: "function".to_string(),
        function: oai::FunctionCall {
            name,
            arguments: input.to_string(),
        },
    }
}

/// Convertit un document Anthropic en partie OpenAI : du texte tel quel, un
/// PDF en partie `file`, que le backend lira avant l'envoi.
pub(super) fn document_openai(source: ant::ImageSource) -> Option<oai::ContentPart> {
    let (media_type, data) = (source.media_type?, source.data?);
    if source.source_type == "text" {
        return Some(oai::ContentPart {
            part_type: "text".to_string(),
            text: Some(data),
            image_url: None,
            file: None,
        });
    }
    Some(oai::ContentPart {
        part_type: "file".to_string(),
        text: None,
        image_url: None,
        file: Some(oai::FichierJoint {
            filename: None,
            file_data: Some(format!("data:{};base64,{}", media_type, data)),
        }),
    })
}

/// Convertit une image Anthropic en partie image OpenAI ou `None` si la source
/// n'est pas exploitable.
///
/// Deux formes acceptées : base64 (`media_type` + `data`) -> data URI ou `url`
/// directe (le format OpenAI `image_url` accepte l'une comme l'autre).
pub(super) fn image_openai(source: ant::ImageSource) -> Option<oai::ContentPart> {
    let url = match (source.media_type, source.data, source.url) {
        (Some(media_type), Some(data), _) => format!("data:{};base64,{}", media_type, data),
        (_, _, Some(url)) => url,
        _ => return None,
    };
    Some(oai::ContentPart {
        part_type: "image_url".to_string(),
        text: None,
        image_url: Some(oai::ImageUrl { url, detail: None }),
        file: None,
    })
}
