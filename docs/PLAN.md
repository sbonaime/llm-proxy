# Plan général

Ce fichier contient l'objectif du projet et le plan de travail réalisé ou à venir.
Il est modifié à chaque étape du projet.

## Objectif

Ce projet vise à implémenter un proxy entre un client CLI et un serveur LLM.
Initialement, l'objectif est que le proxy corrige à la volée les erreurs de syntaxe dans les réponses retournées par le serveur LLM sur le tool calling.

En effet, certaines versions OSS de LLM ou certaines API exposant ces LLM peuvent renvoyer des réponses malformées au sens de la compatibilité OpenAI.
Par exemple, les appels de fonctions peuvent se trouver dans le corps du message de réponse encadrés dans du XML au lieu d'être dans un objet JSON hors du message.

Réflexion initiale sur la façon d'aborder l'architecture avec abstraction de Provider à base de Traits :
https://gemini.google.com/share/eb2bb4076bc5


## Description technique de la problématique initiale

### Contexte
L'API Albert d'Etalab (https://ia.numerique.gouv.fr/outils-ia/albert-api/) expose ses modèles au format OpenAI sur `/v1/chat/completions`. Les modèles à poids ouverts qu'elle sert, comme `openweight-code`, écrivent leurs appels d'outil dans le texte au lieu du champ `tool_calls`.

### Le problème
Lorsqu'un client CLI envoie une requête avec des `tools` définis, le modèle génère bien un appel de fonction, mais dans le corps du message :

**Format reçu :**
```json
{
  "choices": [{
    "message": {
      "role": "assistant",
      "content": "<tool_call>\n<function=write_file>\n<parameter=filename>\ntoto.txt\n</parameter>\n<parameter=content>\ntoto\n</parameter>\n</function>\n</tool_call>",
      "tool_calls": []
    },
    "finish_reason": "stop"
  }]
}
```

**Format attendu par le client, selon OpenAI :**
```json
{
  "choices": [{
    "message": {
      "role": "assistant",
      "content": null,
      "tool_calls": [{
        "id": "call_xxx",
        "type": "function",
        "function": {
          "name": "write_file",
          "arguments": "{\"filename\": \"toto.txt\", \"content\": \"toto\"}"
        }
      }]
    },
    "finish_reason": "tool_calls"
  }]
}
```

### Problèmes identifiés
1. **L'appel de fonction est encodé en XML dans `content`** au lieu d'être structuré en JSON dans `tool_calls`
2. **Le tableau `tool_calls` est vide** alors qu'il devrait contenir les appels de fonctions
3. **Le `finish_reason` est "stop"** au lieu de "tool_calls"
4. Les clients CLI standards (Gemini CLI, QwenCode CLI, etc.) ignorent cette réponse car ils cherchent les tool calls dans la structure JSON, pas dans le texte

### Objectif du proxy
Intercepter les réponses de l'API Albert, détecter les tool calls encodés en XML dans le `content`, les parser et les transformer en structure JSON conforme au standard OpenAI avant de les renvoyer au client CLI.

## Approche d'implémentation

### Architecture modulaire en trois couches

#### 1. Couche HTTP (Axum)
Serveur HTTP simple écoutant sur `localhost:8080` qui :
- Reçoit les requêtes POST du CLI sur `/v1/chat/completions`
- Passe la requête au pipeline d'intercepteurs
- Retourne la réponse transformée au CLI

#### 2. Couche de transformation (pipeline d'intercepteurs)
Pipeline modulaire utilisant le patron **intercepteur à base de traits** :
- Chaque intercepteur implémente un trait `ResponseInterceptor`
- Les intercepteurs s'appliquent séquentiellement sur la réponse
- Facilement extensible pour ajouter d'autres transformations

**Intercepteur initial** : `ToolCallFixerInterceptor`
- Détecte le XML dans `message.content`
- Parse la structure XML des tool calls
- Transforme en structure JSON OpenAI conforme
- Place le résultat dans `message.tool_calls`
- Vide `content` et change `finish_reason` en "tool_calls"

#### 3. Couche backend
Client HTTP qui :
- Transmet la requête originale vers l'API Albert
- Récupère la réponse brute
- La passe au pipeline d'intercepteurs

### Structure du projet

L'arborescence ci-dessous est celle du code au 30 juillet 2026. Chaque module
qui dépassait les deux cents lignes de code a été découpé en sous-modules, et
les tests vivent auprès de ce qu'ils vérifient, dans un module `tests` ou un
répertoire `tests/` omis ici pour la lisibilité.

```
src/
├── backend/                      # appels sortants : Albert, passthrough Anthropic, résilience 429
│   ├── albert_client/
│   │   ├── context_log.rs
│   │   ├── fenetres_contexte.rs
│   │   ├── message_sanitize.rs
│   │   ├── mod.rs
│   │   └── preparation.rs
│   ├── retry/
│   │   ├── classify/
│   │   │   └── mod.rs
│   │   ├── execute/
│   │   │   ├── mod.rs
│   │   │   └── refus.rs
│   │   ├── throttle/
│   │   │   └── mod.rs
│   │   └── mod.rs
│   ├── anthropic_client.rs
│   └── mod.rs
├── http/                         # routeur Axum, état partagé, cœur commun et endpoints
│   ├── anthropic.rs
│   ├── count_tokens.rs
│   ├── mod.rs
│   ├── models.rs
│   └── openai.rs
├── interceptors/                 # pipeline de correction des réponses
│   ├── tool_call_fixer/
│   │   ├── backtick.rs
│   │   └── mod.rs
│   ├── tool_call_sanitizer/
│   │   └── mod.rs
│   ├── mod.rs
│   ├── tool_call_args_repair.rs
│   └── traits.rs
├── models/                       # structures des deux protocoles
│   ├── anthropic.rs
│   ├── mod.rs
│   └── openai.rs
├── telemetry/                    # journaux console et export OTLP
│   ├── champs_console.rs
│   ├── format_console.rs
│   └── mod.rs
├── translate/                    # traduction Anthropic vers et depuis OpenAI
│   ├── extraction.rs
│   ├── mod.rs
│   ├── vers_anthropic.rs
│   └── vers_openai.rs
├── utils/                        # parseurs de tool calls, réparation JSON, helpers
│   ├── xml_tool_call/
│   │   ├── interne.rs
│   │   └── mod.rs
│   ├── bracket_tool_call.rs
│   ├── json_repair.rs
│   └── mod.rs
├── config.rs                     # variables d'environnement
├── main.rs                       # amorçage : télémétrie, config, backends, serveur, arrêt gracieux
└── streaming/
    ├── anthropic.rs              # réponse complète vers flux SSE Anthropic
    └── openai.rs                 # réponse complète vers flux SSE OpenAI
```

### Patron intercepteur

```rust
#[async_trait]
pub trait ResponseInterceptor: Send + Sync {
    async fn intercept(&self, response: &mut ChatCompletionResponse) -> Result<(), Error>;
}

pub struct InterceptorPipeline {
    interceptors: Vec<Box<dyn ResponseInterceptor>>,
}
```

## Plan de travail

### Étape 1 : Structures de données et configuration ✅
**Objectif** : Définir les types Rust pour l'API OpenAI et la configuration

- [x] Créer `src/models/openai.rs` avec les structures :
  - `ChatCompletionRequest`
  - `ChatCompletionResponse`
  - `Message`, `ToolCall`, `Function`
  - Tous les types avec `serde` pour sérialisation/désérialisation
- [x] Créer `src/config.rs` :
  - Structure `Config` avec URL backend et clé API
  - Chargement depuis variables d'environnement
- [x] **Test** : Vérifier que les structures désérialisent correctement un exemple de réponse Albert

### Étape 2 : Parser XML pour tool calls ✅
**Objectif** : Créer un parser pour extraire les tool calls du format XML

- [x] Créer `src/utils/xml_tool_call.rs` :
  - Fonction `contains_xml_tool_calls()` pour détecter la présence de XML
  - Fonction `parse_xml_tool_calls()` pour extraire les tool calls
  - Structure `ParsedToolCall` avec nom de fonction et paramètres
  - Fonction `parameters_to_json()` pour convertir en JSON
- [x] **Test** : Parser différents formats XML (simple, multiple, avec texte autour)

### Étape 3 : Client backend HTTP ✅
**Objectif** : Envoyer des requêtes à l'API Albert et récupérer les réponses brutes

- [x] Créer `src/backend/albert_client.rs` :
  - Structure `AlbertBackend` avec client `reqwest`
  - Méthode `send_request()` qui transmet la requête
  - Gestion des headers (Authorization Bearer)
  - Gestion des erreurs HTTP
  - Timeout de 120 secondes
  - Logging avec tracing
- [x] **Test** : Test unitaire de création + test d'intégration (ignoré par défaut)

### Étape 4 : Trait et Pipeline d'interception ✅
**Objectif** : Créer l'infrastructure pour appliquer des transformations

- [x] Créer `src/interceptors/traits.rs` :
  - Définir trait `ResponseInterceptor` avec méthode `intercept()`
  - Structure `InterceptorPipeline` pour chaîner les intercepteurs
  - Méthode `apply()` qui applique tous les intercepteurs séquentiellement
  - Patron builder pour ajouter des intercepteurs
- [x] **Test** : Intercepteurs factices (PrefixInterceptor, FinishReasonInterceptor) pour valider le pipeline

### Étape 5 : Intercepteur de correction des tool calls ✅
**Objectif** : Transformer les réponses XML en format JSON OpenAI

- [x] Créer `src/interceptors/tool_call_fixer.rs` :
  - Structure `ToolCallFixerInterceptor`
  - Implémenter `ResponseInterceptor`
  - Logique :
    1. Pour chaque `choice.message` avec `content` non vide
    2. Tenter de parser le XML avec `parse_xml_tool_calls()`
    3. Si tool calls trouvés :
       - Créer les structures `ToolCall` conformes OpenAI
       - Générer des identifiants uniques (par exemple `call_xxx`)
       - Injecter dans `message.tool_calls`
       - Vider `message.content`
       - Changer `choice.finish_reason` en "tool_calls"
- [x] **Test** : Appliquer l'intercepteur sur une réponse à appel d'outil textuel et vérifier :
  - `tool_calls` est correctement rempli
  - `content` est vide
  - `finish_reason` est "tool_calls"
  - Réponses normales non modifiées
  - Multiple tool calls supportés

### Étape 6 : Serveur HTTP Axum ✅
**Objectif** : Créer le proxy HTTP qui reçoit et transmet les requêtes

- [x] Créer `src/main.rs` :
  - Mise en place du serveur Axum sur `localhost:8080`
  - Route POST `/v1/chat/completions`
  - Handler qui :
    1. Reçoit la requête du CLI
    2. L'envoie au backend Albert
    3. Applique le pipeline d'intercepteurs sur la réponse
    4. Retourne la réponse transformée
  - Gestion des erreurs et logging
- [x] Créer `test_proxy.sh` : script de test avec vérifications automatiques
- [x] Créer `test_proxy_wellformed.sh` : test pour réponses déjà bien formées
- [x] **Test** :
  ```bash
  # Terminal 1
  cargo run

  # Terminal 2
  ./test_proxy.sh
  ```

### Étape 7 : Tests d'intégration end-to-end ✅
**Objectif** : Valider le comportement complet du proxy

- [x] Tests unitaires dans chaque module (models, utils, interceptors, backend)
- [x] Créer `test_proxy.sh` : test avec appel d'outil écrit dans le texte (openweight-code)
- [x] Créer `test_proxy_wellformed.sh` : test avec réponse bien formée (openweight-large)
- [x] Vérifications automatiques : tool_calls, finish_reason, content, absence de XML
- [x] **Test** : `cargo test` + scripts bash → tous les tests passent ✅

### Étape 8 : Documentation et finalisation ✅
**Objectif** : Documenter l'utilisation et déployer

- [x] Compléter `README.md` avec :
  - Description du problème et solution
  - Installation (`cargo build --release`)
  - Configuration (variables d'environnement, fichier .env)
  - Utilisation (comment pointer un CLI vers le proxy)
  - Exemples de requêtes curl
  - Architecture et diagramme
  - Tests unitaires et end-to-end
- [x] Logging avec `tracing` (déjà implémenté dans tout le code)
- [x] Exemples de configuration pour les CLI
- [x] **Test** : Documentation complète et validée ✅

---

## Phase 2 : Support du streaming

### Problématique identifiée

Lors des tests avec QwenCLI, une incompatibilité majeure a été découverte :

**Symptôme** :
- QwenCLI envoie `"stream": true` dans la requête
- Le CLI s'attend à recevoir une réponse SSE (Server-Sent Events)
- Le proxy retourne du JSON complet
- Erreur côté CLI : `[API Error: Model stream ended without a finish reason.]`

**Tentative de workaround** :
- Forcer `"stream": false` dans la configuration du CLI → ignoré par QwenCLI
- Forcer `"stream": false` dans la requête vers Albert → ne résout pas le problème côté client

**Analyse de la contrainte technique** :

La correction XML → JSON **nécessite d'avoir le message complet** :
```
❌ Impossible de parser du XML fragmenté en streaming :
   Chunk 1: "<tool_call>\n<fun"
   Chunk 2: "ction=write_file>\n<pa"
   Chunk 3: "rameter=filename>toto.txt"
   → On ne peut pas détecter/parser tant qu'on n'a pas reçu </tool_call>
```

**Décision architecturale** :

✅ **Architecture hybride** : Non-streaming vers Albert, streaming simulé vers le client

```
┌─────────┐  stream: true   ┌───────────┐  stream: false  ┌────────────┐
│   CLI   │ ──────SSE────> │   Proxy   │ ────JSON────>  │   Albert   │
└─────────┘                 └───────────┘                 └────────────┘
                                  │
                                  │ 1. Reçoit JSON complet
                                  │ 2. Applique les intercepteurs
                                  │    (correction XML → JSON)
                                  │ 3. Convertit en SSE
                                  ↓
                            Réponse SSE simulée
```

**Justification de cette approche** :

1. **Nécessité technique** : La transformation XML → JSON est impossible en streaming
2. **Transparence pour le client** : Le CLI ne voit aucune différence avec une vraie API
3. **Simplicité** : Albert ne supporte peut-être pas bien le streaming de tool calls de toute façon
4. **Performance** : Pour des réponses de tool calling (courtes), la latence est négligeable
5. **Extensibilité** : On garde la possibilité d'ajouter du vrai streaming plus tard si nécessaire

### Architecture de la solution streaming

#### 1. Détection du mode streaming

Dans le handler principal (`chat_completions_handler`) :
```rust
if request.stream.unwrap_or(false) {
    // Mode streaming : réponse SSE
    return handle_streaming_request(request, state).await;
} else {
    // Mode non-streaming : réponse JSON (comportement actuel)
    return handle_non_streaming_request(request, state).await;
}
```

#### 2. Flux de données en mode streaming

```
CLI Request → Proxy → Albert (stream: false)
                ↓
         JSON complet reçu
                ↓
      Pipeline d'intercepteurs
      (correction XML → JSON)
                ↓
         Conversion en SSE
                ↓
           CLI Response
```

#### 3. Format SSE à générer

Une réponse SSE OpenAI-compatible contient :

**Premier chunk** (contenu de la réponse) :
```
data: {"id":"chatcmpl-xxx","object":"chat.completion.chunk","created":1234567890,"model":"openweight-code","choices":[{"index":0,"delta":{"role":"assistant","content":null,"tool_calls":[{"index":0,"id":"call_xxx","type":"function","function":{"name":"write_file","arguments":"{\"filename\":\"toto.txt\",\"content\":\"toto\"}"}}]},"finish_reason":"tool_calls"}]}

```

**Chunk final** :
```
data: [DONE]

```

#### 4. Implémentation

**Modules à créer/modifier** :

1. **`src/streaming/mod.rs`** : Module pour gestion SSE
   - `convert_to_sse()` : Convertit `ChatCompletionResponse` en format SSE
   - `build_completion_chunk()` : Construit un objet `chat.completion.chunk`
   - Génère les lignes `data: {...}\n\n` et `data: [DONE]\n\n`

2. **`src/models/openai.rs`** : Ajouter structures SSE
   - `ChatCompletionChunk` : Structure pour `object: "chat.completion.chunk"`
   - `ChunkChoice` : Choice avec `delta` au lieu de `message`
   - `Delta` : Contient `role`, `content`, `tool_calls`

3. **`src/main.rs`** : Découpage du handler
   - `handle_non_streaming_request()` : Comportement actuel
   - `handle_streaming_request()` : Nouvelle logique SSE
   - Détection automatique du mode via `request.stream`

**Headers HTTP pour SSE** :
```rust
Content-Type: text/event-stream
Cache-Control: no-cache
Connection: keep-alive
X-Accel-Buffering: no  // Pour nginx si déployé derrière
```

### Plan de travail Phase 2

> **État : réalisé.** Le streaming SSE est en production. L'implémentation finale
> diffère du plan détaillé ci-dessous, écrit avant l'ajout du module `src/http/` :
> la conversion vit dans un fichier unique `src/streaming/openai.rs` (fonction
> `convert_to_sse`, sans `streaming/mod.rs` ni `chunk_builder.rs`) et le handler
> streaming se trouve dans `src/http/` plutôt que dans `src/main.rs`. Les étapes 9
> à 12 sont donc réalisées ; l'étape 13 (documentation) est traitée avec la mise à
> jour de la documentation.

#### Étape 9 : Structures SSE ✅
**Objectif** : Définir les types Rust pour le format SSE

- [x] Ajouter dans `src/models/openai.rs` :
  - `ChatCompletionChunk` avec `object: "chat.completion.chunk"`
  - `ChunkChoice` avec `delta: Delta` et `finish_reason`
  - `Delta` avec `role`, `content`, `tool_calls` optionnels
  - `ToolCallDelta` pour représenter un tool call dans un delta
- [x] Ajouter tests de sérialisation
- [x] **Test** : Vérifier qu'un `ChatCompletionChunk` se sérialise correctement

#### Étape 10 : Module de conversion SSE ✅
**Objectif** : Transformer une réponse JSON complète en format SSE

- [x] Créer `src/streaming/mod.rs` :
  - `pub fn convert_to_sse(response: ChatCompletionResponse) -> Result<String>`
  - Logique :
    1. Changer `object` de "chat.completion" en "chat.completion.chunk"
    2. Pour chaque choice, transformer `message` en `delta`
    3. Générer ligne `data: {...}\n\n`
    4. Ajouter ligne `data: [DONE]\n\n` à la fin
- [x] Créer `src/streaming/chunk_builder.rs` :
  - Fonction `response_to_chunk()` : Conversion des structures
  - Préserver tous les champs : id, created, model, usage
- [x] Tests unitaires avec fixtures
- [x] **Test** :
  ```rust
  let json_response = ChatCompletionResponse { ... };
  let sse = convert_to_sse(json_response)?;
  assert!(sse.starts_with("data: "));
  assert!(sse.ends_with("data: [DONE]\n\n"));
  ```

#### Étape 11 : Handler streaming ✅
**Objectif** : Gérer les requêtes avec `stream: true`

- [x] Modifier `src/main.rs` :
  - Détecter `request.stream` dans le handler
  - Créer `handle_streaming_request()` :
    1. Forcer `stream: false` vers Albert (déjà fait)
    2. Recevoir réponse JSON complète
    3. Appliquer pipeline d'intercepteurs
    4. Convertir en SSE avec `convert_to_sse()`
    5. Retourner avec headers SSE appropriés
  - Extraire le code actuel dans `handle_non_streaming_request()`
- [x] Configurer headers SSE :
  ```rust
  use axum::response::{Response, IntoResponse};
  use http::header;

  Response::builder()
      .header(header::CONTENT_TYPE, "text/event-stream")
      .header(header::CACHE_CONTROL, "no-cache")
      .header(header::CONNECTION, "keep-alive")
      .body(sse_body)?
  ```
- [x] **Test** : Le serveur compile et démarre

#### Étape 12 : Tests end-to-end streaming ✅
**Objectif** : Valider le comportement avec QwenCLI

- [x] Créer `scripts-test/test_proxy_streaming.sh` :
  - Envoyer requête avec `"stream": true`
  - Parser la réponse SSE (lignes `data:`)
  - Vérifier présence de `data: [DONE]`
  - Vérifier structure du chunk avec tool_calls
- [x] Tester avec QwenCLI réel pointant vers le proxy
- [x] Vérifier logs du proxy :
  - "Mode streaming détecté"
  - "Réponse convertie en SSE"
  - Pas d'erreurs de désérialisation
- [x] **Test** :
  ```bash
  # Terminal 1
  cargo run

  # Terminal 2
  ./scripts-test/test_proxy_streaming.sh  # Test curl

  # Terminal 3
  # Tester avec QwenCLI configuré pour utiliser le proxy
  ```

#### Étape 13 : Documentation Phase 2 ✅
**Objectif** : Documenter le support du streaming

- [x] Mettre à jour `README.md` :
  - Section "Architecture hybride"
  - Expliquer pourquoi non-streaming vers Albert
  - Documenter le format SSE généré
  - Ajouter exemple de réponse SSE
- [x] Mettre à jour `PLAN.md` :
  - Marquer Phase 2 comme terminée
  - Documenter les choix d'architecture
- [x] Logging explicite :
  - "📡 Mode streaming activé"
  - "🔄 Conversion JSON → SSE"
  - "✅ Réponse SSE envoyée"
- [x] **Test** : Documentation claire et complète

### Considérations techniques

**Points d'attention** :

1. **Gestion des erreurs en SSE** : Si la transformation échoue, envoyer un chunk d'erreur :
   ```
   data: {"error": {"message": "...", "type": "...", "code": "..."}}

   data: [DONE]

   ```

2. **Performances** : La conversion JSON → SSE est quasi instantanée (quelques microsecondes)

3. **Compatibilité** : Le format SSE généré doit être strictement compatible OpenAI

4. **Tests** : Valider avec plusieurs CLI si possible (QwenCLI, Aider, Continue, etc.)

5. **Limitations connues** :
   - Pas de vrai streaming token par token (pas nécessaire pour tool calling)
   - Si Albert supporte mal les tool calls en streaming, cette approche est optimale

**Résultat attendu** :

✅ Un CLI envoyant `stream: true` reçoit une réponse SSE valide
✅ La correction XML → JSON fonctionne toujours
✅ Aucun changement de configuration nécessaire côté CLI
✅ Le proxy reste simple et maintenable

## Phase 3 : Fiabilisation et durcissement

Chantier mené après la Phase 2 (détail dans le CHANGELOG).

### Réalisé ✅

- **Propagation des statuts HTTP** : un 429 ou un 5xx d'Albert (ou du passthrough
  Anthropic) est relayé au client avec son vrai statut et l'en-tête `Retry-After`,
  au lieu d'un 500 opaque. Nouveau type `StatusHint` (`src/backend/mod.rs`) relu
  par `AppError` (`src/http/mod.rs`).
- **Timeouts** : délai de grâce à l'arrêt (10 s, `GRACE_SHUTDOWN_SECS`), timeout de
  lecture du corps des requêtes (60 s, protection slow loris), timeout Albert en
  constante nommée (`ALBERT_TIMEOUT_SECS`, 120 s).
- **Pertes silencieuses corrigées** : flag `is_error` des tool_result propagé,
  avertissement quand `usage` est absent, tiret autorisé dans les noms d'outils
  `[TOOL_CALLS]`, plus de chunk SSE vide en contenu `Parts`, normalisation des URL
  Albert (`joindre_url`).
- **Outillage** : `build.rs` surveille `.git/logs/HEAD` (SHA de bannière à jour),
  `services/service_linux.sh` source `~/.cargo/env` pour l'exécution non interactive.
- **Conformité** : typographie ASCII et accentuation française du code.
