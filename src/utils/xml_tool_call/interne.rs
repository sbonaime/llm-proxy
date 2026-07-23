//! Implémentation interne du parseur XML : extraction des blocs, du nom de
//! fonction et des paramètres. Ces fonctions sont utilisées par l'API publique
//! du module parent ([`super`]) et ne sont pas exposées hors de `xml_tool_call`.

use super::ParsedToolCall;
use anyhow::{anyhow, Result};
use std::collections::HashMap;

/// Parse un seul bloc de tool call
///
/// Extrait le nom de la fonction et tous ses paramètres depuis un bloc XML.
///
/// # Arguments
/// * `block` - Le bloc XML contenant la fonction et ses paramètres
///
/// # Retour
/// Un `ParsedToolCall` contenant le nom de fonction et les paramètres parsés
pub(super) fn parse_single_tool_call(block: &str) -> Result<ParsedToolCall> {
    // Extraire le nom de la fonction depuis <function=nom>
    let function_name = extract_function_name(block)?;

    // Extraire les paramètres
    let parameters = extract_parameters(block)?;

    Ok(ParsedToolCall {
        function_name,
        parameters,
    })
}

/// Extrait le nom de la fonction depuis la balise `<function=nom>`
///
/// # Arguments
/// * `block` - Le bloc XML contenant la balise `<function=...>`
///
/// # Retour
/// Le nom de la fonction extrait (ex: "write_file")
pub(super) fn extract_function_name(block: &str) -> Result<String> {
    let start_tag = "<function=";
    let start = block
        .find(start_tag)
        .ok_or_else(|| anyhow!("Balise <function= introuvable"))?;

    let after_start = &block[start + start_tag.len()..];
    let end = after_start
        .find('>')
        .ok_or_else(|| anyhow!("Fin de balise <function=> introuvable"))?;

    Ok(after_start[..end].trim().to_string())
}

/// Extrait tous les paramètres depuis les balises `<parameter=nom>valeur</parameter>`
///
/// Parse séquentiellement tous les paramètres trouvés dans le bloc XML.
///
/// # Arguments
/// * `block` - Le bloc XML contenant les balises `<parameter=...>`
///
/// # Retour
/// Une HashMap contenant tous les paramètres (nom -> valeur)
fn extract_parameters(block: &str) -> Result<HashMap<String, String>> {
    let mut parameters = HashMap::new();

    let mut remaining = block;

    loop {
        let param_start = "<parameter=";
        let start_pos = match remaining.find(param_start) {
            Some(pos) => pos,
            None => break, // Plus de paramètres
        };

        let after_start = &remaining[start_pos + param_start.len()..];
        let name_end = after_start
            .find('>')
            .ok_or_else(|| anyhow!("Fin de nom de paramètre introuvable"))?;

        let param_name = after_start[..name_end].trim().to_string();

        let value_start = &after_start[name_end + 1..];
        let value_end = value_start
            .find("</parameter>")
            .ok_or_else(|| anyhow!("Balise </parameter> introuvable"))?;

        let param_value = value_start[..value_end].trim().to_string();

        parameters.insert(param_name, param_value);

        // Avancer dans le texte
        remaining = &value_start[value_end + "</parameter>".len()..];
    }

    Ok(parameters)
}

/// Extrait tous les blocs entre `<tag>` et `</tag>`
///
/// Utilisé pour extraire les blocs `<tool_call>` dans le format avec wrapper.
///
/// # Arguments
/// * `content` - Le contenu XML complet
/// * `tag` - Le nom de la balise à extraire (ex: "tool_call")
///
/// # Retour
/// Un vecteur contenant le contenu de chaque bloc trouvé
pub(super) fn extract_blocks(content: &str, tag: &str) -> Result<Vec<String>> {
    let mut blocks = Vec::new();
    let start_tag = format!("<{}>", tag);
    let end_tag = format!("</{}>", tag);

    let mut remaining = content;

    while let Some(start) = remaining.find(&start_tag) {
        let after_start = &remaining[start + start_tag.len()..];
        let end = after_start
            .find(&end_tag)
            .ok_or_else(|| anyhow!("Balise {} de fermeture introuvable", end_tag))?;

        blocks.push(after_start[..end].to_string());

        remaining = &after_start[end + end_tag.len()..];
    }

    Ok(blocks)
}

/// Extrait tous les blocs `<function=...>...</function>` (format sans wrapper `<tool_call>`)
///
/// Cette fonction est utilisée pour le format OpenCode qui omet la balise `<tool_call>` wrapper.
///
/// # Arguments
/// * `content` - Le contenu XML complet
///
/// # Retour
/// Un vecteur contenant chaque bloc de fonction complet (incluant les balises)
pub(super) fn extract_function_blocks(content: &str) -> Result<Vec<String>> {
    let mut blocks = Vec::new();
    let mut remaining = content;

    while let Some(start) = remaining.find("<function=") {
        // Chercher le </function> correspondant
        let after_start = &remaining[start..];
        let end = after_start
            .find("</function>")
            .ok_or_else(|| anyhow!("Balise </function> introuvable"))?;

        // Extraire tout le bloc incluant <function=...> et </function>
        let block = &after_start[..end + "</function>".len()];
        blocks.push(block.to_string());

        remaining = &after_start[end + "</function>".len()..];
    }

    Ok(blocks)
}
