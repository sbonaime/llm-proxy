//! # Parseur de tool calls XML
//!
//! Deux formes, avec ou sans la balise enveloppante, la seconde venant
//! d'OpenCode :
//!
//! ```xml
//! <tool_call><function=write_file><parameter=filename>toto.txt</parameter></function></tool_call>
//! <function=write><parameter=content>toto</parameter></function>
//! ```
//!
//! Ce fichier expose l'API publique, l'extraction des balises vit dans
//! [`interne`].

mod interne;

use anyhow::Result;
use std::collections::HashMap;

use interne::{extract_blocks, extract_function_blocks, parse_single_tool_call};

/// Détecte si le contenu contient des balises de tool call XML
///
/// Accepte deux formats :
/// 1. Format complet : `<tool_call>` + `</tool_call>` (avec wrapper)
/// 2. Format sans wrapper : `<function=...>` + `</function>`
///
/// # Arguments
/// * `content` - Le contenu textuel à analyser
///
/// # Retour
/// `true` si des tool calls XML sont détectés, `false` sinon
pub fn contains_xml_tool_calls(content: &str) -> bool {
    // Détecter soit le format complet avec <tool_call>, soit juste <function=
    (content.contains("<tool_call>") && content.contains("</tool_call>"))
        || (content.contains("<function=") && content.contains("</function>"))
}

/// Structure représentant un tool call parsé depuis le XML
///
/// Contient le nom de la fonction et ses paramètres sous forme de HashMap.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedToolCall {
    /// Nom de la fonction à appeler (ex: "write_file", "read_file")
    pub function_name: String,
    /// Paramètres de la fonction sous forme clé-valeur
    pub parameters: HashMap<String, String>,
}

/// Parse le XML et extrait tous les tool calls
///
/// Détecte automatiquement le format utilisé et applique le parsing approprié.
///
/// Supporte deux formats, avec ou sans balise englobante :
/// ```xml
/// <tool_call>
/// <function=write_file>
/// <parameter=filename>toto.txt</parameter>
/// </function>
/// </tool_call>
/// ```
/// ```xml
/// <function=write_file>
/// <parameter=filename>toto.txt</parameter>
/// </function>
/// ```
pub fn parse_xml_tool_calls(content: &str) -> Result<Vec<ParsedToolCall>> {
    let mut tool_calls = Vec::new();

    // Essayer d'abord le format avec <tool_call> wrapper
    if content.contains("<tool_call>") {
        let tool_call_blocks = extract_blocks(content, "tool_call")?;
        for block in tool_call_blocks {
            let tool_call = parse_single_tool_call(&block)?;
            tool_calls.push(tool_call);
        }
    } else {
        // Format sans wrapper : chercher directement les blocs <function=...></function>
        let function_blocks = extract_function_blocks(content)?;
        for block in function_blocks {
            let tool_call = parse_single_tool_call(&block)?;
            tool_calls.push(tool_call);
        }
    }

    Ok(tool_calls)
}

/// Convertit les paramètres parsés en JSON string pour les arguments OpenAI
///
/// Transforme la HashMap de paramètres en une chaîne JSON valide qui peut être
/// utilisée dans le champ `arguments` d'un tool call OpenAI.
///
/// Chaque valeur est d'abord tentée en tant que JSON valide (tableau, objet,
/// nombre, booléen). Si le parsing réussit, la valeur est intégrée telle quelle.
/// Sinon, elle est traitée comme une chaîne de caractères.
///
/// Exemple : `todos` contenant `[{"id":1}]` → `{"todos":[{"id":1}]}` (array)
///           et non `{"todos":"[{\"id\":1}]"}` (string).
///
/// # Arguments
/// * `parameters` - HashMap des paramètres (nom -> valeur)
///
/// # Retour
/// Une chaîne JSON représentant les paramètres
pub fn parameters_to_json(parameters: &HashMap<String, String>) -> Result<String> {
    let mut map = serde_json::Map::new();
    for (key, value) in parameters {
        let json_value = serde_json::from_str(value)
            .unwrap_or_else(|_| serde_json::Value::String(value.clone()));
        map.insert(key.clone(), json_value);
    }
    Ok(serde_json::to_string(&serde_json::Value::Object(map))?)
}

#[cfg(test)]
mod tests;
