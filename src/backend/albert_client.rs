use crate::backend::retry::{self, ThrottleState};
use crate::config::Config;
use crate::models::openai::{
    ChatCompletionRequest, ChatCompletionResponse, Message, MessageContent, ModelEntry, ModelList,
};
use anyhow::{Context, Result};
use reqwest::Client;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

/// Seuil (en %) d'occupation du contexte au-delà duquel le log passe en `WARN`.
const CONTEXT_WARN_PERCENT: u32 = 85;

/// Délai maximal (en secondes) d'une requête vers Albert.
///
/// Généreux, car un modèle lent ou un contexte très long peut légitimement
/// mettre plus d'une minute à répondre. Au-delà, la requête est abandonnée avec
/// une erreur de timeout plutôt que de rester pendante indéfiniment.
const ALBERT_TIMEOUT_SECS: u64 = 120;

#[derive(Clone)]
pub struct AlbertBackend {
    client: Client,
    config: Config,
    throttle: ThrottleState,
    /// Table `alias|id de modèle -> fenêtre de contexte (max_context_length)`,
    /// préchargée depuis `/v1/models` d'Albert. Sert à afficher le pourcentage
    /// de contexte utilisé dans les logs. Partagée entre les clones du backend.
    context_lengths: Arc<Mutex<HashMap<String, u32>>>,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(ALBERT_TIMEOUT_SECS))
            .build()
            .context("Impossible de créer le client HTTP")?;

        if config.retry_enabled {
            tracing::info!("🛡  Résilience 429 activée (RETRY_ENABLED=true)");
        } else {
            tracing::info!("🚫 Résilience 429 désactivée (RETRY_ENABLED=false ou non défini)");
        }

        Ok(Self {
            client,
            config,
            throttle: ThrottleState::new(),
            context_lengths: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Précharge la table des fenêtres de contexte depuis `/v1/models` d'Albert.
    ///
    /// Appelé une fois au démarrage. En cas d'échec (Albert injoignable), la
    /// table reste vide et les logs d'usage omettent simplement le pourcentage :
    /// la fonction ne fait jamais échouer le démarrage.
    pub async fn warm_context_lengths(&self) {
        match self.list_models().await {
            Ok(models) => {
                let Ok(mut map) = self.context_lengths.lock() else {
                    return;
                };
                for m in models {
                    if let Some(max) = m.max_context_length {
                        for alias in &m.aliases {
                            map.insert(alias.clone(), max);
                        }
                        map.insert(m.id.clone(), max);
                    }
                }
                tracing::info!("📊 Fenêtres de contexte chargées ({} entrée(s))", map.len());
            }
            Err(e) => {
                tracing::warn!(
                    "Impossible de précharger les fenêtres de contexte : {:#}",
                    e
                );
            }
        }
    }

    /// Renvoie la fenêtre de contexte connue pour un modèle (alias ou id), si
    /// elle a été préchargée.
    fn context_length_for(&self, model: &str) -> Option<u32> {
        let map = self.context_lengths.lock().ok()?;
        map.get(model).copied()
    }

    // Le span isole la partie "appel Albert" (retries compris) dans la trace
    // de la requête HTTP. L'attribut suit la convention sémantique GenAI
    // d'OpenTelemetry (`gen_ai.request.model`) ; l'alias et le repli étant
    // résolus par les handlers avant cet appel, il reflète le modèle
    // réellement demandé à Albert.
    #[tracing::instrument(
        name = "albert_send",
        skip_all,
        fields(gen_ai.request.model = %request.model)
    )]
    pub async fn send_request(
        &self,
        mut request: ChatCompletionRequest,
    ) -> Result<ChatCompletionResponse> {
        let url = self.config.albert_completions_url();

        // Forcer stream: false -- le proxy gère lui-même la conversion SSE
        request.stream = Some(false);

        // Nettoyer les champs incompatibles avec l'API Albert
        request.messages = request.messages.into_iter().map(sanitize_message).collect();

        // Replier les messages `system` insérés en cours de conversation dans
        // le message voisin (Albert n'accepte le rôle `system` qu'en tête).
        request.messages = fold_inline_system(request.messages);

        // Insérer un tour assistant entre un message `tool` et un message
        // suivant qui n'est ni `tool` ni `assistant` (Albert refuse un `user`
        // ou `system` juste après un `tool`).
        request.messages = bridge_tool_to_user(request.messages);

        tracing::debug!("Envoi requête vers Albert: {}", url);
        tracing::trace!("Requête: {:?}", request);

        let body = bytes::Bytes::from(
            serde_json::to_vec(&request).context("Impossible de sérialiser la requête")?,
        );

        let response_body = if self.config.retry_enabled {
            retry::execute_with_retry(
                &self.client,
                &url,
                &self.config.albert_api_key,
                body,
                &self.throttle,
            )
            .await?
        } else {
            retry::execute_simple(&self.client, &url, &self.config.albert_api_key, body).await?
        };

        tracing::trace!("Réponse brute: {}", response_body);

        let completion_response: ChatCompletionResponse = serde_json::from_str(&response_body)
            .with_context(|| {
                format!(
                    "Impossible de désérialiser la réponse d'Albert. Corps: {}",
                    format_body_preview(&response_body, 200)
                )
            })?;

        tracing::debug!(
            "Réponse reçue: id={}, model={}, choices={}",
            completion_response.id,
            completion_response.model,
            completion_response.choices.len()
        );

        // Log d'usage du contexte : Albert renvoie le compte exact de tokens
        // d'entrée (usage.prompt_tokens). Rapporté à la fenêtre du modèle, il
        // donne le pourcentage de contexte utilisé, et passe en WARN au-delà
        // du seuil pour signaler qu'une compaction (/compact, /new) approche.
        if let Some(usage) = completion_response.usage.as_ref() {
            let max = self
                .context_length_for(&request.model)
                .or_else(|| self.context_length_for(&completion_response.model));
            let (message, depasse_seuil) =
                context_usage_message(&request.model, usage.prompt_tokens, max);
            if depasse_seuil {
                tracing::warn!(
                    "{} -- proche de la limite, pensez à /compact ou /new",
                    message
                );
            } else {
                tracing::info!("{}", message);
            }
        }

        Ok(completion_response)
    }

    /// Récupère la liste des modèles exposés par Albert (`GET /v1/models`).
    ///
    /// Sert à alimenter la découverte de modèles de Claude Code. Un délai court
    /// est appliqué car cette requête doit répondre vite (le client abandonne
    /// la découverte au bout de quelques secondes).
    pub async fn list_models(&self) -> Result<Vec<ModelEntry>> {
        let url = crate::utils::joindre_url(&self.config.albert_api_url, "models");

        let response = self
            .client
            .get(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .context("Erreur lors de la récupération des modèles Albert")?;

        let statut = response.status();
        let corps = response
            .text()
            .await
            .context("Lecture de la réponse /models d'Albert")?;

        if !statut.is_success() {
            anyhow::bail!(
                "Erreur HTTP {} depuis Albert /models: {}",
                statut,
                format_body_preview(&corps, 200)
            );
        }

        let liste: ModelList = serde_json::from_str(&corps).with_context(|| {
            format!(
                "Impossible de désérialiser /models d'Albert. Corps: {}",
                format_body_preview(&corps, 200)
            )
        })?;

        Ok(liste.data)
    }
}

