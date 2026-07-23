//! # Traduction Anthropic <-> OpenAI
//!
//! Ce module convertit une requête Anthropic (`/v1/messages`) en requête
//! OpenAI (`/v1/chat/completions`), et reconvertit la réponse OpenAI en
//! réponse Anthropic. Entre les deux, le backend Albert et le pipeline de
//! correction des tool calls travaillent uniquement sur les types OpenAI :
//! cette couche de traduction leur évite d'avoir à connaître le format
//! Anthropic.
//!
//! Les deux points délicats de la conversion :
//! - un message `user` Anthropic contenant des blocs `tool_result` produit
//!   plusieurs messages OpenAI de rôle `tool` (un par résultat), placés avant
//!   l'éventuel texte utilisateur restant ;
//! - l'entrée d'un outil est un objet JSON côté Anthropic mais une chaîne
//!   JSON côté OpenAI : il faut sérialiser à l'aller, désérialiser au retour.

use crate::models::anthropic as ant;
use crate::models::openai as oai;
use anyhow::Result;
use serde_json::json;
use tracing::warn;

// ============================================================================
// Sens Anthropic -> OpenAI (requête entrante)
// ============================================================================

/// Convertit une requête `/v1/messages` en requête `/v1/chat/completions`.
pub fn anthropic_to_openai(req: ant::MessagesRequest) -> Result<oai::ChatCompletionRequest> {
    let mut messages: Vec<oai::Message> = Vec::new();

    // Le prompt système Anthropic devient le premier message OpenAI (rôle system).
    if let Some(system) = req.system {
        let texte_systeme = extraire_texte_systeme(&system);
        if !texte_systeme.is_empty() {
            messages.push(message_texte("system", texte_systeme));
        }
    }

    // Chaque message Anthropic est traduit et ajouté à la suite.
    for message in req.messages {
        traduire_message(message, &mut messages);
    }

    // Les stop_sequences Anthropic ne sont pas transmises : la requête OpenAI
    // du proxy ne porte pas de champ `stop`. Claude Code n'en dépend pas pour
    // fonctionner ; on les ignore volontairement plutôt que d'élargir le type
    // partagé ChatCompletionRequest.
    Ok(oai::ChatCompletionRequest {
        model: req.model,
        messages,
        tools: req.tools.map(traduire_outils),
        tool_choice: req.tool_choice.map(traduire_choix_outil),
        temperature: req.temperature,
        max_tokens: Some(req.max_tokens),
        // Le backend force de toute façon stream=false ; le handler gère le SSE.
        stream: None,
    })
}

