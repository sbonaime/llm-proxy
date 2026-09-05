//! # Structures de l'API Responses d'OpenAI (`POST /v1/responses`)
//!
//! Corps de requête seulement : la réponse est construite en JSON par
//! [`crate::translate::responses`].
//!
//! Deux tolérances à l'entrée. DBeaver sérialise sans convention de nommage et
//! envoie `maxOutputTokens` et `callId` au lieu de `max_output_tokens` et
//! `call_id` : les deux graphies sont acceptées. Et `input`, comme le contenu
//! d'un élément, vaut soit une chaîne, soit une liste.

use super::openai::ToolChoice;
use serde::Deserialize;
use serde_json::Value;

/// Corps d'une requête `POST /v1/responses`.
#[derive(Debug, Clone, Deserialize)]
pub struct ResponsesRequest {
    pub model: String,
    #[serde(default)]
    pub input: Option<Entree>,
    /// Consigne système, placée en tête des messages.
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub stream: Option<bool>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default, alias = "maxOutputTokens")]
    pub max_output_tokens: Option<u32>,
    #[serde(default)]
    pub tools: Option<Vec<OutilResponses>>,
    #[serde(default, alias = "toolChoice")]
    pub tool_choice: Option<ToolChoice>,
}

/// Conversation d'entrée : un message utilisateur ou une liste d'éléments
/// mêlant messages, appels d'outils et résultats.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Entree {
    Texte(String),
    Items(Vec<ItemEntree>),
}

/// Un élément de la conversation d'entrée.
///
/// `type` vaut `message`, `function_call` ou `function_call_output`. Son
/// absence vaut `message`.
#[derive(Debug, Clone, Deserialize)]
pub struct ItemEntree {
    #[serde(default, rename = "type")]
    pub item_type: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub content: Option<Contenu>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arguments: Option<String>,
    #[serde(default, alias = "callId")]
    pub call_id: Option<String>,
    /// Résultat d'un appel d'outil (`function_call_output`).
    #[serde(default)]
    pub output: Option<String>,
}

/// Contenu d'un message : une chaîne ou une liste de parties typées.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Contenu {
    Texte(String),
    Parties(Vec<PartieContenu>),
}

/// Une partie de contenu. Seul le texte est lu, aucun client connu n'envoyant
/// d'image ici.
#[derive(Debug, Clone, Deserialize)]
pub struct PartieContenu {
    #[serde(default)]
    pub text: Option<String>,
}

impl Contenu {
    /// Texte du contenu, parties concaténées.
    pub fn en_texte(&self) -> String {
        match self {
            Contenu::Texte(texte) => texte.clone(),
            Contenu::Parties(parties) => parties
                .iter()
                .filter_map(|partie| partie.text.as_deref())
                .collect(),
        }
    }
}

/// Un outil déclaré par le client.
///
/// L'API Responses aplatit ce que `chat/completions` imbrique sous `function`.
#[derive(Debug, Clone, Deserialize)]
pub struct OutilResponses {
    /// Absent ou `function` pour une fonction. Les outils intégrés d'OpenAI
    /// portent leur propre type et n'ont pas de nom.
    #[serde(default, rename = "type")]
    pub tool_type: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub parameters: Option<Value>,
}
