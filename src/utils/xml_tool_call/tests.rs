//! Tests du parseur de tool calls XML.

use super::interne::extract_function_name;
use super::*;
use std::collections::HashMap;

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
    assert_eq!(parsed["count"], 42); // devient number
    assert_eq!(parsed["flag"], true); // devient bool
    assert!(parsed["data"].is_object()); // devient objet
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
    assert_eq!(
        tool_call.parameters.get("filePath").unwrap(),
        "/home/jerome/toto.txt"
    );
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
