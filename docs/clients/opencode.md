# OpenCode CLI

Déclarez les quatre [modèles Albert disponibles](../../README.md#modèles-disponibles) sous leurs alias courts pour pouvoir basculer avec `/model`.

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
