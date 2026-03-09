//! # Parseur de tool calls XML
//!
//! Ce module fournit les fonctions de détection et de parsing des tool calls au format XML.
//! Il supporte deux formats différents :
//!
//! ## Format 1 : Avec wrapper `<tool_call>`
//! Utilisé par certains modèles, ce format encapsule la fonction dans une balise `<tool_call>` :
//! ```xml
//! <tool_call>
//! <function=write_file>
//! <parameter=filename>toto.txt</parameter>
//! </function>
//! </tool_call>
//! ```
//!
//! ## Format 2 : Sans wrapper (OpenCode)
//! Ce format omet la balise wrapper et commence directement par la fonction :
//! ```xml
//! <function=write>
//! <parameter=content>toto</parameter>
//! <parameter=filePath>/home/user/toto.txt</parameter>
//! </function>
//! ```
//!
//! Les deux formats sont détectés et parsés automatiquement.

use anyhow::{anyhow, Result};
use std::collections::HashMap;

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
/// Supporte deux formats :
/// Format 1 (avec wrapper) :
/// <tool_call>
/// <function=write_file>
/// <parameter=filename>toto.txt</parameter>
/// </function>
/// </tool_call>
///
/// Format 2 (sans wrapper) :
/// <function=write_file>
/// <parameter=filename>toto.txt</parameter>
/// </function>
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

