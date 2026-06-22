# LLM Proxy - Correcteur de Tool Calls

Proxy local HTTP modulaire en Rust pour corriger les réponses mal formées de tool calling de l'API Albert (Étalab). Le proxy porte la clé d'API Étalab pour ses clients.

## Téléchargements
Sur https://llm.iut-rodez.fr/llm-proxy/downloads

## ⚙️ Configuration du proxy

Créez un fichier `.env` dans le répertoire du binaire téléchargé. Un fichier `.env.example` est fourni comme template.

```bash
# Requis
ALBERT_API_KEY=votre_clé_api_ici

# Optionnel (valeurs par défaut)
PROXY_HOST=127.0.0.1
PROXY_PORT=8080
ALBERT_API_URL=https://albert.api.etalab.gouv.fr/v1

# Résilience face aux 429 (rate-limit) : retry avec backoff
# adaptatif et cooldown sur les quotas longs (RPD/TPD).
# Défaut si absent : false (une seule tentative, erreur remontée au client).
RETRY_ENABLED=false

# Proxy sortant (réseau filtré).
# Laisser vide pour une connexion directe vers l'API Albert.
# Si le proxy demande une authentification, renseigner aussi
# UPSTREAM_PROXY_USER et UPSTREAM_PROXY_PASSWORD.
UPSTREAM_PROXY=
UPSTREAM_PROXY_USER=
UPSTREAM_PROXY_PASSWORD=
```

Derrière un proxy, indiquez son URL dans `UPSTREAM_PROXY` (par exemple `http://proxy.mon-etab.fr:3128`). Tout le trafic sortant du proxy vers l'API Albert passe alors par lui. Si l'accès au proxy est protégé par un identifiant, ajoutez `UPSTREAM_PROXY_USER` et `UPSTREAM_PROXY_PASSWORD` ; sinon, laissez ces deux lignes vides.
## ⚙️ Configuration des clients

### Mistral Vibe CLI
fichier .vibe/config.toml : 
```toml
[[providers]]
name = "ProxyLLM"
api_base = "http://127.0.0.1:8080/v1"
api_style = "openai"
backend = "generic"

[[models]]
name = "openweight-code"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0
```
Puis choisir le modèle `openweight-code` dans la liste des modèles disponibles avec la commande `/model` dans Vibe.

### OpenCode CLI
Dans le fichier .config/opencode/opencode.json, dans l'objet "provider", ajouter les lignes suivantes :
```json
"ProxyLLM": {
  "npm": "@ai-sdk/openai-compatible",
  "name": "ProxyLLM Etalab",
  "options": {
    "baseURL": "http://127.0.0.1:8080/v1",
    "apiKey": ""
  },
  "models": {
    "openweight-code": {
      "name": "openweight-code",
      "contextWindow": 320000
    }
  }
}
},
"model": "Etalab/openweight-code",
"tools": {
  "webSearch": true,
  "webFetch":  true
},
```
Puis choisir le modèle `openweight-code` du fournisseur `ProxyLLM Etalab` dans la liste des modèles disponibles avec la commande `/model` dans OpenCode.

### QwenCode CLI
Dans le fichier .qwen/settings.json, ajouter le `"modelProvider"` dans l'objet principal :
```json
"modelProviders": {
   "openai": [
     {
       "id": "openweight-code",
       "name": "openweight-code",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 128000
       }
     }
   ]
 }
```
Puis choisir le modèle `openweight-code` dans la liste des modèles disponibles avec la commande `/model` dans QwenCode.

### Codex CLI
Ne fonctionne pas avec Codex CLI depuis que le client utilise la nouvelle API /responses d'OpenAI à la place de l'ancienne API /chat/completions.

## Usage
Sur votre machine, dans le répertoire où vous avez téléchargé le binaire, lancez le proxy avec la commande suivante :
```bash
llm-proxy
```
et utilisez votre client CLI configuré pour utiliser le proxy local.   

Vous pouvez tester les tools en demandant à Openweight-code :   
`Écris le mot "toto" dans un fichier toto.txt à créer dans ce répertoire avec les tools`   
Normalement, le CLI devrait traiter correctement le tool call émis par le LLM.  


