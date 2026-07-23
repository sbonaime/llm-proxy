//! # Parseur de tool calls au format `[TOOL_CALLS]`
//!
//! Observé le 2026-07-19 avec `openweight-medium` (Mistral-Small-3.2-24B) sur
//! Albert : le modèle émet parfois son appel d'outil sous la forme d'un jeton
//! littéral `[TOOL_CALLS]` suivi directement du nom de la fonction puis d'un
//! objet JSON d'arguments, sans wrapper ni séparateur :
//!
//! ```text
//! [TOOL_CALLS]terminal{"command": "date"}
//! ```
//!
//! Ce format diffère du format Mistral "officiel" (`[TOOL_CALLS][{"name": ...,
//! "arguments": {...}}]`, un tableau JSON de `{name, arguments}`) : ici il n'y a
//! ni tableau ni clés `name`/`arguments`, seulement le nom collé à l'objet JSON
//! d'arguments. Plusieurs appels peuvent se succéder dans le même contenu,
//! chacun précédé de son propre jeton `[TOOL_CALLS]`.

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use serde_json::Value;

use super::xml_tool_call::ParsedToolCall;

const MARKER: &str = "[TOOL_CALLS]";

/// Détecte la présence d'au moins un appel `[TOOL_CALLS]nom{...}` valide.
pub fn contains_bracket_tool_calls(content: &str) -> bool {
    let mut remaining = content;
    while let Some(pos) = remaining.find(MARKER) {
        let after_marker = &remaining[pos + MARKER.len()..];
        if find_function_and_json(after_marker).is_some() {
            return true;
        }
        remaining = after_marker;
    }
    false
}

/// Parse tous les appels d'outils au format `[TOOL_CALLS]nom{...}` présents dans le contenu.
pub fn parse_bracket_tool_calls(content: &str) -> Result<Vec<ParsedToolCall>> {
    let mut tool_calls = Vec::new();
    let mut remaining = content;

    while let Some(pos) = remaining.find(MARKER) {
        let after_marker = &remaining[pos + MARKER.len()..];

        let Some((name, json_str, json_end)) = find_function_and_json(after_marker) else {
            remaining = after_marker;
            continue;
        };

        let value: Value = serde_json::from_str(json_str)
            .map_err(|e| anyhow!("JSON invalide après [TOOL_CALLS]{}: {}", name, e))?;
        let object = value
            .as_object()
            .ok_or_else(|| anyhow!("Les arguments de {} ne sont pas un objet JSON", name))?;

        let mut parameters = HashMap::new();
        for (key, val) in object {
            parameters.insert(key.clone(), json_value_to_param_string(val));
        }

        tool_calls.push(ParsedToolCall {
            function_name: name.to_string(),
            parameters,
        });

        remaining = &after_marker[json_end..];
    }

    Ok(tool_calls)
}

/// Depuis le texte juste après `[TOOL_CALLS]`, extrait le nom de fonction (les
/// caractères autorisés par la spec OpenAI : alphanumériques, `_` et `-`,
/// jusqu'à la première `{`) et le bloc JSON équilibré qui suit.
///
/// # Retour
/// `(nom_fonction, json_brut, position_de_fin_du_json)`, la position étant
/// relative au début de `text` -- pratique pour reprendre le scan juste après.
fn find_function_and_json(text: &str) -> Option<(&str, &str, usize)> {
    let brace_pos = text.find('{')?;
    let name = text[..brace_pos].trim();
    // Le tiret est autorisé par la spec OpenAI (`^[a-zA-Z0-9_-]{1,64}$`) : sans
    // lui, un outil au nom en kebab-case serait rejeté ici et l'appel perdu
    // silencieusement.
    let nom_valide = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if name.is_empty() || !nom_valide {
        return None;
    }

    let json_len = find_matching_brace(&text[brace_pos..])?;
    Some((
        name,
        &text[brace_pos..brace_pos + json_len],
        brace_pos + json_len,
    ))
}

/// Trouve la longueur du bloc JSON commençant par la première `{` de `text`,
/// en respectant les chaînes JSON (accolades à l'intérieur de chaînes
/// ignorées) et l'échappement `\"`.
fn find_matching_brace(text: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;

    for (i, c) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }

        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + c.len_utf8());
                }
            }
            _ => {}
        }
    }

    None
}

/// Sérialise une valeur JSON de la façon attendue par `parameters_to_json` :
/// une string JSON reste une string brute (pas de guillemets ajoutés), toute
/// autre valeur (nombre, bool, objet, tableau, null) est réinjectée sous sa
/// forme JSON textuelle pour que `parameters_to_json` la re-parse à l'identique.
fn json_value_to_param_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contains_bracket_tool_calls() {
        assert!(contains_bracket_tool_calls(
            r#"[TOOL_CALLS]terminal{"command": "date"}"#
        ));
        assert!(!contains_bracket_tool_calls("Ceci est une réponse normale"));
        assert!(!contains_bracket_tool_calls(
            "On mentionne [TOOL_CALLS] sans JSON derrière"
        ));
    }

    #[test]
    fn test_parse_single_call() {
        let content = r#"[TOOL_CALLS]terminal{"command": "date"}"#;
        let result = parse_bracket_tool_calls(content).unwrap();

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].function_name, "terminal");
        assert_eq!(result[0].parameters.get("command").unwrap(), "date");
    }

    #[test]
    fn test_parse_nested_json_arguments() {
        let content =
            r#"[TOOL_CALLS]todowrite{"todos": [{"id": "1", "status": "pending"}], "count": 1}"#;
        let result = parse_bracket_tool_calls(content).unwrap();

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].function_name, "todowrite");
        assert_eq!(result[0].parameters.get("count").unwrap(), "1");

        let todos_json = result[0].parameters.get("todos").unwrap();
        let todos: Value = serde_json::from_str(todos_json).unwrap();
        assert_eq!(todos[0]["id"], "1");
    }

    #[test]
    fn test_parse_multiple_calls() {
        let content = r#"[TOOL_CALLS]read_file{"filename": "a.txt"}[TOOL_CALLS]write_file{"filename": "b.txt", "content": "hi"}"#;
        let result = parse_bracket_tool_calls(content).unwrap();

        assert_eq!(result.len(), 2);
        assert_eq!(result[0].function_name, "read_file");
        assert_eq!(result[1].function_name, "write_file");
    }

    #[test]
    fn test_parse_with_text_preamble() {
        // Reproduit un message WhatsApp (via hermes) observé le 2026-07-19 :
        // "date" précédé d'une phrase d'introduction du modèle.
        let content = "Je vérifie la date.\n[TOOL_CALLS]terminal{\"command\": \"date\"}";
        let result = parse_bracket_tool_calls(content).unwrap();

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].function_name, "terminal");
        assert_eq!(result[0].parameters.get("command").unwrap(), "date");
    }

    #[test]
    fn test_no_match_without_json_object() {
        let result = parse_bracket_tool_calls("[TOOL_CALLS] mais pas de JSON ici").unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn test_braces_inside_json_string_values_do_not_break_matching() {
        let content = r#"[TOOL_CALLS]echo{"text": "valeur avec une { accolade } dedans"}"#;
        let result = parse_bracket_tool_calls(content).unwrap();

        assert_eq!(result.len(), 1);
        assert_eq!(
            result[0].parameters.get("text").unwrap(),
            "valeur avec une { accolade } dedans"
        );
    }
}
