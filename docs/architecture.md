# Architecture

```
Client CLI OpenAI, Client Web (CORS)   DBeaver      Claude Code (Anthropic)
    ↓ POST /v1/chat/completions      ↓ POST /v1/responses   ↓ POST /v1/messages
    │ (stream: true ou false)           │                   │
    │                    ┌──────────────────────┐ ┌────────────────────────────┐
    │                    │ translate/responses/ │ │ translate/ (Anthropic→OpenAI)│
    │                    └──────────────────────┘ └────────────────────────────┘
    │                                   │                   │
    └───────────────────┬───────────────┴───────────────────┘
                      ↓ ChatCompletionRequest
┌──────────────────────────────────────┐
│   http/ : routeur Axum + endpoints   │
│   run_core() : cœur commun           │
└──────────────────────────────────────┘
    ↓ ChatCompletionRequest
┌──────────────────────────────────────┐
│ AlbertBackend (albert_client/)       │
│   - reqwest client / Bearer auth     │
│   - 120s timeout                     │
│   - sanitize_message (ID raccourcis) │
│   - bridge_tool_to_user (ordre rôles)│
└──────────────────────────────────────┘
    ↓ envoi via retry/ (sauf RETRY_ENABLED=false)
┌──────────────────────────────────────┐
│ retry::execute_with_retry            │
│   - classify : RPM / RPD / TPD       │
│   - throttle : cooldown par modèle   │
│   - backoff 6 / 12 / 24 / 48s        │
└──────────────────────────────────────┘
    ↓ ChatCompletionResponse (brute)
┌──────────────────────────────────────┐
│ InterceptorPipeline (traits.rs)      │
│   ↓                                  │
│ ToolCallFixerInterceptor             │
│   - Détecte XML                      │
│   - Parse <tool_call>                │
│   - Transforme en JSON               │
│   - Met à jour finish_reason         │
└──────────────────────────────────────┘
    ↓ ChatCompletionResponse (corrigée)
┌──────────────────────────────────────┐         ┌────────────────────────────┐
│ streaming/openai/                    │         │ translate/ (OpenAI→Anthropic)│
│   - Conversion JSON → flux SSE       │         │ streaming/anthropic/         │
└──────────────────────────────────────┘         │   - SSE au format Anthropic  │
    ↓ JSON ou flux SSE OpenAI                     └────────────────────────────┘
Client CLI OpenAI, Client Web (CORS)                  ↓ JSON ou flux SSE Anthropic
                                                  Claude Code
```

## Composants clés

- **`src/main.rs`** : Amorçage du serveur uniquement (chargement de la configuration, du backend et du pipeline, puis `axum::serve` avec arrêt gracieux). Toute la logique HTTP vit dans `src/http/`.
- **`src/http/`** : Couche HTTP
  - `mod.rs` : état partagé `AppState`, assemblage du routeur (`build_router`), cœur commun `run_core()`, type d'erreur `AppError` (propagation du statut amont au client via `StatusHint`), construction des réponses SSE, timeout de lecture du corps des requêtes
  - `openai.rs` : endpoint `/v1/chat/completions`
  - `responses.rs` : endpoint `/v1/responses` (API Responses d'OpenAI, ajouté pour DBeaver)
  - `anthropic.rs` : endpoint `/v1/messages` (dont le passthrough Anthropic, le repli par palier et le relais des en-têtes `Retry-After` / `anthropic-ratelimit-*` / `x-request-id`)
  - `count_tokens.rs` : endpoint `/v1/messages/count_tokens`
  - `models.rs` : endpoints `/v1/models` et `/api/v1/models` (même liste, forme native de LM Studio, pour les clients qui n'y lisent pas la fenêtre de contexte)
  - `erreurs.rs` : verdict commun à tous les endpoints (statut à renvoyer, `Retry-After`, en-tête `x-should-retry`)
  - `etat/` : page d'état optionnelle sur `/` et `/status`, montée hors du `CorsLayer` et réservée à l'interface locale
- **`src/config.rs`** : Configuration via variables d'environnement (dont `RETRY_ENABLED`)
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
  - `mod.rs` : construction du client, préchargement des fenêtres, liste des modèles
  - `envoi.rs` : les deux chemins d'appel, complet et streamé
  - `plafonds_tpm.rs` : relevé du plafond de jetons par minute et attente avant envoi
  - `preparation.rs` : mise en forme du corps et normalisation du couple `tools` / `tool_choice`
  - `message_sanitize.rs` : adaptations de messages exigées par Albert (identifiants raccourcis, repli des `system`, pontage des tours d'outil)
  - `context_log.rs` : log d'usage du contexte et du coût de la génération
  - `fenetres_contexte/` : table des fenêtres de contexte des modèles
- **`src/backend/anthropic_client.rs`** : Backend de passthrough vers l'API Anthropic réelle (relais du corps en streaming)
- **`src/backend/retry/`** : Résilience face aux 429 (active par défaut, `RETRY_ENABLED`)
  - `mod.rs` : façade exposée à `albert_client`
  - `classify/` : classification des 429 (RPM, RPD, TPD) et calcul du backoff
  - `throttle/` : cooldown par modèle pour les quotas longs (RPD/TPD)
  - `execute/` : boucle d'envoi (`mod.rs`) et transformation des refus en décision (`refus.rs`)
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