## 📋 Le problème initial

L'API Albert d'Étalab (modèle `openweight-code`) se veut compatible OpenAI mais peut parfois renvoyer des tool calls dans un format XML non standard au lieu du JSON attendu :

**❌ Réponse Albert (incorrecte) :**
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

**✅ Format OpenAI attendu :**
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
          "arguments": "{\"filename\":\"toto.txt\",\"content\":\"toto\"}"
        }
      }]
    },
    "finish_reason": "tool_calls"
  }]
}
```

Ce proxy corrige automatiquement ce problème, rendant les outils Albert compatibles avec la plupart des CLI OpenAI (compatibilité API /chat/completions)

## 🎯 Solution

Architecture modulaire en 3 couches :
1. **Serveur HTTP Axum** : Reçoit les requêtes des clients CLI
2. **Pipeline d'intercepteurs** : Transforme les réponses (pattern trait-based)
3. **Backend reqwest** : Communique avec l'API Albert

Le proxy détecte le XML, le parse, génère des IDs uniques et reconstruit une structure JSON conforme. En général les clients demandent une réponse streamée (SSE), mais le proxy force `stream: false` pour obtenir une réponse complète du LLM, afin de modifier la réponse, avant de la convertir à nouveau en SSE : l'échange est streamé comme attendu entre le client et le proxy, mais en un seul chunk entre le proxy et LLM.

## 🚀 Installation

### Prérequis
- Rust 1.70+ (`rustup` recommandé)
- Une clé API Albert (Étalab)

### Compilation
```bash
git clone <votre-repo>
cd llm-proxy
cargo build --release
```
## 🏃 Utilisation
### Configuration
Placez un fichier `.env` dans le répertoire du binaire téléchargé. Un fichier `.env.example` est fourni comme template.

### Démarrer le proxy

```bash
cargo run --release
```

Le proxy écoute par défaut sur `http://127.0.0.1:8080`.

### Tester avec curl

#### Test 1 : Correction d'une réponse mal formée (openweight-code)
```bash
./test_proxy.sh
```

Ce script teste la transformation XML → JSON avec le modèle `openweight-code`.

#### Test 2 : Passthrough d'une réponse bien formée (openweight-large)
```bash
./test_proxy_wellformed.sh
```

Ce script vérifie que le proxy ne modifie pas les réponses déjà correctes du modèle `openweight-large`.

#### Exemple avec une requête curl manuelle
```bash
curl -X POST http://127.0.0.1:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-code",
    "messages": [
      {
        "role": "user",
        "content": "écris '\''hello'\'' dans hello.txt en utilisant les tools"
      }
    ],
    "tools": [{
      "type": "function",
      "function": {
        "name": "write_file",
        "description": "Crée un fichier",
        "parameters": {
          "type": "object",
          "properties": {
            "filename": {"type": "string"},
            "content": {"type": "string"}
          },
          "required": ["filename", "content"]
        }
      }
    }],
    "tool_choice": "auto"
  }'
```

## 🧪 Tests

### Tests unitaires
```bash
cargo test
```

Couvre :
- Sérialisation/désérialisation des structures OpenAI
- Parsing XML des tool calls
- Pipeline d'intercepteurs
- Logique de transformation

### Tests d'intégration end-to-end
```bash
# Terminal 1 : Démarrer le proxy
cargo run

# Terminal 2 : Lancer les tests
./test_proxy.sh              # Test correction XML → JSON
./test_proxy_wellformed.sh   # Test passthrough réponse correcte
```

## 📐 Architecture

```
Client CLI
    ↓ POST /v1/chat/completions (stream: true ou false)
┌──────────────────────────────────────┐
│   Axum HTTP Server (main.rs)         │
└──────────────────────────────────────┘
    ↓ ChatCompletionRequest
┌──────────────────────────────────────┐
│ AlbertBackend (albert_client.rs)     │
│   - reqwest client / Bearer auth     │
│   - 120s timeout                     │
│   - sanitize_message (IDs raccourcis)│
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
┌──────────────────────────────────────┐
│ streaming.rs (si stream: true)       │
│   - Conversion JSON → flux SSE       │
└──────────────────────────────────────┘
    ↓ JSON ou flux SSE
Client CLI
```