/// Formate un corps de réponse pour l'inclusion dans un message d'erreur,
/// en tronquant sur frontière de **caractère Unicode** plutôt que d'octet.
///
/// Le slicing par octets `&body[..N]` panique si l'octet `N` tombe au
/// milieu d'un caractère UTF-8 multi-octets (situation très probable sur
/// des réponses Albert en français : `é`, `è`, `à`, `ç`...). Cette fonction
/// utilise `chars().take()` pour découper sur frontière de caractère, ce
/// qui rend l'opération sûre quel que soit l'encodage du corps.
fn format_body_preview(body: &str, max_chars: usize) -> String {
    let preview: String = body.chars().take(max_chars).collect();
    if preview.len() < body.len() {
        format!("{}...", preview)
    } else {
        preview
    }
}

/// Réduit un ID de tool call à 9 caractères de façon déterministe.
///
/// L'API Albert impose une limite de longueur sur les IDs de tool calls.
/// Cette fonction produit toujours la même sortie pour une même entrée,
/// ce qui garantit la cohérence dans les conversations multi-tours.
fn shorten_id(id: &str) -> String {
    if id.len() <= 9 {
        return id.to_string();
    }
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    format!("{:09x}", hasher.finish() % 0x0010_0000_0000u64)
}

/// Nettoie un message avant envoi à l'API Albert.
///
/// Corrections appliquées :
/// - `tool_calls: []` vide → supprimé (champ absent)
/// - `tool_calls[].id` trop long → tronqué à 9 caractères
/// - `tool_call_id` trop long → tronqué à 9 caractères
fn sanitize_message(mut msg: Message) -> Message {
    // Supprimer tool_calls vide
    if let Some(ref tcs) = msg.tool_calls {
        if tcs.is_empty() {
            msg.tool_calls = None;
        }
    }

    // Raccourcir les IDs de tool calls individuels
    if let Some(ref mut tcs) = msg.tool_calls {
        for tc in tcs.iter_mut() {
            tc.id = shorten_id(&tc.id);
        }
    }

    // Raccourcir le tool_call_id de référence (messages role: "tool")
    if let Some(ref id) = msg.tool_call_id.clone() {
        msg.tool_call_id = Some(shorten_id(id));
    }

    msg
}

