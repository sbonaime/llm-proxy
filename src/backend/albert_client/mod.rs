//! # Backend Albert
//!
//! Client HTTP vers l'API Albert (Étalab). Ce module connaît uniquement
//! `reqwest` : il envoie la requête et rend la réponse. La logique d'adaptation
//! des messages aux contraintes d'Albert vit dans les sous-modules :
//! - [`message_sanitize`] : nettoyage des IDs, pontage des rôles, repli des
//!   messages `system` en cours de conversation ;
//! - [`context_log`] : construction du log d'usage du contexte et du coût de
//!   la génération (durée de l'appel, jetons de sortie).

mod context_log;
mod message_sanitize;

use crate::backend::retry::{self, ThrottleState};
use crate::config::Config;
use crate::models::openai::{
    ChatCompletionRequest, ChatCompletionResponse, ModelEntry, ModelList, ToolChoice,
};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use context_log::{context_usage_message, generation_summary};
use message_sanitize::{bridge_tool_to_user, fold_inline_system, sanitize_message};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Délai minimal entre deux tentatives de chargement de la table des fenêtres
/// de contexte.
///
/// Sans ce délai, un Albert durablement injoignable ferait interroger
/// `/v1/models` à chaque requête de conversation, sans aucune chance de
/// succès supplémentaire.
const CONTEXT_RELOAD_COOLDOWN_SECS: u64 = 60;

/// État de la table des fenêtres de contexte, partagé entre les clones du
/// backend.
#[derive(Default)]
struct ContextLengths {
    /// Table `alias|id de modèle -> fenêtre de contexte (max_context_length)`,
    /// remplie depuis `/v1/models` d'Albert.
    table: HashMap<String, u32>,
    /// Passe à `true` dès qu'un chargement a abouti.
    ///
    /// Sert à distinguer deux situations que la seule table ne permet pas de
    /// départager : un modèle absent parce qu'Albert ne lui déclare pas de
    /// fenêtre (cas des modèles audio), et un modèle absent parce que la
    /// table n'a jamais pu être remplie. Seul le second cas justifie une
    /// nouvelle tentative.
    loaded: bool,
    /// Instant de la dernière tentative, pour espacer les reprises.
    last_attempt: Option<Instant>,
}

impl ContextLengths {
    /// Décide si une tentative de chargement est autorisée, et note l'instant
    /// de celle qui est accordée.
    ///
    /// Refuse dans deux cas : la table est déjà chargée, donc un modèle absent
    /// l'est réellement ; ou la tentative précédente est plus récente que
    /// `cooldown`, ce qui évite de marteler Albert quand il ne répond pas.
    ///
    /// # Arguments
    ///
    /// * `cooldown` - Délai minimal à respecter entre deux tentatives.
    fn claim_reload(&mut self, cooldown: Duration) -> bool {
        if self.loaded {
            return false;
        }
        let tentative_autorisee = match self.last_attempt {
            None => true,
            Some(instant) => instant.elapsed() >= cooldown,
        };
        if tentative_autorisee {
            self.last_attempt = Some(Instant::now());
        }
        tentative_autorisee
    }
}

#[derive(Clone)]
pub struct AlbertBackend {
    client: Client,
    config: Config,
    throttle: ThrottleState,
    /// Fenêtres de contexte des modèles, préchargées au démarrage et
    /// rechargées en tâche de fond si le préchargement a échoué. Sert à
    /// afficher le pourcentage de contexte utilisé dans les logs.
    context_lengths: Arc<Mutex<ContextLengths>>,
}

impl AlbertBackend {
    pub fn new(config: Config) -> Result<Self> {
        // Délai réglable par `ALBERT_TIMEOUT_SECS` : le temps de lecture du
        // contexte par Albert croît très vite avec sa taille, et une valeur trop
        // basse coupe les conversations longues (voir `Config`).
        let client = Client::builder()
            .timeout(Duration::from_secs(config.albert_timeout_secs))
            .build()
            .context("Impossible de créer le client HTTP")?;

        tracing::info!(
            "⏱  Délai maximal d'un appel à Albert : {} s",
            config.albert_timeout_secs
        );

        if config.retry_enabled {
            tracing::info!("🛡  Résilience 429 activée (RETRY_ENABLED=true)");
        } else {
            tracing::info!("🚫 Résilience 429 désactivée (RETRY_ENABLED=false ou non défini)");
        }

        Ok(Self {
            client,
            config,
            throttle: ThrottleState::new(),
            context_lengths: Arc::new(Mutex::new(ContextLengths::default())),
        })
    }

    /// Précharge la table des fenêtres de contexte depuis `/v1/models` d'Albert.
    ///
    /// Appelé une fois au démarrage. En cas d'échec (Albert injoignable), la
    /// table reste vide et les logs d'usage omettent simplement le pourcentage :
    /// la fonction ne fait jamais échouer le démarrage. Une reprise sera tentée
    /// plus tard, à la première requête de conversation, sans bloquer celle-ci
    /// (voir [`AlbertBackend::spawn_context_lengths_reload`]).
    pub async fn warm_context_lengths(&self) {
        if self.claim_context_reload() {
            self.reload_context_lengths().await;
        }
    }

