//! Ce que le client envoie : corps de `/v1/chat/completions`, messages,
//! outils et appels d'outils.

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
    /// `seed` ou les extensions propres à un moteur, comme le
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
    /// Fichier joint, partie de type `file`. Albert la refuse : le proxy la
    /// remplace par le texte du PDF avant l'envoi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FichierJoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FichierJoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// Le contenu en data URI, `data:application/pdf;base64,...`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_data: Option<String>,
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

impl ChatCompletionRequest {
    /// Noms des outils que la requête déclare.
    pub fn noms_des_outils(&self) -> Vec<String> {
        self.tools
            .iter()
            .flatten()
            .map(|outil| outil.function.name.clone())
            .collect()
    }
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
    /// Absent quand la fonction n'a pas d'arguments (spec OpenAI, cas VSCode/Copilot).
    #[serde(default)]
    pub description: String,
    /// Absent quand la fonction n'a pas d'arguments (spec OpenAI, cas VSCode/Copilot).
    #[serde(default = "schema_objet_vide")]
    pub parameters: serde_json::Value,
}

/// Schéma vide substitué à un `parameters` absent.
pub(crate) fn schema_objet_vide() -> serde_json::Value {
    serde_json::json!({"type": "object", "properties": {}})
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
