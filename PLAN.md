# Plan général

Ce fichier contient l'objectif du projet et le plan de travail réalisé ou à venir.  
Il est modifié à chaque étape du projet.

## Objectif

Ce projet vise à implémenter un proxy entre un client CLI et un serveur LLM.  
Initialement, l'objectif est que le proxy corrige à la volée les erreurs de syntaxe dans les réponses retournées par le serveur LLM sur le tool calling.    

En effet, certaines versions OSS de LLMs ou certaines APIs exposant ces LLMs peuvent renvoyer des réponses malformées au sens de la compatibilité OpenAI.  
Par exemple, les appels de fonctions peuvent se trouver dans le corps du message de réponse encadrés dans du XML au lieu d'être dans un objet JSON hors du message.  

Réflexion initiale sur la façon d'aborder l'architecture avec abstraction de Provider à base de Traits : 
https://gemini.google.com/share/eb2bb4076bc5


## Description technique de la problématique initiale

### Contexte
L'API Albert d'Étalab (https://albert.api.etalab.gouv.fr) se veut compatible avec l'API OpenAI pour le endpoint `/v1/chat/completions`. Cependant, certains modèles comme `openweight-code` retournent des réponses malformées lors de l'utilisation du tool calling (appels de fonctions).

### Le problème
Lorsqu'un client CLI envoie une requête avec des `tools` définis, le modèle génère bien un appel de fonction, mais dans un format incorrect :

**Format retourné (incorrect) :**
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

**Format attendu (correct selon OpenAI) :**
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

### Architecture modulaire en 3 couches

#### 1. Layer HTTP (Axum)
Serveur HTTP simple écoutant sur `localhost:8080` qui :
- Reçoit les requêtes POST du CLI sur `/v1/chat/completions`
- Passe la requête au pipeline d'intercepteurs
- Retourne la réponse transformée au CLI

#### 2. Layer Transformation (Pipeline d'intercepteurs)
Pipeline modulaire utilisant le pattern **Trait Interceptor** :
- Chaque intercepteur implémente un trait `ResponseInterceptor`
- Les intercepteurs s'appliquent séquentiellement sur la réponse
- Facilement extensible pour ajouter d'autres transformations

**Intercepteur initial** : `ToolCallFixerInterceptor`
- Détecte le XML dans `message.content`
- Parse la structure XML des tool calls
- Transforme en structure JSON OpenAI conforme
- Place le résultat dans `message.tool_calls`
- Vide `content` et change `finish_reason` en "tool_calls"

#### 3. Layer Backend
Client HTTP qui :
- Transmet la requête originale vers l'API Albert
- Récupère la réponse brute
- La passe au pipeline d'intercepteurs

### Structure du projet

```
src/
├── main.rs                    # Point d'entrée, serveur Axum
├── config.rs                  # Configuration (URLs, API keys)
├── models/
│   ├── mod.rs
│   └── openai.rs             # Structures Request/Response OpenAI
├── interceptors/
│   ├── mod.rs
│   ├── response_interceptor.rs  # Trait + pipeline
│   └── tool_call_fixer.rs       # Correcteur XML -> JSON
├── parsers/
│   ├── mod.rs
│   └── xml_tool_call.rs      # Parser XML tool calls
└── backend.rs                # Client HTTP vers Albert

tests/
├── integration_test.rs       # Tests end-to-end
└── fixtures/
    └── albert_responses.json # Réponses exemples
```

### Pattern Interceptor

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
  - Méthode `send_request()` qui forward la requête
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
  - Pattern builder pour ajouter des intercepteurs
- [x] **Test** : Intercepteurs dummy (PrefixInterceptor, FinishReasonInterceptor) pour valider le pipeline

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
       - Générer des IDs uniques (ex: `call_xxx`)
       - Injecter dans `message.tool_calls`
       - Vider `message.content`
       - Changer `choice.finish_reason` en "tool_calls"
- [x] **Test** : Appliquer l'intercepteur sur une réponse Albert malformée et vérifier :
  - `tool_calls` est correctement rempli
  - `content` est vide
  - `finish_reason` est "tool_calls"
  - Réponses normales non modifiées
  - Multiple tool calls supportés

### Étape 6 : Serveur HTTP Axum ✅
**Objectif** : Créer le proxy HTTP qui reçoit et transmet les requêtes

- [x] Créer `src/main.rs` :
  - Setup serveur Axum sur `localhost:8080`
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
- [x] Créer `test_proxy.sh` : test avec réponse Albert malformée (openweight-code)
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
- [x] Exemples de configuration pour CLIs
- [x] **Test** : Documentation complète et validée ✅
