# Architecture

```mermaid
flowchart TD
    cli["<strong>Client OpenAI, Client Web</strong><br/>POST /v1/chat/completions"]
    dbeaver["<strong>Client API Responses</strong><br/>DBeaver<br/>POST /v1/responses"]
    claude["<strong>Client Anthropic</strong><br/>Claude Code<br/>POST /v1/messages"]
    audio["<strong>Client de transcription</strong><br/>albert-atelier<br/>POST /v1/audio/transcriptions"]

    trad_resp["translate/responses/"]
    trad_anth["translate/<br/>Anthropic vers OpenAI"]

    http["Cœur commun<br/>http + endpoints + routeur"]
    backend["<strong>Client Albert API Backend</strong><br/>client reqwest, authentification Bearer<br/>sanitize_message -> identifiants raccourcis<br/>bridge_tool_to_user -> ordre des rôles"]
    retry["retry::execute_with_retry<br/>classify : RPM / RPD / TPD<br/>throttle : cooldown par modèle<br/>backoff<br/>pannes 502 / 503 : reprise sans plafond"]
    pipeline["InterceptorPipeline (traits.rs)<br/>ToolCallFixerInterceptor<br/>détecte le XML, parse tool_call<br/>transforme en JSON<br/>met à jour finish_reason"]

    flux["flux/<br/>relais SSE au fil de l'eau, un émetteur par protocole<br/>le texte part aussitôt, les appels d'outils à la fin"]
    sortie_oai["streaming/openai/<br/>conversion JSON vers flux SSE au format OpenAI"]
    sortie_anth["translate/ : OpenAI vers Anthropic<br/>streaming/anthropic/<br/>SSE au format Anthropic"]

    cli --> http
    dbeaver --> trad_resp --> http
    claude --> trad_anth --> http
    audio -->|multipart relayé tel quel, sans traduction| backend
    http -->|ChatCompletionRequest| backend
    backend -->|envoi via retry/, sauf RETRY_ENABLED=false| retry
    retry -->|flux SSE d'Albert, défaut| flux
    retry -->|ChatCompletionResponse brute, STREAM_ENABLED=false| pipeline
    flux -->|réponse assemblée, à la fin du flux| pipeline
    flux -->|SSE au fil de l'eau| cli & claude
    pipeline -->|ChatCompletionResponse corrigée| sortie_oai
    pipeline --> sortie_anth
    sortie_oai -->|JSON ou flux SSE OpenAI| cli
    sortie_anth -->|JSON ou flux SSE Anthropic| claude

style dbeaver fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style claude fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style cli fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style audio fill:#d1fae5,stroke:#059669,stroke-width:2px,color:#065f46
style backend fill:#fca5a5,stroke:#dc2626,stroke-width:2px,color:#7f1d1d
```

## Composants clés