/// Traduit un message Anthropic en un ou plusieurs messages OpenAI, ajoutés
/// à `sortie`.
///
/// Un message à contenu simple donne un seul message OpenAI. Un message à
/// blocs peut en produire plusieurs : d'abord les résultats d'outils (rôle
/// `tool`), puis le message du rôle d'origine (texte et/ou appels d'outils).
fn traduire_message(message: ant::Message, sortie: &mut Vec<oai::Message>) {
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
                        if let Some(partie) = image_openai(source) {
                            images.push(partie);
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
                    // Bloc de type non modélisé : ignoré.
                    ant::ContentBlock::Unknown => {}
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
                });
            } else if contenu.is_some() {
                sortie.push(oai::Message {
                    role: message.role,
                    content: contenu,
                    tool_calls: None,
                    tool_call_id: None,
                    name: None,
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
fn traduire_outils(outils: Vec<ant::Tool>) -> Vec<oai::Tool> {
    outils
        .into_iter()
        .map(|outil| oai::Tool {
            tool_type: "function".to_string(),
            function: oai::FunctionDefinition {
                name: outil.name,
                description: outil.description.unwrap_or_default(),
                parameters: outil.input_schema,
            },
        })
        .collect()
}

/// Traduit la stratégie de choix d'outil vers le format OpenAI.
fn traduire_choix_outil(choix: ant::ToolChoice) -> oai::ToolChoice {
    match choix {
        ant::ToolChoice::Auto => oai::ToolChoice::String("auto".to_string()),
        // OpenAI nomme "required" l'obligation d'appeler un outil.
        ant::ToolChoice::Any => oai::ToolChoice::String("required".to_string()),
        ant::ToolChoice::None => oai::ToolChoice::String("none".to_string()),
        ant::ToolChoice::Tool { name } => oai::ToolChoice::Object {
            tool_type: "function".to_string(),
            function: oai::ToolChoiceFunction { name },
        },
    }
}

// ============================================================================
// Sens OpenAI -> Anthropic (réponse sortante)
// ============================================================================

/// Convertit une réponse `/v1/chat/completions` en réponse `/v1/messages`.
///
/// La réponse a déjà traversé le pipeline de correction : ses tool calls sont
/// donc du JSON OpenAI propre, prêts à devenir des blocs `tool_use` Anthropic.
pub fn openai_to_anthropic(reponse: oai::ChatCompletionResponse) -> Result<ant::MessagesResponse> {
    let mut blocs: Vec<ant::ContentBlock> = Vec::new();
    let mut appel_outil_present = false;
    let mut finish_reason: Option<String> = None;

    // On ne considère que le premier choix : Claude Code n'en attend qu'un.
    if let Some(choix) = reponse.choices.into_iter().next() {
        finish_reason = choix.finish_reason.clone();

        if let Some(texte) = texte_du_message(&choix.message.content) {
            if !texte.is_empty() {
                blocs.push(ant::ContentBlock::Text { text: texte });
            }
        }

        if let Some(appels) = choix.message.tool_calls {
            for appel in appels {
                appel_outil_present = true;
                blocs.push(bloc_tool_use(appel));
            }
        }
    }

    let stop_reason = raison_arret(appel_outil_present, finish_reason.as_deref());

    let usage = match reponse.usage {
        Some(u) => ant::Usage {
            input_tokens: u.prompt_tokens,
            output_tokens: u.completion_tokens,
        },
        None => {
            // Sans bloc `usage`, la consommation réelle est inconnue. On renvoie
            // 0 par défaut, mais on trace un avertissement : sinon le client
            // croirait la requête gratuite et le suivi du contexte serait faussé
            // silencieusement.
            warn!("Réponse OpenAI sans bloc `usage` : tokens comptabilisés à 0.");
            ant::Usage {
                input_tokens: 0,
                output_tokens: 0,
            }
        }
    };

    Ok(ant::MessagesResponse {
        id: reponse.id,
        message_type: "message".to_string(),
        role: "assistant".to_string(),
        model: reponse.model,
        content: blocs,
        stop_reason: Some(stop_reason),
        stop_sequence: None,
        usage,
    })
}

/// Convertit un tool call OpenAI (arguments chaîne) en bloc `tool_use`
/// Anthropic (input objet).
///
/// Si les arguments ne sont pas du JSON valide (cas résiduel malgré le
/// pipeline de correction), on renvoie un objet vide plutôt que d'échouer.
fn bloc_tool_use(appel: oai::ToolCall) -> ant::ContentBlock {
    let input = serde_json::from_str(&appel.function.arguments).unwrap_or_else(|_| {
        tracing::warn!(
            "Arguments de tool call non-JSON pour '{}', objet vide utilisé",
            appel.function.name
        );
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

// ============================================================================
// Utilitaires d'extraction de texte
// ============================================================================

/// Extrait le texte d'un prompt système (chaîne ou blocs concaténés).
fn extraire_texte_systeme(systeme: &ant::System) -> String {
    match systeme {
        ant::System::Text(texte) => texte.clone(),
        ant::System::Blocks(blocs) => textes_des_blocs(blocs).join("\n"),
    }
}

/// Récupère le texte des blocs de type `text`, en ignorant les autres.
fn textes_des_blocs(blocs: &[ant::ContentBlock]) -> Vec<String> {
    let mut textes: Vec<String> = Vec::new();
    for bloc in blocs {
        if let ant::ContentBlock::Text { text } = bloc {
            textes.push(text.clone());
        }
    }
    textes
}

/// Extrait le texte d'un contenu OpenAI (chaîne directe ou parties `text`).
fn texte_du_message(contenu: &Option<oai::MessageContent>) -> Option<String> {
    match contenu {
        Some(oai::MessageContent::Text(texte)) => Some(texte.clone()),
        Some(oai::MessageContent::Parts(parties)) => {
            let textes: Vec<String> = parties
                .iter()
                .filter_map(|partie| partie.text.clone())
                .collect();
            Some(textes.join("\n"))
        }
        None => None,
    }
}

/// Extrait le texte d'une valeur JSON de contenu de `tool_result`.
///
/// Cas gérés : contenu absent (`null`) -> chaîne vide, une chaîne directe, un
/// tableau de blocs `{type,text}`, ou toute autre valeur (rendue telle quelle
/// en JSON, filet de sécurité).
fn extraire_texte_valeur(valeur: &serde_json::Value) -> String {
    if valeur.is_null() {
        return String::new();
    }

    if let Some(texte) = valeur.as_str() {
        return texte.to_string();
    }

    if let Some(tableau) = valeur.as_array() {
        let mut textes: Vec<String> = Vec::new();
        for element in tableau {
            if let Some(texte) = element.get("text").and_then(|v| v.as_str()) {
                textes.push(texte.to_string());
            }
        }
        return textes.join("\n");
    }

    valeur.to_string()
}

/// Fabrique un message OpenAI simple porteur d'un contenu texte.
fn message_texte(role: &str, texte: String) -> oai::Message {
    oai::Message {
        role: role.to_string(),
        content: Some(oai::MessageContent::Text(texte)),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }
}

#[cfg(test)]
mod tests;
