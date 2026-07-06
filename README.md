# LLM Proxy - Correcteur de Tool Calls

Proxy local HTTP modulaire en Rust pour corriger les réponses mal formées de tool calling de l'API Albert (Étalab). Le proxy porte la clé d'API Étalab pour ses clients.

Il expose deux endpoints :
- `/v1/chat/completions` : format **OpenAI**, pour les clients CLI compatibles OpenAI (Vibe, OpenCode, QwenCode...).
- `/v1/messages` : format **Anthropic**, pour **Claude Code** (traduit automatiquement vers/depuis le format OpenAI).

Dans les deux cas, la correction des tool calls mal formés d'Albert s'applique de la même façon.

## Fonctionnement

Le coeur du proxy et sa correction des tool calls est identique pour le protocole `OpenAI` et le protocole `Anthropic`. Cependant, l'endpoint de traduction `/v1/messages` convertit la requête Anthropic vers le format OpenAI puis inversement pour la réponse.

```mermaid
%%{init: {"theme": "base", "themeVariables": {
  "primaryColor": "#ffffff",
  "primaryTextColor": "#1a1a2e",
  "primaryBorderColor": "#0400f5",
  "lineColor": "#d06767",
  "textColor": "#1a1a2e",
  "clusterBkg": "#e1e1e1",
  "clusterBorder": "#0c4beb",
  "edgeLabelBackground": "#ffffff",
  "fontSize": "14px"
}}}%%
flowchart TD
    cli["Client CLI OpenAI<br/>(Vibe / OpenCode / QwenCode)"]
    claude["Client CLI Claude Code<br/>(format Anthropic)"]

    cli -- "&nbsp;POST /v1/chat/completions&nbsp;" --> coeur
    claude -- "&nbsp;POST /v1/messages&nbsp;" --> trad

    subgraph proxy["LLM PROXY"]
        trad["Traducteur<br/>Anthropic &lt;-&gt; OpenAI"]
        coeur["Coeur OpenAI<br/>Correction des tool calls"]
        trad --> coeur
    end

    coeur -- "&nbsp;POST /v1/chat/completions&nbsp;" --> albert["API Albert (Étalab)<br/>modèles openweight"]

    albert -. "&nbsp;réponse&nbsp;" .-> coeur
    coeur -. "&nbsp;réponse OpenAI&nbsp;" .-> cli
    coeur -. "&nbsp;réponse traduite&nbsp;" .-> trad
    trad -. "&nbsp;réponse Anthropic&nbsp;" .-> claude
```

## Téléchargements

Binaires Linux et Windows (avec sommes de contrôle SHA-256) sur la page des releases :
https://codeberg.org/jbousquie/llm-proxy/releases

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
```
## ⚙️ Configuration des clients

Les clients compatibles OpenAI (Vibe, OpenCode, QwenCode...) déclarent eux-mêmes les modèles qu'ils exposent : par défaut, ils n'en verront qu'un seul. Pour pouvoir basculer entre les modèles Albert avec la commande `/model`, déclarez les **quatre modèles de conversation** sous leurs alias courts :

| Alias | Modèle Albert | Usage | `contextWindow` |
|---|---|---|---|
| `openweight-large` | gpt-oss-120b | raisonnement | 131072 |
| `openweight-medium` | Mistral-Small-3.2-24B | généraliste, multimodal | 128000 |
| `openweight-small` | Ministral-3-8B | léger et rapide | 262144 |
| `openweight-code` | Qwen3-Coder-30B | code | 262144 |

L'exemple OpenCode ci-dessous déclare les quatre ; adaptez de la même façon pour Vibe et QwenCode. Claude Code, lui, découvre ces modèles automatiquement (voir la section Claude Code).

### Mistral Vibe CLI
fichier .vibe/config.toml : 
```toml
[[providers]]
name = "ProxyLLM"
api_base = "http://127.0.0.1:8080/v1"
api_style = "openai"
backend = "generic"

[[models]]
name = "openweight-large"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-medium"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-small"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0