    /// Autorise ou refuse une tentative de chargement, et note l'instant de la
    /// tentative accordée.
    ///
    /// Refuse dans deux cas : la table est déjà chargée, donc un modèle absent
    /// l'est réellement ; ou la tentative précédente est trop récente, ce qui
    /// évite de marteler Albert quand il ne répond pas.
    ///
    /// Le verrou est relâché en sortie, donc avant tout appel réseau : le garde
    /// d'un `Mutex` de la bibliothèque standard ne doit jamais traverser un
    /// `await`, sous peine de rendre la future non `Send`.
    ///
    /// La décision elle-même vit dans [`ContextLengths::claim_reload`].
    fn claim_context_reload(&self) -> bool {
        let Ok(mut etat) = self.context_lengths.lock() else {
            return false;
        };
        etat.claim_reload(Duration::from_secs(CONTEXT_RELOAD_COOLDOWN_SECS))
    }

    /// Interroge `/v1/models` et remplace la table des fenêtres de contexte.
    ///
    /// N'échoue jamais : un appel infructueux laisse la table en l'état et se
    /// contente d'un avertissement, la table vide étant déjà gérée à
    /// l'affichage.
    async fn reload_context_lengths(&self) {
        let models = match self.list_models().await {
            Ok(models) => models,
            Err(e) => {
                tracing::warn!("Impossible de charger les fenêtres de contexte : {:#}", e);
                return;
            }
        };

        let Ok(mut etat) = self.context_lengths.lock() else {
            return;
        };
        etat.table.clear();
        for m in models {
            if let Some(max) = m.max_context_length {
                for alias in &m.aliases {
                    etat.table.insert(alias.clone(), max);
                }
                etat.table.insert(m.id.clone(), max);
            }
        }
        etat.loaded = true;
        tracing::info!(
            "📊 Fenêtres de contexte chargées ({} entrée(s))",
            etat.table.len()
        );
    }

    /// Lance un rechargement de la table en tâche de fond, si les conditions
    /// sont réunies.
    ///
    /// Volontairement détaché : la réponse d'Albert est déjà construite quand
    /// cet appel a lieu, et attendre `/v1/models` ici retarderait le client
    /// pour une information qui ne sert qu'aux logs. Le pourcentage réapparaît
    /// donc à la requête suivante, pas à celle-ci.
    fn spawn_context_lengths_reload(&self) {
        if !self.claim_context_reload() {
            return;
        }
        let backend = self.clone();
        tokio::spawn(async move {
            backend.reload_context_lengths().await;
        });
    }

