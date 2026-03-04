# LLM Proxy - Correcteur de Tool Calls

Proxy HTTP modulaire en Rust pour corriger les réponses mal formées de tool calling de l'API Albert (Étalab).

## 📋 Le problème

L'API Albert d'Étalab (modèle `openweight-code`) prétend être compatible OpenAI mais retourne des tool calls dans un format XML non standard au lieu du JSON attendu :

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

Ce proxy corrige automatiquement ce problème, rendant les outils Albert compatibles avec n'importe quel CLI OpenAI.

## 🎯 Solution

Architecture modulaire en 3 couches :
1. **Serveur HTTP Axum** : Reçoit les requêtes des clients CLI
2. **Pipeline d'intercepteurs** : Transforme les réponses (pattern trait-based)
3. **Backend reqwest** : Communique avec l'API Albert

Le proxy détecte le XML, le parse, génère des IDs uniques et reconstruit une structure JSON conforme.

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

## ⚙️ Configuration

### Variables d'environnement

Créez un fichier `.env` à la racine du projet :

```bash
# Requis
ALBERT_API_KEY=votre_clé_api_ici

# Optionnel (valeurs par défaut)
PROXY_HOST=127.0.0.1
PROXY_PORT=8080
ALBERT_API_URL=https://albert.api.etalab.gouv.fr/v1
```

Un fichier `.env.example` est fourni comme template.

### Obtenir une clé API Albert

1. Rendez-vous sur [albert.api.etalab.gouv.fr](https://albert.api.etalab.gouv.fr)
2. Créez un compte et générez une clé API
3. Copiez la clé dans votre `.env`

## 🏃 Utilisation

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

### Utiliser avec un CLI

Configurez votre client CLI pour pointer vers le proxy au lieu de l'API Albert directement :

#### Exemple avec OpenAI CLI
```bash
export OPENAI_API_BASE=http://127.0.0.1:8080/v1
export OPENAI_API_KEY=votre_clé_albert

# Vos commandes CLI fonctionneront maintenant avec les tool calls corrigés
```

#### Exemple avec une requête curl manuelle
```bash
curl -X POST http://127.0.0.1:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-code",
    "messages": [
      {
        "role": "user",
        "content": "écris '\''hello'\'' dans hello.txt"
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
    ↓ POST /v1/chat/completions
┌─────────────────────────────────┐
│   Axum HTTP Server (main.rs)   │
└─────────────────────────────────┘
    ↓ ChatCompletionRequest
┌─────────────────────────────────┐
│ AlbertBackend (albert_client.rs)│
│   - reqwest client              │
│   - Bearer auth                 │
│   - 120s timeout                │
└─────────────────────────────────┘
    ↓ ChatCompletionResponse (brute)
┌─────────────────────────────────┐
│ InterceptorPipeline (traits.rs) │
│   ↓                             │
│ ToolCallFixerInterceptor        │
│   - Détecte XML                 │
│   - Parse <tool_call>           │
│   - Transforme en JSON          │
│   - Met à jour finish_reason    │
└─────────────────────────────────┘
    ↓ ChatCompletionResponse (corrigée)
Client CLI
```

### Composants clés

- **`src/models/openai.rs`** : Structures de données compatibles OpenAI
- **`src/utils/xml_tool_call.rs`** : Parser XML custom (pas de dépendance externe)
- **`src/backend/albert_client.rs`** : Client HTTP vers l'API Albert
- **`src/interceptors/traits.rs`** : Trait `ResponseInterceptor` et pipeline
- **`src/interceptors/tool_call_fixer.rs`** : Intercepteur de correction XML→JSON
- **`src/config.rs`** : Configuration via variables d'environnement
- **`src/main.rs`** : Serveur Axum et orchestration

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

- **Pas de streaming** : Seules les réponses complètes sont supportées
- **HTTP uniquement** : Pas de HTTPS entre le CLI et le proxy (usage local)
- **API Albert uniquement** : Conçu spécifiquement pour l'API Étalab
- **Format XML spécifique** : Parser optimisé pour le format `<tool_call><function=name><parameter=key>value`

## 🤝 Contribution

Le projet suit une approche incrémentale testée à chaque étape. Voir `PLAN.md` pour l'architecture détaillée et les décisions techniques.

## 📄 Licence

À définir

## 🙏 Remerciements

- API Albert (Étalab) pour l'accès aux modèles open-weight français
- Communauté Rust pour les excellentes librairies (Axum, Tokio, Reqwest)