/// Insère un tour assistant minimal entre un message `tool` et un message
/// suivant qui n'est ni `tool` ni `assistant`.
///
/// L'API Albert valide l'ordre des rôles plus strictement que la spec OpenAI :
/// un message `tool` ne peut être suivi que d'un autre `tool` ou d'un
/// `assistant`, jamais directement d'un `user` (ou `system`). Les clients en
/// mode agent (OpenCode, Claude Code via `/v1/messages`...) produisent pourtant
/// une séquence `tool` -> `user` dès que l'utilisateur enchaîne une nouvelle
/// instruction juste après un tour d'outil, ce qu'Albert rejette avec
/// `400 Unexpected role 'user' after role 'tool'`.
///
/// Le message pont a un contenu non vide (Albert refuse aussi un `content: ""`) :
/// une simple espace est la plus petite valeur acceptée et reste invisible pour
/// le modèle, donc elle ne change pas la réponse.
fn bridge_tool_to_user(messages: Vec<Message>) -> Vec<Message> {
    let mut result: Vec<Message> = Vec::with_capacity(messages.len());
    for msg in messages {
        if let Some(prev) = result.last() {
            if prev.role == "tool" && msg.role != "tool" && msg.role != "assistant" {
                result.push(bridge_message());
            }
        }
        result.push(msg);
    }
    result
}

