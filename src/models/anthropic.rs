//! # Structures de l'API Anthropic Messages
//!
//! Ce module décrit les types de la requête et de la réponse de l'endpoint
//! `/v1/messages` d'Anthropic (le format que parle Claude Code). Il ne contient
//! aucune logique : la traduction vers/depuis le format OpenAI est faite dans
//! le module `crate::translate`.
//!
//! Différences clés avec OpenAI (cf. `crate::models::openai`) :
//! - le prompt système est un champ `system` de premier niveau, pas un message ;
//! - le contenu d'un message est soit une chaîne, soit une liste de blocs typés
//!   (`text`, `image`, `tool_use`, `tool_result`) ;
//! - un résultat d'outil (`tool_result`) est porté par un message `user`, alors
//!   que chez OpenAI il devient un message séparé de rôle `tool` ;
//! - l'entrée d'un `tool_use` est un objet JSON, alors que les `arguments`
//!   d'un tool call OpenAI sont une chaîne contenant du JSON.

use serde::{Deserialize, Serialize};

// ============================================================================
// Requête entrante : POST /v1/messages
// ============================================================================

/// Corps d'une requête `/v1/messages` envoyée par Claude Code.
///
/// Les champs inconnus (par exemple `top_p`, `metadata`, `anthropic_version`)
/// sont ignorés silencieusement par serde, ce qui rend le proxy tolérant aux
/// évolutions du client.
#[derive(Debug, Clone, Deserialize)]
pub struct MessagesRequest {
    pub model: String,
    /// Nombre maximal de tokens à générer. Champ obligatoire côté Anthropic.
    pub max_tokens: u32,
    pub messages: Vec<Message>,
    /// Prompt système, absent ou sous forme de chaîne ou de blocs de texte.
    #[serde(default)]
    pub system: Option<System>,
    #[serde(default)]
    pub tools: Option<Vec<Tool>>,
    #[serde(default)]
    pub tool_choice: Option<ToolChoice>,
    #[serde(default)]
    pub temperature: Option<f32>,
    /// Séquences d'arrêt. Non transmises : la requête OpenAI du proxy ne porte
    /// pas de champ `stop` et Claude Code n'en dépend pas. Le champ est lu tout
    /// de même, par `translate::vers_openai`, qui compte cette perte de
    /// traduction (étiquette `stop_sequences_ignorees`) : la page d'état montre
    /// ainsi ce que le proxy renonce à faire suivre.
    #[serde(default)]
    pub stop_sequences: Option<Vec<String>>,
    #[serde(default)]
    pub stream: Option<bool>,
    /// Raisonnement demandé par le client. Lu, mais soumis à la politique du
    /// palier : voir `crate::paliers::Raisonnement`.
    #[serde(default)]
    pub thinking: Option<Thinking>,
}

/// Raisonnement demandé par le client dans une requête `/v1/messages`.
///
/// Anthropic joint un `budget_tokens` à `enabled`, que ce type ne déclare pas :
/// Albert n'expose qu'un interrupteur booléen, sans réglage d'intensité, donc
/// le proxy n'aurait rien à en faire. Le champ est simplement ignoré à la
/// désérialisation, comme tout champ non déclaré d'une variante de structure.
/// Le modéliser pour ne pas s'en servir ferait dépendre le sens de `enabled`
/// d'une valeur que le proxy ne transmet pas : un budget absent le ferait
/// alors passer pour une demande d'arrêt.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Thinking {
    Enabled {},
    Disabled,
    /// Valeur non reconnue : traitée comme une absence de demande, plutôt que
    /// de faire échouer la désérialisation de toute la requête.
    #[serde(other)]
    Unknown,
}

/// Un message de la conversation (rôle `user` ou `assistant`).
#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: MessageContent,
}

/// Corps d'une requête `/v1/messages/count_tokens`.
///
/// Volontairement plus souple que `MessagesRequest` : cette route ne génère
/// rien, donc `max_tokens` n'est pas envoyé par le client et ne doit pas être
/// exigé ici.
#[derive(Debug, Clone, Deserialize)]
pub struct CountTokensRequest {
    #[allow(dead_code)]
    pub model: String,
    #[serde(default)]
    pub system: Option<System>,
    pub messages: Vec<Message>,
}

/// Contenu d'un message : soit une simple chaîne, soit une liste de blocs.
///
/// `#[serde(untagged)]` demande à serde d'essayer chaque variante dans l'ordre :
/// une valeur JSON chaîne correspond à `Text`, un tableau à `Blocks`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

