# Architecture

```
Client CLI OpenAI                          Claude Code (Anthropic)
    ↓ POST /v1/chat/completions                 ↓ POST /v1/messages
    │ (stream: true ou false)                   │
    │                              ┌────────────────────────────┐
    │                              │ translate/ (Anthropic→OpenAI)│
    │                              └────────────────────────────┘
    │                                           │
    └─────────────────┬─────────────────────────┘
                      ↓ ChatCompletionRequest
┌──────────────────────────────────────┐
│   Axum HTTP Server (main.rs)         │
│   run_core() : coeur commun          │
└──────────────────────────────────────┘
    ↓ ChatCompletionRequest
┌──────────────────────────────────────┐
│ AlbertBackend (albert_client.rs)     │
│   - reqwest client / Bearer auth     │
│   - 120s timeout                     │
│   - sanitize_message (IDs raccourcis)│
│   - bridge_tool_to_user (ordre rôles)│
└──────────────────────────────────────┘
    ↓ envoi via retry/ (si RETRY_ENABLED=true)
┌──────────────────────────────────────┐
│ retry::execute_with_retry            │
│   - classify : RPM / RPD / TPD       │
│   - throttle : cooldown long         │
│   - backoff exponentiel 6 / 12 / 24s │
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
│ streaming.rs (endpoint OpenAI)       │         │ translate/ (OpenAI→Anthropic)│
│   - Conversion JSON → flux SSE       │         │ anthropic_streaming.rs       │
└──────────────────────────────────────┘         │   - SSE au format Anthropic  │
    ↓ JSON ou flux SSE OpenAI                     └────────────────────────────┘
Client CLI OpenAI                                     ↓ JSON ou flux SSE Anthropic
                                                  Claude Code
```

## Composants clés

- **`src/main.rs`** : Serveur Axum, routes des quatre endpoints et coeur commun `run_core()`
- **`src/config.rs`** : Configuration via variables d'environnement (dont `RETRY_ENABLED`)
- **`src/models/openai.rs`** : Structures de données compatibles OpenAI
- **`src/models/anthropic.rs`** : Structures du format Anthropic Messages (endpoint `/v1/messages`)
- **`src/translate/mod.rs`** : Traduction Anthropic <-> OpenAI (requête et réponse)
- **`src/anthropic_streaming.rs`** : Conversion d'une réponse en flux SSE au format Anthropic
- **`src/utils/xml_tool_call.rs`** : Parser XML custom (pas de dépendance externe)
- **`src/backend/albert_client.rs`** : Client HTTP vers l'API Albert (Bearer, `sanitize_message`, IDs raccourcis, `bridge_tool_to_user` pour l'ordre des rôles)
- **`src/backend/retry/`** : Résilience face aux 429 (opt-in via `RETRY_ENABLED`)
  - `mod.rs` : façade exposée à `albert_client`
  - `classify.rs` : classification des 429 (RPM, RPD, TPD) et calcul du backoff
  - `throttle.rs` : cooldown partagé pour les quotas longs (RPD/TPD)
  - `execute.rs` : boucle de retry avec backoff adaptatif
- **`src/interceptors/traits.rs`** : Trait `ResponseInterceptor` et pipeline
- **`src/interceptors/tool_call_fixer.rs`** : Intercepteur de correction XML → JSON
- **`src/streaming.rs`** : Conversion d'une réponse complète en flux SSE

## Modularité

Le pattern d'intercepteurs permet d'ajouter facilement de nouvelles transformations :

```rust
// Exemple : Ajouter un intercepteur de logging
struct LoggingInterceptor;

impl ResponseInterceptor for LoggingInterceptor {
    fn intercept(&self, response: &mut ChatCompletionResponse) -> Result<()> {
        println!("Réponse: {:?}", response);
        Ok(())
    }
}

// Dans main.rs
let pipeline = InterceptorPipeline::new()
    .add(ToolCallFixerInterceptor::new())
    .add(LoggingInterceptor);
```