/// Construit le tour assistant pont inséré par `bridge_tool_to_user`.
fn bridge_message() -> Message {
    Message {
        role: "assistant".to_string(),
        content: Some(MessageContent::Text(" ".to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }
}

/// Replie tout message `system` situé en cours de conversation (hors en-tête)
/// dans un message voisin, car l'API Albert n'accepte le rôle `system` qu'en
/// tête de la conversation.
///
/// Cette version de Claude Code insère certains rappels système
/// (`<system-reminder>`) comme messages `system` distincts au milieu des tours.
/// Albert, plus strict que la spec OpenAI, rejette alors la requête avec
/// `400 Unexpected role 'system' after role 'assistant'`. Plutôt que de
/// rétrograder ces messages en `user` -- ce qui créerait deux tours `user`
/// consécutifs, autre motif de rejet d'Albert -- on fusionne leur texte dans
/// le message suivant (typiquement le tour utilisateur auquel le rappel se
/// rattache), ou, faute de suivant, dans le message précédent. La séquence ne
/// fait que rétrécir : aucune nouvelle adjacence de rôles n'est introduite.
fn fold_inline_system(messages: Vec<Message>) -> Vec<Message> {
    let mut result: Vec<Message> = Vec::with_capacity(messages.len());
    let mut seen_non_system = false;
    // Textes des messages `system` en attente de rattachement au message suivant.
    let mut pending: Vec<String> = Vec::new();
    let mut folded = 0usize;

    for msg in messages {
        // Un `system` en tête (avant tout autre rôle) est légitime : on le garde.
        if msg.role == "system" && seen_non_system {
            if let Some(texte) = message_text(&msg) {
                if !texte.is_empty() {
                    pending.push(texte);
                }
            }
            folded += 1;
            continue;
        }

        if msg.role != "system" {
            seen_non_system = true;
        }

        let mut msg = msg;
        if !pending.is_empty() {
            prepend_text(&mut msg, &pending.join("\n"));
            pending.clear();
        }
        result.push(msg);
    }

    // Rappels résiduels (aucun message suivant) : rattachés au dernier message.
    if !pending.is_empty() {
        if let Some(dernier) = result.last_mut() {
            append_text(dernier, &pending.join("\n"));
        }
    }

    if folded > 0 {
        tracing::info!(
            "🩹 {} message(s) système en cours de conversation fusionné(s) dans le message voisin (compat. Albert)",
            folded
        );
    }

    result
}

/// Extrait le texte d'un message OpenAI (contenu chaîne, ou parties `text`
/// concaténées). `None` si le message n'a pas de contenu textuel.
fn message_text(msg: &Message) -> Option<String> {
    match &msg.content {
        Some(MessageContent::Text(texte)) => Some(texte.clone()),
        Some(MessageContent::Parts(parties)) => {
            let textes: Vec<String> = parties.iter().filter_map(|p| p.text.clone()).collect();
            Some(textes.join("\n"))
        }
        None => None,
    }
}

/// Préfixe le contenu textuel d'un message par `texte` (suivi d'un saut de
/// ligne). Préserve un contenu multimodal en insérant une partie `text` en tête.
fn prepend_text(msg: &mut Message, texte: &str) {
    match msg.content.take() {
        Some(MessageContent::Text(existant)) => {
            msg.content = Some(MessageContent::Text(format!("{}\n{}", texte, existant)));
        }
        Some(MessageContent::Parts(mut parties)) => {
            parties.insert(0, partie_texte(texte));
            msg.content = Some(MessageContent::Parts(parties));
        }
        None => {
            msg.content = Some(MessageContent::Text(texte.to_string()));
        }
    }
}

/// Ajoute `texte` (précédé d'un saut de ligne) à la fin du contenu textuel d'un
/// message. Préserve un contenu multimodal en ajoutant une partie `text`.
fn append_text(msg: &mut Message, texte: &str) {
    match msg.content.take() {
        Some(MessageContent::Text(existant)) => {
            msg.content = Some(MessageContent::Text(format!("{}\n{}", existant, texte)));
        }
        Some(MessageContent::Parts(mut parties)) => {
            parties.push(partie_texte(texte));
            msg.content = Some(MessageContent::Parts(parties));
        }
        None => {
            msg.content = Some(MessageContent::Text(texte.to_string()));
        }
    }
}

/// Construit une partie de contenu OpenAI de type `text`.
fn partie_texte(texte: &str) -> crate::models::openai::ContentPart {
    crate::models::openai::ContentPart {
        part_type: "text".to_string(),
        text: Some(texte.to_string()),
        image_url: None,
    }
}

/// Construit le message de log d'usage du contexte et indique si le seuil
/// d'alerte (`CONTEXT_WARN_PERCENT`) est atteint.
///
/// - `max = Some(n)` (n > 0) : affiche `prompt / n tokens (P%)` et signale un
///   dépassement du seuil.
/// - `max = None` ou `0` : fenêtre inconnue, affiche seulement le nombre de
///   tokens, sans pourcentage et sans alerte.
fn context_usage_message(model: &str, prompt_tokens: u32, max: Option<u32>) -> (String, bool) {
    match max {
        Some(max) if max > 0 => {
            let pct = (prompt_tokens as u64 * 100 / max as u64) as u32;
            (
                format!(
                    "📊 Contexte {} : {} / {} tokens ({}%)",
                    model, prompt_tokens, max, pct
                ),
                pct >= CONTEXT_WARN_PERCENT,
            )
        }
        _ => (
            format!(
                "📊 Contexte {} : {} tokens (fenêtre inconnue)",
                model, prompt_tokens
            ),
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{Message, MessageContent};

    #[tokio::test]
    #[ignore] // Test d'intégration, nécessite ALBERT_API_KEY
    async fn test_real_request_to_albert() {
        dotenvy::dotenv().ok();

        // Ce test peut panic car il nécessite ALBERT_API_KEY
        let config = Config::from_env().expect("Config invalide");
        let backend = AlbertBackend::new(config).expect("Impossible de créer le backend");

        let request = ChatCompletionRequest {
            model: "openweight-code".to_string(),
            messages: vec![Message {
                role: "user".to_string(),
                content: Some(MessageContent::Text("Dis bonjour".to_string())),
                tool_calls: None,
                tool_call_id: None,
                name: None,
            }],
            tools: None,
            tool_choice: None,
            temperature: None,
            max_tokens: Some(50),
            stream: Some(false),
        };

        let response = backend
            .send_request(request)
            .await
            .expect("Erreur lors de la requête");

        assert!(!response.id.is_empty());
        assert_eq!(response.model, "openweight-code");
        assert!(!response.choices.is_empty());
        assert!(response.choices[0].message.content.is_some());
    }

    #[test]
    fn test_backend_creation() {
        // Test que le backend se crée correctement avec une config valide
        let config = Config {
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: 8080,
            albert_api_url: "https://albert.api.etalab.gouv.fr/v1".to_string(),
            albert_api_key: "test_key".to_string(),
            retry_enabled: true,
            passthrough_enabled: false,
            anthropic_api_url: "https://api.anthropic.com".to_string(),
            anthropic_api_key: None,
            passthrough_prefix: "claude".to_string(),
            anthropic_version: "2023-06-01".to_string(),
            fallback_model: "openweight-large".to_string(),
        };

        let backend = AlbertBackend::new(config);
        assert!(backend.is_ok());
    }

    #[test]
    fn test_shorten_id_short_unchanged() {
        assert_eq!(shorten_id("abc123"), "abc123");
        assert_eq!(shorten_id("123456789"), "123456789"); // exactement 9 chars
    }

    #[test]
    fn test_shorten_id_long_truncated() {
        let long_id = "call_550e8400e29b41d4a716446655440000";
        let short = shorten_id(long_id);
        assert_eq!(short.len(), 9);
        // Déterministe : même entrée → même sortie
        assert_eq!(shorten_id(long_id), short);
    }

    #[test]
    fn test_sanitize_message_empty_tool_calls() {
        let msg = Message {
            role: "assistant".to_string(),
            content: None,
            tool_calls: Some(vec![]),
            tool_call_id: None,
            name: None,
        };
        let sanitized = sanitize_message(msg);
        assert!(sanitized.tool_calls.is_none());
    }

    #[test]
    fn test_sanitize_message_long_tool_call_id() {
        let msg = Message {
            role: "tool".to_string(),
            content: Some(MessageContent::Text("résultat".to_string())),
            tool_calls: None,
            tool_call_id: Some("call_550e8400e29b41d4a716446655440000".to_string()),
            name: None,
        };
        let sanitized = sanitize_message(msg);
        assert_eq!(sanitized.tool_call_id.unwrap().len(), 9);
    }

    #[test]
    fn format_body_preview_short_body_unchanged() {
        let preview = format_body_preview("hello", 200);
        assert_eq!(preview, "hello");
    }

    #[test]
    fn format_body_preview_long_ascii_truncated() {
        let body: String = "a".repeat(300);
        let preview = format_body_preview(&body, 200);
        assert_eq!(preview.len(), 203); // 200 chars + "..."
        assert!(preview.ends_with("..."));
        assert!(preview.starts_with(&"a".repeat(200)));
    }

    /// Régression du panic UTF-8 : `&body[..200]` paniquait quand l'octet
    /// 200 tombait au milieu d'un caractère UTF-8 multi-octets. Avec
    /// `chars().take(200)`, le découpage se fait sur frontière de caractère
    /// et l'opération est sûre.
    #[test]
    fn format_body_preview_handles_utf8_boundary() {
        // 199 octets ASCII, puis un 'é' (2 octets en UTF-8). Avec un
        // slicing `&body[..200]`, l'octet 200 tomberait au milieu du 'é'
        // → panic. Cette fonction doit retourner sans paniquer.
        let body = format!("{}{}", "x".repeat(199), "é et plus de texte invalide");
        let preview = format_body_preview(&body, 200);
        assert!(preview.starts_with(&"x".repeat(199)));
        assert!(preview.contains('é'));
        assert!(preview.ends_with("..."));
    }

    /// Construit un message de test avec un rôle et un contenu texte donnés.
    fn msg(role: &str) -> Message {
        Message {
            role: role.to_string(),
            content: Some(MessageContent::Text("x".to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    fn roles(messages: &[Message]) -> Vec<&str> {
        messages.iter().map(|m| m.role.as_str()).collect()
    }

    #[test]
    fn context_usage_message_sous_le_seuil() {
        let (msg, over) = context_usage_message("openweight-code", 131072, Some(262144));
        assert!(msg.contains("openweight-code"));
        assert!(msg.contains("131072 / 262144"));
        assert!(msg.contains("(50%)"));
        assert!(!over);
    }

    #[test]
    fn context_usage_message_au_dessus_du_seuil() {
        // 230145 / 262144 = 87 % >= 85 %
        let (msg, over) = context_usage_message("openweight-code", 230145, Some(262144));
        assert!(msg.contains("(87%)"));
        assert!(over);
    }

    #[test]
    fn context_usage_message_pile_au_seuil() {
        // 85 % exactement doit déclencher l'alerte.
        let (_msg, over) = context_usage_message("m", 85, Some(100));
        assert!(over);
    }

    #[test]
    fn context_usage_message_fenetre_inconnue() {
        let (msg, over) = context_usage_message("openweight-audio", 1000, None);
        assert!(msg.contains("fenêtre inconnue"));
        assert!(!msg.contains('%'));
        assert!(!over);
    }

    #[test]
    fn context_usage_message_max_zero_traite_comme_inconnu() {
        // Un max à 0 ne doit pas provoquer de division par zéro.
        let (msg, over) = context_usage_message("m", 10, Some(0));
        assert!(msg.contains("fenêtre inconnue"));
        assert!(!over);
    }

    #[test]
    fn bridge_inserts_assistant_between_tool_and_user() {
        let messages = vec![msg("user"), msg("assistant"), msg("tool"), msg("user")];
        let result = bridge_tool_to_user(messages);
        assert_eq!(
            roles(&result),
            ["user", "assistant", "tool", "assistant", "user"]
        );
        // Le contenu du pont doit être non vide (Albert refuse content: "").
        assert_eq!(
            result[3].content,
            Some(MessageContent::Text(" ".to_string()))
        );
    }

    #[test]
    fn bridge_inserts_before_system_too() {
        let messages = vec![msg("tool"), msg("system")];
        let result = bridge_tool_to_user(messages);
        assert_eq!(roles(&result), ["tool", "assistant", "system"]);
    }

    #[test]
    fn bridge_leaves_tool_then_assistant_untouched() {
        let messages = vec![msg("tool"), msg("assistant")];
        let result = bridge_tool_to_user(messages);
        assert_eq!(roles(&result), ["tool", "assistant"]);
    }

    #[test]
    fn bridge_leaves_consecutive_tools_untouched() {
        let messages = vec![msg("tool"), msg("tool"), msg("assistant")];
        let result = bridge_tool_to_user(messages);
        assert_eq!(roles(&result), ["tool", "tool", "assistant"]);
    }

    #[test]
    fn bridge_leaves_trailing_tool_untouched() {
        // Un `tool` en fin de séquence n'a pas de suivant : pas de pont.
        let messages = vec![msg("assistant"), msg("tool")];
        let result = bridge_tool_to_user(messages);
        assert_eq!(roles(&result), ["assistant", "tool"]);
    }

    #[test]
    fn format_body_preview_exactly_at_limit() {
        let body: String = "b".repeat(200);
        let preview = format_body_preview(&body, 200);
        assert_eq!(preview.len(), 200);
        assert!(!preview.ends_with("..."));
    }

    /// Construit un message OpenAI de rôle et contenu textuel donnés.
    fn msg_txt(role: &str, texte: &str) -> Message {
        Message {
            role: role.to_string(),
            content: Some(MessageContent::Text(texte.to_string())),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        }
    }

    /// Lit le contenu textuel d'un message (panique si absent ou multimodal).
    fn texte(msg: &Message) -> &str {
        match &msg.content {
            Some(MessageContent::Text(t)) => t.as_str(),
            _ => panic!("contenu texte attendu"),
        }
    }

    #[test]
    fn fold_keeps_leading_system() {
        // Un `system` en tête est légitime : rien à replier.
        let messages = vec![msg("system"), msg("user"), msg("assistant")];
        let result = fold_inline_system(messages);
        assert_eq!(roles(&result), ["system", "user", "assistant"]);
    }

    #[test]
    fn fold_keeps_multiple_leading_systems() {
        // Plusieurs `system` consécutifs en tête restent tels quels.
        let messages = vec![msg("system"), msg("system"), msg("user")];
        let result = fold_inline_system(messages);
        assert_eq!(roles(&result), ["system", "system", "user"]);
    }

    #[test]
    fn fold_merges_inline_system_into_next() {
        // Cas du bug : `system` après `assistant` -> fusionné dans le `user` suivant.
        let messages = vec![
            msg_txt("user", "salut"),
            msg_txt("assistant", "bonjour"),
            msg_txt("system", "rappel"),
            msg_txt("user", "continue"),
        ];
        let result = fold_inline_system(messages);
        assert_eq!(roles(&result), ["user", "assistant", "user"]);
        assert_eq!(texte(&result[2]), "rappel\ncontinue");
    }

    #[test]
    fn fold_merges_consecutive_inline_systems() {
        // Deux `system` en cours de conversation, fusionnés ensemble dans le suivant.
        let messages = vec![
            msg_txt("assistant", "ok"),
            msg_txt("system", "r1"),
            msg_txt("system", "r2"),
            msg_txt("user", "suite"),
        ];
        let result = fold_inline_system(messages);
        assert_eq!(roles(&result), ["assistant", "user"]);
        assert_eq!(texte(&result[1]), "r1\nr2\nsuite");
    }

    #[test]
    fn fold_merges_trailing_system_into_previous() {
        // Un `system` en dernière position (aucun suivant) rejoint le précédent.
        let messages = vec![
            msg_txt("user", "salut"),
            msg_txt("assistant", "reponse"),
            msg_txt("system", "rappel final"),
        ];
        let result = fold_inline_system(messages);
        assert_eq!(roles(&result), ["user", "assistant"]);
        assert_eq!(texte(&result[1]), "reponse\nrappel final");
    }

    #[test]
    fn fold_then_bridge_handles_tool_then_system() {
        // Séquence agent réaliste : tool -> system -> user.
        // Le repli retire le `system` (tool -> user), puis le bridge insère
        // l'assistant pont exigé par Albert entre `tool` et `user`.
        let messages = vec![
            msg("assistant"),
            msg("tool"),
            msg_txt("system", "rappel"),
            msg_txt("user", "suite"),
        ];
        let result = bridge_tool_to_user(fold_inline_system(messages));
        assert_eq!(roles(&result), ["assistant", "tool", "assistant", "user"]);
        assert_eq!(texte(&result[3]), "rappel\nsuite");
    }
}