    /// Renvoie la fenêtre de contexte connue pour un modèle (alias ou id), si
    /// elle a été chargée.
    fn context_length_for(&self, model: &str) -> Option<u32> {
        let etat = self.context_lengths.lock().ok()?;
        etat.table.get(model).copied()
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

        // `stream_options` n'a de sens qu'avec `stream: true`, et la spécification
        // OpenAI la refuse dans le cas contraire. Le champ traverse le proxy par
        // le fourre-tout des champs inconnus, alors que le flux vers Albert vient
        // d'être coupé juste au-dessus : on l'écarte par précaution, sans attendre
        // de savoir si Albert la tolère, un client qui demande `include_usage`
        // n'ayant de toute façon aucun flux à recevoir de ce côté.
        if request.extra.remove("stream_options").is_some() {
            tracing::debug!("stream_options retiré (le proxy interroge Albert en non-streamé)");
        }

        if !request.extra.is_empty() {
            let noms: Vec<&str> = request.extra.keys().map(String::as_str).collect();
            tracing::debug!(
                "Champs de requête transmis tels quels : {}",
                noms.join(", ")
            );
        }

        // Nettoyer les champs incompatibles avec l'API Albert
        request.messages = request.messages.into_iter().map(sanitize_message).collect();

        // Replier les messages `system` insérés en cours de conversation dans
        // le message voisin (Albert n'accepte le rôle `system` qu'en tête).
        request.messages = fold_inline_system(request.messages);

        // Insérer un tour assistant entre un message `tool` et un message
        // suivant qui n'est ni `tool` ni `assistant` (Albert refuse un `user`
        // ou `system` juste après un `tool`).
        request.messages = bridge_tool_to_user(request.messages);

        ajuster_outils(&mut request);

        tracing::debug!("Envoi requête vers Albert: {}", url);
        tracing::trace!("Requête: {:?}", request);

        let body = bytes::Bytes::from(
            serde_json::to_vec(&request).context("Impossible de sérialiser la requête")?,
        );

        // Chronomètre l'appel pour le journaliser plus bas. Le proxy interroge
        // Albert sans streaming, donc cette durée est aussi celle que le client
        // passe à attendre son premier caractère.
        let debut_appel = Instant::now();

        let response_body = if self.config.retry_enabled {
            retry::execute_with_retry(
                &self.client,
                &url,
                &self.config.albert_api_key,
                body,
                &request.model,
                &self.throttle,
            )
            .await?
        } else {
            retry::execute_simple(&self.client, &url, &self.config.albert_api_key, body).await?
        };

        let duree_appel = debut_appel.elapsed();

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
        // La même ligne porte le coût de la génération, durée et jetons de
        // sortie, pour qu'une attente longue se lise sans recouper le journal.
        if let Some(usage) = completion_response.usage.as_ref() {
            let max = self
                .context_length_for(&request.model)
                .or_else(|| self.context_length_for(&completion_response.model));
            // Fenêtre inconnue alors qu'Albert vient manifestement de répondre :
            // le préchargement du démarrage a probablement échoué. On retente
            // en tâche de fond pour que le pourcentage revienne de lui-même.
            if max.is_none() {
                self.spawn_context_lengths_reload();
            }
            // Albert ne compte pas les jetons d'un appel d'outil : le résumé a
            // besoin de le savoir pour ne pas annoncer une réponse vide.
            let contient_appel_outil = completion_response.choices.iter().any(|choix| {
                choix
                    .message
                    .tool_calls
                    .as_ref()
                    .is_some_and(|appels| !appels.is_empty())
            });

            let (message, depasse_seuil) =
                context_usage_message(&request.model, usage.prompt_tokens, max);
            let generation =
                generation_summary(duree_appel, usage.completion_tokens, contient_appel_outil);
            if depasse_seuil {
                tracing::warn!(
                    "{} -- {} -- proche de la limite, pensez à /compact ou /new",
                    message,
                    generation
                );
            } else {
                tracing::info!("{} -- {}", message, generation);
            }
        } else {
            // Albert n'a pas renvoyé de bloc `usage`. Le temps d'attente reste
            // l'information la plus utile du journal, on ne le perd pas.
            tracing::info!(
                "📊 Contexte {} : usage absent de la réponse -- réponse en {:.1} s",
                request.model,
                duree_appel.as_secs_f64()
            );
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

/// Met le couple `tools` / `tool_choice` en conformité avec ce qu'attend Albert.
///
/// Trois ajustements, exclusifs les uns des autres :
///
/// - **liste vide** : `tools: []` fait rejeter la requête entière en 400
///   ("`tools` must not be an empty array"). Claude Code envoie ce tableau vide
///   sur ses requêtes auxiliaires (génération du titre de session, par
///   exemple), qui échouaient donc toutes. Le champ est retiré, et
///   `tool_choice` part avec, n'ayant plus d'objet ;
/// - **liste non vide sans `tool_choice`** : le modèle répond alors par du
///   texte là où il aurait dû appeler un outil, et Claude Code reçoit un tour
///   sans action. Quatre des cinq modèles de conversation d'Albert n'appellent
///   aucun outil sans ce champ, y compris sur une consigne impérative triviale
///   à outil unique. Le cinquième, `openweight-large`, y résiste mais échoue à
///   son tour sur une demande ouverte du genre "crée un programme qui...",
///   c'est-à-dire exactement ce qu'un utilisateur de Claude Code écrit. Le
///   symptôme varie : `openweight-code-2` s'arrête après une phrase d'annonce,
///   les autres rédigent une longue réponse texte à la place de l'appel. Le
///   mécanisme exact n'est pas déterminé et les mesures ne sont pas stables
///   dans le temps, d'où l'absence de chiffres ici ; le constat, lui, se
///   revérifie en une minute. La valeur `"auto"` rend l'appel possible sans le
///   forcer : c'est la sémantique voulue, et c'est aussi le défaut que la
///   spécification OpenAI prévoit déjà en présence d'outils. L'expliciter ne
///   change donc pas la requête du client, elle la fait seulement respecter
///   par Albert ;
/// - **`tool_choice` sans `tools`** : Albert rejette là aussi la requête en 400
///   ("When using `tool_choice`, `tools` must be set"), symétriquement du cas
///   de la liste vide. Le champ resté seul est donc retiré.
fn ajuster_outils(request: &mut ChatCompletionRequest) {
    let Some(outils) = &request.tools else {
        if request.tool_choice.is_some() {
            tracing::debug!("🧹 `tool_choice` orphelin retiré (aucun outil transmis)");
            request.tool_choice = None;
        }
        return;
    };

    if outils.is_empty() {
        tracing::debug!("🧹 `tools: []` retiré de la requête (incompatible Albert)");
        request.tools = None;
        request.tool_choice = None;
    } else if request.tool_choice.is_none() {
        tracing::debug!(
            "🔧 `tool_choice: \"auto\"` ajouté ({} outil(s) sans stratégie explicite)",
            outils.len()
        );
        request.tool_choice = Some(ToolChoice::String("auto".to_string()));
    }
}

#[cfg(test)]
mod tests;
