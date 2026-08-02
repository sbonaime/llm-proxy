//! # Structures de l'API OpenAI (et donc d'Albert)
//!
//! Décrit la requête et la réponse de `/v1/chat/completions`, le format que le
//! proxy utilise en interne d'un bout à l'autre : le backend, le pipeline
//! d'intercepteurs et la conversion SSE ne connaissent que ces types.
//!
//! Le proxy ne nomme que les champs sur lesquels il agit. Ceux du corps de
//! requête qu'il ignore sont recueillis dans le fourre-tout
//! `ChatCompletionRequest::extra` et transmis à Albert tels quels, faute de
//! quoi ils seraient perdus à la réémission.
//!
//! Plusieurs champs de réponse sont volontairement tolérants (`Option`,
//! `#[serde(default)]`) : Albert renvoie parfois `null` là où la spécification
//! OpenAI attend une valeur, et une désérialisation stricte ferait échouer la
//! requête entière pour un champ dont le proxy n'a pas besoin.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    /// Champs du corps que ce type ne nomme pas, transmis à Albert tels quels.
    ///
    /// Le proxy ne déclare que les champs sur lesquels il agit. Tout le reste
    /// était auparavant perdu à la réémission de la requête, alors que ces
    /// champs sont le moyen normal de piloter un modèle : `top_p`, `stop`,
    /// `seed`, ou les extensions propres à un moteur, comme le
    /// `chat_template_kwargs` par lequel la configuration OpenCode publiée par
    /// l'équipe Albert active le raisonnement de DeepSeek-V4-Flash.
    ///
    /// Le fourre-tout se contente de recopier : le proxy n'interprète pas ces
    /// champs et laisse Albert les valider. Une carte vide ne sérialise rien,
    /// donc une requête sans champ inconnu part exactement comme avant.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum MessageContent {
    Text(String),
    Parts(Vec<ContentPart>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContentPart {
    #[serde(rename = "type")]
    pub part_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<ImageUrl>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImageUrl {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<MessageContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Raisonnement du modèle, hors spécification OpenAI.
    ///
    /// Champ de réponse seulement : le proxy ne le renseigne jamais dans une
    /// requête. Sans lui, la réponse étant reconstruite à partir des seuls
    /// champs connus, le raisonnement d'un modèle qui en produit était perdu en
    /// route et seule la réponse finale parvenait au client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    /// Même contenu sous le nom retenu par vLLM et par l'API DeepSeek.
    ///
    /// Les deux noms ne sont pas alternatifs : une réponse Albert porte les
    /// deux clés à la fois, l'une renseignée et l'autre nulle selon le moteur.
    /// Les déclarer comme deux alias d'un même champ ferait donc échouer la
    /// désérialisation sur un doublon. On lit les deux et on interroge le
    /// résultat par [`Message::raisonnement`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
}

impl Message {
    /// Raisonnement du modèle, quel que soit le nom sous lequel il est arrivé.
    ///
    /// Renvoie `None` si aucun des deux champs ne porte autre chose que des
    /// blancs. Les deux sont examinés à tour de rôle plutôt que de retenir le
    /// premier renseigné : un `reasoning` présent mais vide masquerait sinon un
    /// `reasoning_content` bien rempli.
    pub fn raisonnement(&self) -> Option<&str> {
        for contenu in [&self.reasoning, &self.reasoning_content]
            .into_iter()
            .flatten()
        {
            let contenu = contenu.trim();
            if !contenu.is_empty() {
                return Some(contenu);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    #[serde(rename = "type")]
    pub tool_type: String,
    pub function: FunctionDefinition,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolChoice {
    String(String),
    Object {
        #[serde(rename = "type")]
        tool_type: String,
        function: ToolChoiceFunction,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolChoiceFunction {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub tool_type: String,
    pub function: FunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionResponse {
    pub id: String,
    pub object: String,
    pub created: u64,
    pub model: String,
    pub choices: Vec<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_fingerprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub index: u32,
    pub message: Message,
    pub finish_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprobs: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carbon: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requests: Option<u32>,
}

// ============================================================================
// Structures pour le streaming SSE (Server-Sent Events)
// ============================================================================

/// Structure de réponse en mode streaming (chat.completion.chunk).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionChunk {
    pub id: String,
    pub object: String, // Toujours "chat.completion.chunk"
    pub created: u64,
    pub model: String,
    pub choices: Vec<ChunkChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_fingerprint: Option<String>,
}

/// Structure d'un choix dans un chunk de streaming.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkChoice {
    pub index: u32,
    pub delta: Delta,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprobs: Option<serde_json::Value>,
}

/// Delta : mise à jour incrémentale du contenu en mode streaming.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Delta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallDelta>>,
    /// Raisonnement du modèle, sous les deux noms rencontrés en réponse.
    ///
    /// Le proxy recopie celui qui était renseigné en amont plutôt que d'en
    /// choisir un : les clients ne lisent pas tous le même, et relayer les deux
    /// ferait afficher le raisonnement en double à celui qui lit les deux.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
}

/// Appel d'outil au format delta de streaming.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallDelta {
    pub index: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "type")]
    pub tool_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<FunctionCallDelta>,
}

/// Appel de fonction au format delta de streaming.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCallDelta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
}

// ============================================================================
// Liste des modèles (GET /v1/models, format OpenAI d'Albert)
// ============================================================================

/// Réponse de `GET /v1/models` d'Albert.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelList {
    pub data: Vec<ModelEntry>,
}

/// Une entrée de la liste des modèles Albert.
///
/// Le champ `type` indique la nature du modèle (`text-generation`,
/// `text-embeddings-inference`, `automatic-speech-recognition`...), ce qui
/// permet de ne garder que les modèles utilisables en conversation. Le champ
/// `aliases` fournit les noms courts stables (`openweight-*`) exposés par
/// Albert pour chaque modèle.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    #[serde(default, rename = "type")]
    pub model_type: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Fenêtre de contexte du modèle (nombre max de tokens). Exposée par Albert
    /// pour les modèles de conversation ; absente pour certains (audio...).
    #[serde(default)]
    pub max_context_length: Option<u32>,
}
