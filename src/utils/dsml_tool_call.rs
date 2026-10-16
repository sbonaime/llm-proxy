//! # Parseur de tool calls au format DSML
//!
//! Format de DeepSeek V4. vLLM le convertit d'ordinaire, mais avant sa v0.30
//! il le laisse en texte quand la balise d'ouverture `<｜DSML｜tool_calls>`
//! manque ou est fausse (ticket 95) :
//!
//! ```text
//! <｜DSML｜invoke name="bash">
//! <｜DSML｜parameter name="command" string="true">ls</｜DSML｜parameter>
//! </｜DSML｜invoke>
//! ```
//!
//! Seuls les blocs `invoke` comptent : les balises `tool_calls` autour, justes
//! ou non, sont ignorées.
//!
//! ponytail: contournement provisoire, à retirer quand Albert sera sur vLLM >= 0.30.

use std::collections::HashMap;

use anyhow::{anyhow, Result};

use super::xml_tool_call::ParsedToolCall;

const INVOKE: &str = "<｜DSML｜invoke name=\"";
const FIN_INVOKE: &str = "</｜DSML｜invoke>";
const PARAMETRE: &str = "<｜DSML｜parameter name=\"";
const FIN_PARAMETRE: &str = "</｜DSML｜parameter>";

/// Détecte au moins un bloc `invoke` complet.
pub fn contains_dsml_tool_calls(content: &str) -> bool {
    content
        .find(INVOKE)
        .is_some_and(|debut| content[debut..].contains(FIN_INVOKE))
}

/// Parse tous les blocs `invoke` du contenu.
pub fn parse_dsml_tool_calls(content: &str) -> Result<Vec<ParsedToolCall>> {
    let mut appels = Vec::new();
    let mut reste = content;

    while let Some(debut) = reste.find(INVOKE) {
        let (nom, suite) = reste[debut + INVOKE.len()..]
            .split_once("\">")
            .ok_or_else(|| anyhow!("Nom d'appel DSML non fermé"))?;
        let (corps, suite) = suite
            .split_once(FIN_INVOKE)
            .ok_or_else(|| anyhow!("Balise {FIN_INVOKE} introuvable"))?;

        appels.push(ParsedToolCall {
            function_name: nom.trim().to_string(),
            parameters: parametres(corps)?,
        });
        reste = suite;
    }

    Ok(appels)
}

/// Lit les paramètres d'un bloc. Une valeur `string="true"` est rangée en
/// chaîne JSON : [`super::xml_tool_call::parameters_to_json`] la garde ainsi
/// en chaîne, même quand elle ressemble à un nombre.
fn parametres(corps: &str) -> Result<HashMap<String, String>> {
    let mut parametres = HashMap::new();
    let mut reste = corps;

    while let Some(debut) = reste.find(PARAMETRE) {
        let (nom, suite) = reste[debut + PARAMETRE.len()..]
            .split_once('"')
            .ok_or_else(|| anyhow!("Nom de paramètre DSML non fermé"))?;
        let (attributs, suite) = suite
            .split_once('>')
            .ok_or_else(|| anyhow!("Balise de paramètre DSML non fermée"))?;
        let (valeur, suite) = suite
            .split_once(FIN_PARAMETRE)
            .ok_or_else(|| anyhow!("Balise {FIN_PARAMETRE} introuvable"))?;

        let valeur = if attributs.contains("string=\"true\"") {
            serde_json::to_string(valeur)?
        } else {
            valeur.to_string()
        };
        parametres.insert(nom.to_string(), valeur);
        reste = suite;
    }

    Ok(parametres)
}
