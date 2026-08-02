//! Utilitaires d'extraction de texte partagés par les deux sens de traduction.

use crate::models::anthropic as ant;
use crate::models::openai as oai;

/// Extrait le texte d'un prompt système (chaîne ou blocs concaténés).
pub(super) fn extraire_texte_systeme(systeme: &ant::System) -> String {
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
pub(super) fn texte_du_message(contenu: &Option<oai::MessageContent>) -> Option<String> {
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
pub(super) fn extraire_texte_valeur(valeur: &serde_json::Value) -> String {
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
pub(super) fn message_texte(role: &str, texte: String) -> oai::Message {
    oai::Message {
        role: role.to_string(),
        content: Some(oai::MessageContent::Text(texte)),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}