[[models]]
name = "openweight-code"
provider = "ProxyLLM"
temperature = 0.2
input_price = 0.0
output_price = 0.0
```
Puis choisir le modèle voulu (`openweight-large`, `openweight-medium`, `openweight-small` ou `openweight-code`) avec la commande `/model` dans Vibe.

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
    "openweight-large": {
      "name": "openweight-large",
      "contextWindow": 131072
    },
    "openweight-medium": {
      "name": "openweight-medium",
      "contextWindow": 128000
    },
    "openweight-small": {
      "name": "openweight-small",
      "contextWindow": 262144
    },
    "openweight-code": {
      "name": "openweight-code",
      "contextWindow": 262144
    }
  }
}
},
"model": "ProxyLLM/openweight-large",
"tools": {
  "webSearch": true,
  "webFetch":  true
},
```
Le modèle de départ est `openweight-large` ; on bascule vers un autre (`openweight-medium`, `openweight-small` ou `openweight-code`) avec la commande `/model` dans OpenCode.

### QwenCode CLI
Dans le fichier .qwen/settings.json, ajouter le `"modelProvider"` dans l'objet principal :
```json
"modelProviders": {
   "openai": [
     {
       "id": "openweight-large",
       "name": "openweight-large",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 131072
       }
     },
     {
       "id": "openweight-medium",
       "name": "openweight-medium",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 128000
       }
     },
     {
       "id": "openweight-small",
       "name": "openweight-small",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 262144
       }
     },
     {
       "id": "openweight-code",
       "name": "openweight-code",
       "envKey": "ALBERT_API_KEY",
       "baseUrl": "http://127.0.0.1:8080/v1",
       "generationConfig": {
         "timeout": 60000,
         "maxRetries": 3,
         "enableCacheControl": true,
         "contextWindowSize": 262144
       }
     }
   ]
 }
```
Puis choisir le modèle voulu (`openweight-large`, `openweight-medium`, `openweight-small` ou `openweight-code`) avec la commande `/model` dans QwenCode.

### Claude Code

Claude Code parle le format Anthropic (`/v1/messages`), pas le format OpenAI. Le proxy le prend en charge via son endpoint `/v1/messages`, qui traduit automatiquement vers Albert : aucune configuration de traduction supplémentaire n'est nécessaire.

Il suffit de pointer Claude Code vers le proxy avec quelques variables d'environnement :

```bash
# URL du proxy local (pas d'Anthropic distant)
export ANTHROPIC_BASE_URL="http://127.0.0.1:8080"

# Jeton ignoré par le proxy (c'est lui qui porte la clé Albert), mais
# Claude Code exige qu'une valeur soit présente.
export ANTHROPIC_AUTH_TOKEN="peu-importe"

# Modèles Albert à utiliser
export ANTHROPIC_MODEL="openweight-large"
export ANTHROPIC_SMALL_FAST_MODEL="openweight-small"

# Lancer Claude Code
claude
```

#### Lanceurs prêts à l'emploi

Des lanceurs sans aucun paramètre ouvrent Claude Code branché sur le proxy. Ils **supposent que llm-proxy tourne déjà** sur `127.0.0.1:8080` (service systemd, ou binaire lancé à part) et ne le démarrent pas.

- **Linux / macOS** : `./claude-albert.sh`
- **Windows** : double-clic sur `claude-albert.cmd` (ou `claude-albert.ps1`)

Le lanceur pose les variables `ANTHROPIC_*`, active la découverte des modèles, choisit comme modèle de départ le premier proposé par le proxy, puis ouvre Claude Code. **Le choix du modèle se fait ensuite dans Claude Code avec la commande `/model`.**

##### Les modèles Albert dans `/model`

Le sélecteur `/model` liste les modèles de conversation d'Albert sous leurs alias courts (`openweight-large`, `openweight-medium`, `openweight-small`, `openweight-code`), étiquetés "From gateway".

Cela repose sur la route `GET /v1/models` du proxy, qui interroge Albert et lit l'alias `openweight-*` de chaque modèle, puis l'expose sous la forme `anthropic-albert/<alias>` (Claude Code ignore les modèles dont l'identifiant ne commence pas par `claude` ou `anthropic`) ; le proxy retire ce préfixe avant d'appeler Albert. La liste est donc dynamique : elle suit les modèles réellement disponibles sur le compte. Le lanceur exporte `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`, requis côté client (Claude Code >= 2.1.129).

#### Configuration manuelle

Ces variables peuvent aussi être placées dans le bloc `env` du fichier `~/.claude/settings.json` pour ne pas avoir à les exporter à chaque session :

```json
{
  "env": {
    "ANTHROPIC_BASE_URL": "http://127.0.0.1:8080",
    "ANTHROPIC_AUTH_TOKEN": "peu-importe",
    "ANTHROPIC_MODEL": "openweight-large",
    "ANTHROPIC_SMALL_FAST_MODEL": "openweight-small"
  }
}
```

Remarque : Claude Code est optimisé pour les modèles Claude. Les modèles open-weight d'Albert gèrent les tool calls (c'est justement ce que ce proxy fiabilise), mais l'enchaînement d'outils peut rester moins robuste qu'avec un modèle Claude.

