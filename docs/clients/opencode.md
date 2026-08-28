# OpenCode CLI

Testé avec OpenCode 1.18.23 le 27 août 2026.

## Déclarer llm-proxy

Ouvrez `~/.config/opencode/opencode.json` et ajoutez dans l'objet `provider` :

```json
...
"llm-proxy": {
  "npm": "@ai-sdk/openai-compatible",
  "name": "llm-proxy",
  "options": {
    "baseURL": "http://127.0.0.1:8080/v1",
    "apiKey": ""
  },
  "models": {
    "openweight-large": {
      "name": "openweight-large",
      "limit": { "context": 131072, "output": 32768 }
    },
    "openweight-small": {
      "name": "openweight-small",
      "limit": { "context": 262144, "output": 32768 }
    }
  }
}
},
"model": "llm-proxy/openweight-large",
...
```

La configuration déclare ici les modèles `openweight-large` et `openweight-small`, le premier servant de modèle par défaut. Laissez `apiKey` vide : c'est `llm-proxy` qui détient la clé de l'API Albert. Mettez-y le jeton `PROXY_API_KEY` seulement si vous visez un `llm-proxy` installé sur une autre machine et protégé par ce jeton.

## Découvrir les modèles automatiquement

OpenCode ne sait pas découvrir les modèles par lui-même. Le plugin `clients/opencode/albert-modeles.js` proposé dans ce dépôt fait ce travail.

```bash
mkdir -p ~/.config/opencode/plugin
cp clients/opencode/albert-modeles.js ~/.config/opencode/plugin/
```

Le plugin et la configuration sont lus au démarrage : relancez OpenCode après les avoir modifiés. Pour vérifier le bon fonctionnement, lancez la commande suivante :

```bash
$ opencode models llm-proxy
llm-proxy/deepseek-v4-flash
llm-proxy/openweight-code
llm-proxy/openweight-large
llm-proxy/openweight-medium
llm-proxy/openweight-ocr
llm-proxy/openweight-small
```

## Le raisonnement

`albert-modeles.js` trouve les modèles, mais pas ce qu'ils savent faire. Le raisonnement se déclare à la main dans `~/.config/opencode/opencode.json`, sous la clé `models` de votre provider, une ligne par modèle :

```json
...
"models": {
  "deepseek-v4-flash": { "reasoning": true },
  "openweight-large": { "reasoning": true }
}
...
```

Vérifiez la compatibilité du modèle avec le raisonnement avant de l'ajouter.

## Connexion directe

Pour se connecter à Albert sans `llm-proxy`, l'équipe Albert propose sa propre [configuration OpenCode](https://guides.ia.numerique.gouv.fr/albert-api/guides/ide).
