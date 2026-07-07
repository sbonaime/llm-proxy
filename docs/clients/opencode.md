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

## Réduire les questions et donner le contexte du projet

Sans réglage, OpenCode demande confirmation avant beaucoup d'actions et ne connaît pas les conventions de votre projet : il pose donc de nombreuses questions. Deux réglages, indépendants du proxy, y remédient.

### Charger les consignes du projet

OpenCode lit automatiquement un fichier `AGENTS.md` placé à la racine du dossier de travail (et dans ses dossiers parents). Vous y décrivez les conventions, chemins, commandes de build, etc., pour que le modèle démarre avec le contexte et arrête de le redemander.

Attention aux noms de fichiers : `CLAUDE.md` est une convention de Claude Code et `PLAN.md` n'est lu par aucun outil. OpenCode ne charge que `AGENTS.md` et les fichiers listés dans la clé `instructions`. Pour charger d'autres fichiers (par exemple un `TODO.md` de suivi), ajoutez-les à cette clé :

```json
"instructions": [
  "AGENTS.md",
  "TODO.md"
],
```

Les chemins sont relatifs au dossier de travail ; la configuration s'applique donc à chaque projet qui contient ces fichiers.

### Autoriser les actions sans confirmation

Dans un dossier de confiance, la clé `permission` évite les confirmations répétées :

```json
"permission": {
  "edit": "allow",
  "bash": "allow",
  "webfetch": "allow"
},
```

Valeurs possibles : `allow` (agir sans demander), `ask` (demander) et `deny` (interdire). Pour `bash`, vous pouvez aussi associer des motifs de commandes à des actions distinctes si vous préférez rester prudent (autoriser certaines commandes, en faire confirmer d'autres).

Ces réglages sont lus au démarrage d'une session : relancez OpenCode après les avoir modifiés.