- **`src/main.rs`** : L'enchaînement seulement : arguments, puis appel à `demarrage`.
- **`src/demarrage.rs`** : Amorçage du serveur (chargement de la configuration, du backend et du pipeline, annonce des routes, puis `axum::serve` avec arrêt gracieux). Toute la logique HTTP vit dans `src/http/`.
- **`src/http/`** : Couche HTTP
  - `mod.rs` : état partagé `AppState`, assemblage du routeur (`build_router`), cœur commun `run_core()`, type d'erreur `AppError` (propagation du statut amont au client via `StatusHint`), construction des réponses SSE, timeout de lecture du corps des requêtes
  - `openai.rs` : endpoint `/v1/chat/completions`
  - `responses.rs` : endpoint `/v1/responses` (API Responses d'OpenAI, ajouté pour DBeaver)
  - `anthropic/` : endpoint `/v1/messages` (dont le passthrough Anthropic, le repli par palier et le relais des en-têtes `Retry-After` / `anthropic-ratelimit-*` / `x-request-id`)
  - `count_tokens.rs` : endpoint `/v1/messages/count_tokens`
  - `audio.rs` : endpoint `/v1/audio/transcriptions`, relais du multipart vers Albert, hors sluicer et hors reprise
  - `models/` : endpoints `/v1/models` et `/api/v1/models` (même liste, forme native de LM Studio, pour les clients qui n'y lisent pas la fenêtre de contexte)
  - `me.rs` : endpoints `/v1/me/info` et `/v1/me/usage`, relais des routes de compte d'Albert
  - `erreurs.rs` : verdict commun à tous les endpoints (statut à renvoyer, `Retry-After`, en-tête `x-should-retry`)
  - `etat/` : page d'état optionnelle sur `/` et `/status`, montée hors du `CorsLayer` et réservée à l'interface locale ; `js/` porte un fichier par carte, que `assemblage.rs` réunit en un seul script
- **`src/config/`** : Configuration via variables d'environnement (dont `RETRY_ENABLED`)
  - `lecture.rs` : lecture et conversion des variables
  - `mod.rs` : la configuration assemblée
- **`src/flux/`** : Relais du flux d'Albert au fil de l'eau : décodage SSE amont (`amont.rs`), accumulation, portillon, un émetteur par protocole et la retenue de fin de réponse (`etat.rs`)
- **`src/paliers/`** : Repli des modèles Claude par palier (Fable, Opus, Sonnet, Haiku) et politique de raisonnement associée à chacun
- **`src/metriques/`** : Compteurs d'activité lus par la page d'état
  - `modeles/` : appels aboutis par modèle et par client (reconnu à son `User-Agent`), fenêtre glissante d'une minute sur les jetons d'entrée, latences p50/p95, pic d'occupation du contexte
  - `compteurs.rs` : tables `nom -> occurrences` bornées (corrections, refus 429 par type de limite, erreurs par statut, requêtes par endpoint, pertes de traduction, motifs d'arrêt)
- **`src/models/openai/`** : Structures de données compatibles OpenAI (dont le fourre-tout `extra`, qui transmet à Albert les champs de requête que le proxy ne nomme pas)
- **`src/models/anthropic.rs`** : Structures du format Anthropic Messages (endpoint `/v1/messages`)
- **`src/models/responses.rs`** : Structures de requête de l'API Responses (endpoint `/v1/responses`)
- **`src/translate/mod.rs`** : Traduction Anthropic <-> OpenAI (requête et réponse)
- **`src/translate/responses/`** : Traduction Responses <-> OpenAI (requête et réponse)
- **`src/streaming/anthropic/`** : Conversion d'une réponse en flux SSE au format Anthropic
- **`src/utils/`** : Utilitaires sans dépendance externe
  - `xml_tool_call/` : parseur des tool calls au format XML (`<tool_call>`, `<function=...>`)
  - `bracket_tool_call.rs` : parseur des tool calls au format `[TOOL_CALLS]nom{...}`
  - `json_repair.rs` : réparation des arguments JSON tronqués ou mal formés
  - `mod.rs` : helpers `joindre_url` (normalisation des slashs pour les URL Albert) et `format_body_preview` (troncature d'un corps dans les logs)
- **`src/backend/mod.rs`** : type `StatusHint` (statut HTTP et `Retry-After` à propager au client, attaché aux erreurs du backend)
- **`src/backend/albert_client/`** : Client HTTP vers l'API Albert (Bearer, timeout réglable `ALBERT_TIMEOUT_SECS`, 300 s par défaut)
  - `mod.rs` : construction du client, seul point d'entrée
  - `chargement.rs` : préchargement des fenêtres et de la liste des modèles
  - `routes.rs` : les routes du compte Albert (`/v1/me/info`, `/v1/me/usage`)
  - `vues.rs` : ce que le client donne à lire au reste du proxy
  - `envoi.rs` : les deux chemins d'appel, complet et streamé
  - `preparation.rs` : mise en forme du corps et normalisation du couple `tools` / `tool_choice`
  - `message_sanitize.rs` : adaptations de messages exigées par Albert (identifiants raccourcis, repli des `system`, pontage des tours d'outil)
  - `context_log.rs` : log d'usage du contexte et du coût de la génération
  - `fenetres_contexte/` : table des fenêtres de contexte, apprise des refus (`refus.rs`), bornée par `planchers.rs`, tracée par `journal.rs`
- **`src/sluicer/`** : Portillon du débit vers Albert : plafonds, fenêtre glissante d'une minute, attente avant envoi
  - `mod.rs` : `Sluicer`, seul point d'entrée pour le reste du proxy
  - `portillon.rs` : l'attente avant l'envoi et la place réservée dans la fenêtre
  - `fenetre/` : fenêtre glissante par modèle, jetons et requêtes
  - `plafonds/` : les plafonds rangés par origine, relevé du compte (`compte.rs`), rattachement par rang (`par_modele.rs`), quotas du jour (`journalier.rs`), apprentissage des refus (`refus.rs`), lectures (`vues.rs`)
  - `journee/` : consommation depuis minuit UTC, `releve.rs` interrogeant `GET /v1/me/usage`
  - `prediction.rs` : coût prédit d'une requête, appris du tour précédent de la même conversation
  - `spreader.rs` : retenue de la fin d'une réponse le temps que la fenêtre rouvre (`SPREADER_ENABLED`) et lissage de la cadence au-dessus d'un seuil d'occupation (`SPREADER_LISSAGE`, défaut 25 %)
  - `attentes.rs` : registre des attentes en cours, par nature (`portillon`, `reprise`, `panne`, `spreader`)
  - `instantane.rs` : ce que la page d'état lit, sans rien recalculer
- **`src/backend/anthropic_client.rs`** : Backend de passthrough vers l'API Anthropic réelle (relais du corps en streaming)
- **`src/backend/retry/`** : Résilience face aux 429 et aux pannes d'Albert (active par défaut, `RETRY_ENABLED`)
  - `mod.rs` : façade exposée à `albert_client`
  - `classify/` : classification des 429 (RPM, RPD, TPD), calcul du backoff et cadence des reprises sur panne (502, 503)
  - `throttle/` : cooldown par modèle pour les quotas longs (RPD/TPD), qu'une panne n'arme pas
  - `execute/` : boucle d'envoi (`mod.rs`) et transformation des refus en décision (`refus.rs`)
- **`src/backend/sante.rs`** : État par modèle, tombé ou ayant déjà répondu ; seule trace d'une panne entre deux requêtes
- **`src/interceptors/traits.rs`** : Trait `ResponseInterceptor` et pipeline
- **`src/interceptors/tool_call_fixer/`** : Intercepteur de correction des tool calls (XML et `[TOOL_CALLS]`) vers le format JSON, 1er maillon du pipeline
- **`src/interceptors/tool_call_sanitizer/`** : Intercepteur qui filtre les tool calls structurés au `function.name` inexploitable (2e maillon du pipeline)
- **`src/interceptors/tool_call_args_repair.rs`** : Intercepteur qui répare les arguments JSON des tool calls (3e maillon du pipeline)
- **`src/streaming/openai/`** : Conversion d'une réponse complète en flux SSE
- **`src/telemetry/`** : Subscriber `tracing` : couche console (dont le tri des champs du préfixe, `champs_console.rs`) et export OTLP optionnel

## Modularité

Le patron d'intercepteurs permet d'ajouter facilement de nouvelles transformations :

```rust
// Exemple : ajouter un intercepteur de journalisation
struct JournalInterceptor;

impl ResponseInterceptor for JournalInterceptor {
    fn intercept(&self, response: ChatCompletionResponse) -> Result<Interception> {
        tracing::debug!("Réponse : {:?}", response);
        // Les étiquettes nomment ce qui a été corrigé, pour la page d'état.
        // Un intercepteur qui ne corrige rien en rend la liste vide.
        Ok(Interception {
            reponse: response,
            corrections: Vec::new(),
        })
    }

    fn name(&self) -> &str {
        "JournalInterceptor"
    }
}

// Dans main.rs, l'ordre du pipeline compte (voir src/interceptors/mod.rs)
let pipeline = InterceptorPipeline::new()
    .add(ToolCallFixerInterceptor::new())
    .add(JournalInterceptor);
```

L'intercepteur prend la réponse et en rend une autre, plutôt que de la modifier
sur place : une transformation qui échoue interrompt alors la chaîne sans laisser
de réponse à demi corrigée. La méthode `name` ne sert qu'aux journaux.