Claude Code affiche toujours ses modèles Claude natifs (Fable, Opus, Sonnet, Haiku...) dans son sélecteur `/model`, en plus des modèles Albert découverts. Sans passthrough, choisir l'un de ces modèles Claude ne bloque pas la session : le proxy redirige la requête vers le modèle Albert de repli (`ALBERT_FALLBACK_MODEL`, défaut `openweight-large`) et le journalise.

#### Passthrough Anthropic (routeur par modèle)

Par défaut, `/v1/messages` traduit tout vers Albert. En activant le passthrough, le proxy devient un **routeur par nom de modèle** :

- un modèle qui commence par `claude` est **relayé tel quel** vers l'API Anthropic réelle (aucune traduction, réponse streamée de bout en bout) ;
- les autres modèles (`openweight-*`) continuent de passer par Albert.

Intérêt : Claude Code vise un seul endpoint et bascule entre modèles Albert et modèles Claude avec la commande `/model`. Cela rend aussi possible de mettre `ANTHROPIC_BASE_URL` en configuration globale sans perdre l'accès aux vrais modèles Claude.

Activation dans le `.env` du proxy :

```dotenv
PASSTHROUGH_ENABLED=true
ANTHROPIC_API_KEY=votre_cle_anthropic
# Optionnel (valeurs par défaut) :
ANTHROPIC_API_URL=https://api.anthropic.com
PASSTHROUGH_MODEL_PREFIX=claude
ANTHROPIC_VERSION=2023-06-01
```

Le proxy porte alors deux clés (Albert et Anthropic) : les garder dans un `.env` local à accès restreint (`chmod 600`). Sans `ANTHROPIC_API_KEY`, le passthrough reste désactivé et tout passe par Albert.

Note : sous passthrough, `/v1/messages/count_tokens` renvoie toujours l'estimation locale (approximative pour un modèle Claude), sans interroger l'API Anthropic.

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

### Composants clés

- **`src/main.rs`** : Serveur Axum, routes des deux endpoints et coeur commun `run_core()`
- **`src/config.rs`** : Configuration via variables d'environnement (dont `RETRY_ENABLED`)
- **`src/models/openai.rs`** : Structures de données compatibles OpenAI
- **`src/models/anthropic.rs`** : Structures du format Anthropic Messages (endpoint `/v1/messages`)
- **`src/translate/mod.rs`** : Traduction Anthropic <-> OpenAI (requête et réponse)
- **`src/anthropic_streaming.rs`** : Conversion d'une réponse en flux SSE au format Anthropic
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
- **Backends : Albert et Anthropic** : traduction vers l'API Albert (Étalab) par défaut, et passthrough optionnel vers l'API Anthropic pour les modèles Claude. Aucun autre fournisseur n'est prévu.
- **Endpoint Anthropic (`/v1/messages`)** :
  - Les `stop_sequences` envoyées par le client sont ignorées (la requête OpenAI du proxy ne porte pas de champ `stop`).
  - `/v1/messages/count_tokens` renvoie une estimation approximative (environ 4 caractères par token), Albert n'exposant pas de comptage exact.
  - Le streaming ré-émet la réponse complète en un seul bloc de contenu par `delta`, ce que Claude Code accepte.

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

Ce projet est publié sous la **Licence Ouverte 2.0** (Etalab).

Le texte complet figure dans le fichier [LICENSE.md](LICENSE.md). La licence est également consultable sur le site d'Etalab : https://www.etalab.gouv.fr/licence-ouverte-open-licence/.

## 🙏 Remerciements

- API Albert (Étalab) pour l'accès aux modèles open-weight français
- Communauté Rust pour les excellentes librairies (Axum, Tokio, Reqwest)