/// Prompt système : chaîne unique ou liste de blocs de texte.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum System {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

/// Description d'un outil disponible pour le modèle.
#[derive(Debug, Clone, Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Schéma JSON des paramètres (équivalent du `parameters` OpenAI).
    ///
    /// Optionnel, et cette absence porte du sens : un outil client en a
    /// toujours un, un outil serveur Anthropic jamais. Ces derniers
    /// (`web_search`, `bash`, `text_editor`, `code_execution`) ne sont pas
    /// exécutés par le client mais par l'infrastructure d'Anthropic, qui
    /// connaît leur signature ; le champ est alors omis. Exiger le schéma
    /// faisait échouer la désérialisation de toute la requête, donc chaque
    /// appel à WebSearch depuis Claude Code, sur un 400 terminal.
    #[serde(default)]
    pub input_schema: Option<serde_json::Value>,
}

/// Stratégie de choix d'outil demandée par le client.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolChoice {
    /// Le modèle décide librement d'appeler un outil ou non.
    Auto,
    /// Le modèle doit appeler au moins un outil.
    Any,
    /// Le modèle doit appeler l'outil nommé.
    Tool { name: String },
    /// Le modèle ne doit appeler aucun outil.
    None,
    /// Type non reconnu : traité comme `Auto`, plutôt que de faire échouer la
    /// désérialisation de toute la requête. Même précaution que sur
    /// [`Thinking`], et pour la même raison : un enum étiqueté sans variante de
    /// repli transforme la moindre nouveauté du client en 400 terminal.
    #[serde(other)]
    Unknown,
}

// ============================================================================
// Blocs de contenu (partagés requête et réponse)
// ============================================================================

/// Un bloc de contenu typé.
///
/// Les variantes `Text` et `ToolUse` servent à la fois en entrée et en sortie.
/// `Image` et `ToolResult` n'apparaissent qu'en entrée (dans les requêtes de
/// Claude Code). Le champ discriminant est `type` dans le JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Bloc de texte simple.
    Text { text: String },
    /// Bloc image (entrée uniquement).
    Image { source: ImageSource },
    /// Appel d'outil émis par l'assistant : `input` est un objet JSON.
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    /// Résultat d'un outil, porté par un message `user` (entrée uniquement).
    ToolResult {
        tool_use_id: String,
        #[serde(default)]
        content: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_error: Option<bool>,
    },
    /// Raisonnement de l'assistant.
    ///
    /// Émis en sortie quand Albert renvoie un champ de raisonnement, et accepté
    /// en entrée puisque Claude Code renvoie l'historique tel qu'il l'a reçu.
    /// La `signature` est celle qu'Anthropic joint à ses propres blocs pour les
    /// authentifier : le proxy n'en produit pas et ne vérifie pas celles qu'il
    /// reçoit, d'où un champ optionnel.
    Thinking {
        thinking: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// Bloc de type non modélisé (par ex. `document`, ou une image à source non
    /// gérée). Accepté pour ne pas faire échouer la désérialisation de toute la
    /// requête, puis ignoré lors de la traduction.
    #[serde(other)]
    Unknown,
}

/// Source d'une image inline.
///
/// Deux formes possibles chez Anthropic : base64 (`media_type` + `data`) ou une
/// URL (`url`). Tous les champs sont optionnels pour tolérer l'une ou l'autre
/// sans faire échouer la désérialisation ; la traduction ignore une source
/// inexploitable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageSource {
    #[serde(rename = "type")]
    pub source_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

// ============================================================================
// Réponse sortante : format d'une réponse `/v1/messages`
// ============================================================================

/// Réponse complète renvoyée au client au format Anthropic.
#[derive(Debug, Clone, Serialize)]
pub struct MessagesResponse {
    pub id: String,
    /// Toujours `"message"`.
    #[serde(rename = "type")]
    pub message_type: String,
    /// Toujours `"assistant"`.
    pub role: String,
    pub model: String,
    pub content: Vec<ContentBlock>,
    /// Raison d'arrêt : `end_turn`, `max_tokens`, `tool_use`, `stop_sequence`.
    pub stop_reason: Option<String>,
    pub stop_sequence: Option<String>,
    pub usage: Usage,
}

/// Comptage de tokens au format Anthropic.
#[derive(Debug, Clone, Serialize)]
pub struct Usage {
    pub input_tokens: u32,
    pub output_tokens: u32,
}
