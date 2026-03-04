use anyhow::{anyhow, Result};
use std::collections::HashMap;

/// Détecte si le contenu contient des balises de tool call XML
pub fn contains_xml_tool_calls(content: &str) -> bool {
    content.contains("<tool_call>") && content.contains("</tool_call>")
}

/// Structure représentant un tool call parsé depuis le XML
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedToolCall {
    pub function_name: String,
    pub parameters: HashMap<String, String>,
}

/// Parse le XML et extrait tous les tool calls
/// Format attendu :
/// <tool_call>
/// <function=write_file>
/// <parameter=filename>
/// toto.txt
/// </parameter>
/// <parameter=content>
/// toto
/// </parameter>
/// </function>
/// </tool_call>
pub fn parse_xml_tool_calls(content: &str) -> Result<Vec<ParsedToolCall>> {
    let mut tool_calls = Vec::new();
    
    // Extraire tous les blocs <tool_call>...</tool_call>
    let tool_call_blocks = extract_blocks(content, "tool_call")?;
    
    for block in tool_call_blocks {
        let tool_call = parse_single_tool_call(&block)?;
        tool_calls.push(tool_call);
    }
    
    Ok(tool_calls)
}

/// Parse un seul bloc de tool call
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

/// Extrait le nom de la fonction depuis <function=nom>
fn extract_function_name(block: &str) -> Result<String> {
    let start_tag = "<function=";
    let start = block.find(start_tag)
        .ok_or_else(|| anyhow!("Balise <function= introuvable"))?;
    
    let after_start = &block[start + start_tag.len()..];
    let end = after_start.find('>')
        .ok_or_else(|| anyhow!("Fin de balise <function=> introuvable"))?;
    
    Ok(after_start[..end].trim().to_string())
}

/// Extrait tous les paramètres depuis les balises <parameter=nom>valeur</parameter>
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

/// Extrait tous les blocs entre <tag> et </tag>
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

/// Convertit les paramètres parsés en JSON string pour les arguments
pub fn parameters_to_json(parameters: &HashMap<String, String>) -> Result<String> {
    let json_value = serde_json::to_value(parameters)?;
    Ok(serde_json::to_string(&json_value)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contains_xml_tool_calls() {
        let with_tool_call = "<tool_call>\n<function=write_file>\n</tool_call>";
        assert!(contains_xml_tool_calls(with_tool_call));
        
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
}
