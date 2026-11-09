//! Ce qu'Albert renvoie : réponse complète et chunks de streaming.
//!
//! Plusieurs champs sont volontairement tolérants (`Option`,
//! `#[serde(default)]`) : Albert renvoie parfois `null` là où la spécification
//! OpenAI attend une valeur et une désérialisation stricte ferait échouer la
//! requête entière pour un champ dont le proxy n'a pas besoin.

use super::requete::Message;
use serde::{Deserialize, Serialize};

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
    /// Empreinte d'Albert depuis OpenGateLLM 0.9, en nombres simples ; `carbon`
    /// la portait avant, en fourchettes. Les deux sont relayés tels que reçus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impacts: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requests: Option<u32>,
    /// Détail des jetons d'entrée, format OpenAI. Albert ne le renvoyait pas au
    /// 1er septembre 2026 ; il le renvoie en 0.9 (mesuré le 9 novembre 2026).
    /// C'est ici qu'arrive le nombre de jetons servis par le cache du moteur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens_details: Option<PromptTokensDetails>,
}

impl Usage {
    /// Jetons d'entrée servis par le cache du moteur, 0 si Albert ne le dit pas.
    pub fn jetons_caches(&self) -> u32 {
        self.prompt_tokens_details
            .as_ref()
            .and_then(|details| details.cached_tokens)
            .unwrap_or(0)
    }
}

/// Le `prompt_tokens_details` d'OpenAI. Seul `cached_tokens` intéresse le
/// proxy ; les autres champs sont ignorés à la lecture.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PromptTokensDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_tokens: Option<u32>,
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
    /// choisir un : les clients ne lisent pas tous le même et relayer les deux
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
    /// Date de création, horodatage Unix. Chez Albert, un modèle est un
    /// routeur : cette date suit l'ordre des `router_id`, seule façon de
    /// rattacher un quota du compte à son modèle.
    #[serde(default)]
    pub created: i64,
}