/// Parse un seul bloc de tool call
///
/// Extrait le nom de la fonction et tous ses paramètres depuis un bloc XML.
///
/// # Arguments
/// * `block` - Le bloc XML contenant la fonction et ses paramètres
///
/// # Retour
/// Un `ParsedToolCall` contenant le nom de fonction et les paramètres parsés
fn parse_single_tool_call(block: &str) -> Result<ParsedToolCall> {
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
fn extract_function_name(block: &str) -> Result<String> {
    let start_tag = "<function=";
    let start = block.find(start_tag)
        .ok_or_else(|| anyhow!("Balise <function= introuvable"))?;
    
    let after_start = &block[start + start_tag.len()..];
    let end = after_start.find('>')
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
        let name_end = after_start.find('>')
            .ok_or_else(|| anyhow!("Fin de nom de paramètre introuvable"))?;
        
        let param_name = after_start[..name_end].trim().to_string();
        
        let value_start = &after_start[name_end + 1..];
        let value_end = value_start.find("</parameter>")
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
fn extract_blocks(content: &str, tag: &str) -> Result<Vec<String>> {
    let mut blocks = Vec::new();
    let start_tag = format!("<{}>", tag);
    let end_tag = format!("</{}>", tag);
    
    let mut remaining = content;
    
    loop {
        let start = match remaining.find(&start_tag) {
            Some(pos) => pos,
            None => break,
        };
        
        let after_start = &remaining[start + start_tag.len()..];
        let end = after_start.find(&end_tag)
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
fn extract_function_blocks(content: &str) -> Result<Vec<String>> {
    let mut blocks = Vec::new();
    let mut remaining = content;
    
    loop {
        // Chercher <function=
        let start = match remaining.find("<function=") {
            Some(pos) => pos,
            None => break,
        };
        
        // Chercher le </function> correspondant
        let after_start = &remaining[start..];
        let end = after_start.find("</function>")
            .ok_or_else(|| anyhow!("Balise </function> introuvable"))?;
        
        // Extraire tout le bloc incluant <function=...> et </function>
        let block = &after_start[..end + "</function>".len()];
        blocks.push(block.to_string());
        
        remaining = &after_start[end + "</function>".len()..];
    }
    
    Ok(blocks)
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
mod tests {
    use super::*;

    #[test]
    fn test_contains_xml_tool_calls() {
        let with_tool_call = "<tool_call>\n<function=write_file>\n</tool_call>";
        assert!(contains_xml_tool_calls(with_tool_call));
        
        let without_wrapper = "<function=write>\n</function>";
        assert!(contains_xml_tool_calls(without_wrapper));
        
        let without_tool_call = "Ceci est une réponse normale";
        assert!(!contains_xml_tool_calls(without_tool_call));
    }

    #[test]
    fn test_parse_simple_tool_call() {
        let xml = r#"<tool_call>
<function=write_file>
<parameter=filename>
toto.txt
</parameter>
<parameter=content>
toto
</parameter>
</function>
</tool_call>"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 1);
        
        let tool_call = &result[0];
        assert_eq!(tool_call.function_name, "write_file");
        assert_eq!(tool_call.parameters.get("filename").unwrap(), "toto.txt");
        assert_eq!(tool_call.parameters.get("content").unwrap(), "toto");
    }

    #[test]
    fn test_parse_multiple_tool_calls() {
        let xml = r#"<tool_call>
<function=read_file>
<parameter=filename>test.txt</parameter>
</function>
</tool_call>
<tool_call>
<function=write_file>
<parameter=filename>output.txt</parameter>
<parameter=content>hello</parameter>
</function>
</tool_call>"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 2);
        
        assert_eq!(result[0].function_name, "read_file");
        assert_eq!(result[1].function_name, "write_file");
    }

    #[test]
    fn test_parameters_to_json() {
        let mut params = HashMap::new();
        params.insert("filename".to_string(), "test.txt".to_string());
        params.insert("content".to_string(), "hello world".to_string());
        
        let json = parameters_to_json(&params).unwrap();
        let parsed: HashMap<String, String> = serde_json::from_str(&json).unwrap();
        
        assert_eq!(parsed.get("filename").unwrap(), "test.txt");
        assert_eq!(parsed.get("content").unwrap(), "hello world");
    }

    #[test]
    fn test_parameters_to_json_with_json_value() {
        // Cas réel : todowrite avec un tableau JSON dans le paramètre "todos"
        let mut params = HashMap::new();
        params.insert(
            "todos".to_string(),
            r#"[{"id":"1","content":"test","status":"pending"}]"#.to_string(),
        );

        let json = parameters_to_json(&params).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();

        // "todos" doit être un tableau, pas une string
        assert!(parsed["todos"].is_array(), "todos doit être un array JSON");
        assert_eq!(parsed["todos"][0]["content"], "test");
    }

    #[test]
    fn test_parameters_to_json_mixed_types() {
        let mut params = HashMap::new();
        params.insert("name".to_string(), "simple string".to_string());
        params.insert("count".to_string(), "42".to_string());
        params.insert("flag".to_string(), "true".to_string());
        params.insert("data".to_string(), r#"{"key":"value"}"#.to_string());

        let json = parameters_to_json(&params).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed["name"], "simple string"); // reste string
        assert_eq!(parsed["count"], 42);             // devient number
        assert_eq!(parsed["flag"], true);            // devient bool
        assert!(parsed["data"].is_object());         // devient objet
    }

    #[test]
    fn test_extract_function_name() {
        let block = "<function=write_file>\n<parameter=test>value</parameter>\n</function>";
        let name = extract_function_name(block).unwrap();
        assert_eq!(name, "write_file");
    }

    #[test]
    fn test_parse_tool_call_with_mixed_content() {
        let xml = r#"Some text before
<tool_call>
<function=my_function>
<parameter=param1>value1</parameter>
</function>
</tool_call>
Some text after"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].function_name, "my_function");
    }

    #[test]
    fn test_parse_empty_parameter_value() {
        let xml = r#"<tool_call>
<function=test_func>
<parameter=empty></parameter>
<parameter=filled>value</parameter>
</function>
</tool_call>"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].parameters.get("empty").unwrap(), "");
        assert_eq!(result[0].parameters.get("filled").unwrap(), "value");
    }

    #[test]
    fn test_contains_xml_tool_calls_without_wrapper() {
        // Format sans <tool_call> wrapper
        let without_wrapper = r#"<function=write>
<parameter=content>toto</parameter>
</function>"#;
        assert!(contains_xml_tool_calls(without_wrapper));
        
        let with_wrapper = "<tool_call><function=write></function></tool_call>";
        assert!(contains_xml_tool_calls(with_wrapper));
    }

    #[test]
    fn test_parse_tool_call_without_wrapper() {
        // Format OpenCode réel sans <tool_call> wrapper
        let xml = r#"<function=write>
<parameter=content>
toto
</parameter>
<parameter=filePath>
/home/jerome/toto.txt
</parameter>
</function>"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 1);
        
        let tool_call = &result[0];
        assert_eq!(tool_call.function_name, "write");
        assert_eq!(tool_call.parameters.get("content").unwrap(), "toto");
        assert_eq!(tool_call.parameters.get("filePath").unwrap(), "/home/jerome/toto.txt");
    }

    #[test]
    fn test_parse_multiple_functions_without_wrapper() {
        let xml = r#"<function=read>
<parameter=file>input.txt</parameter>
</function>
<function=write>
<parameter=file>output.txt</parameter>
</function>"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 2);
        
        assert_eq!(result[0].function_name, "read");
        assert_eq!(result[1].function_name, "write");
    }

    #[test]
    fn test_parse_with_text_before_function() {
        // Format réel OpenCode avec texte avant le tool call
        let xml = r#"Je vais créer un fichier nommé toto.txt dans le répertoire courant.

<function=write>
<parameter=content>
toto
</parameter>
<parameter=filePath>
/home/jerome/toto.txt
</parameter>
</function>"#;

        let result = parse_xml_tool_calls(xml).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].function_name, "write");
    }
}