### Composants clés

- **`src/main.rs`** : Serveur Axum et orchestration
- **`src/config.rs`** : Configuration via variables d'environnement (dont `RETRY_ENABLED` et le proxy sortant `UPSTREAM_PROXY`)
- **`src/models/openai.rs`** : Structures de données compatibles OpenAI
- **`src/utils/xml_tool_call.rs`** : Parser XML custom (pas de dépendance externe)
- **`src/backend/albert_client.rs`** : Client HTTP vers l'API Albert (Bearer, `sanitize_message`, IDs raccourcis)
- **`src/backend/retry/`** : Résilience face aux 429 (opt-in via `RETRY_ENABLED`)
  - `mod.rs` : façade exposée à `albert_client`
  - `classify.rs` : classification des 429 (RPM, RPD, TPD) et calcul du backoff
  - `throttle.rs` : cooldown partagé pour les quotas longs (RPD/TPD)
  - `execute.rs` : boucle de retry avec backoff adaptatif
- **`src/interceptors/traits.rs`** : Trait `ResponseInterceptor` et pipeline
- **`src/interceptors/tool_call_fixer.rs`** : Intercepteur de correction XML → JSON
- **`src/streaming.rs`** : Conversion d'une réponse complète en flux SSE

## 🔧 Modularité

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

## 📝 Limitations connues

- **HTTP uniquement** : Pas de HTTPS entre le CLI et le proxy (usage local)
- **API Albert uniquement** : Conçu spécifiquement pour l'API Étalab

## 📚 Notes techniques

### Support du streaming SSE

Le proxy convertit les réponses complètes en format SSE (Server-Sent Events) pour les clients qui demandent `stream: true`. La conversion est effectuée après l'application du pipeline d'intercepteurs, garantissant que les tool calls corrigés sont correctement streamés au format OpenAI.

**Processus de streaming :**
1. Le client envoie une requête avec `stream: true`
2. Le proxy force `stream: false` vers le backend pour obtenir une réponse complète
3. Les intercepteurs corrigent la réponse (conversion XML → JSON)
4. La réponse corrigée est convertie en flux SSE
5. Le flux est envoyé au client avec les headers appropriés

### Formats de tool calls XML supportés

Le proxy détecte et corrige automatiquement deux formats de tool calls XML :

#### Format 1 : Avec wrapper `<tool_call>`

Certains modèles encapsulent la fonction dans une balise `<tool_call>` :

```xml
<tool_call>
<function=write_file>
<parameter=filename>toto.txt</parameter>
<parameter=content>Hello World</parameter>
</function>
</tool_call>
```

#### Format 2 : Sans wrapper (OpenCode)

D'autres modèles (notamment OpenCode) omettent la balise wrapper et commencent directement par `<function=...>` :

```xml
<function=write>
<parameter=content>toto</parameter>
<parameter=filePath>/home/user/toto.txt</parameter>
</function>
```

**Détection automatique :** Le parseur détecte automatiquement le format utilisé et applique l'extraction appropriée :
- Si `<tool_call>` est présent → extraction par blocs `<tool_call>...</tool_call>`
- Sinon, si `<function=` est présent → extraction directe des blocs `<function=...></function>`

**Conversion en format OpenAI :**
Les deux formats sont convertis en structure JSON OpenAI standard :

```json
{
  "id": "call_xxxxxxxx",
  "type": "function",
  "function": {
    "name": "write_file",
    "arguments": "{\"filename\":\"toto.txt\",\"content\":\"Hello World\"}"
  }
}
```

Le proxy génère automatiquement des ID uniques au format `call_` suivi de 24 caractères hexadécimaux, conforme au format OpenAI.

## 🤝 Contribution

Le projet suit une approche incrémentale testée à chaque étape. Voir `PLAN.md` pour l'architecture détaillée et les décisions techniques.

## 📄 Licence

À définir

## 🙏 Remerciements

- API Albert (Étalab) pour l'accès aux modèles open-weight français
- Communauté Rust pour les excellentes librairies (Axum, Tokio, Reqwest)
