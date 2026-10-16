# OpenCode CLI

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Testé avec OpenCode 2.0.28 le 13 octobre 2026.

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

OpenCode 2 lit ce format, qui est celui de la version 1.

L'exemple déclare deux modèles et prend `openweight-large` par défaut. Laissez `apiKey` vide : `llm-proxy` détient la clé de l'API Albert. Si le proxy porte `PROXY_API_KEY`, mettez-y ce jeton. OpenCode accepte `"{file:/chemin/du/jeton}"` et `"{env:VARIABLE}"`, ce qui évite d'écrire le jeton dans le fichier. Le plugin de découverte envoie le même `apiKey` que le provider.

## Découvrir les modèles automatiquement

OpenCode ne découvre pas les modèles seul : le plugin `clients/opencode/albert-modeles.js` de ce dépôt s'en charge.

```bash
mkdir -p ~/.config/opencode/plugin
cp clients/opencode/albert-modeles.js ~/.config/opencode/plugin/
opencode reload
```

OpenCode 2 tourne en service d'arrière-plan : `opencode reload` lui fait relire le plugin et la configuration après chaque modification. Le plugin vise le provider nommé dans sa constante `PROVIDER`, à changer si le vôtre ne s'appelle pas `llm-proxy`. Si `llm-proxy` ne répond pas, OpenCode démarre avec les seuls modèles déclarés.

OpenCode 2 refuse le plugin écrit pour la version 1. Pour OpenCode 1, prenez [celui de la version 0.24.0](https://codeberg.org/jbousquie/llm-proxy/src/tag/v0.24.0/clients/opencode/albert-modeles.js). La commande `opencode reload` n'existe pas en version 1 : relancez OpenCode après la copie.

Pour vérifier, listez les modèles du provider :

```bash
$ opencode models | grep llm-proxy
llm-proxy/deepseek-v4-flash
llm-proxy/gemma-4-31b-it
llm-proxy/openweight-code
llm-proxy/openweight-large
llm-proxy/openweight-medium
llm-proxy/openweight-ocr
llm-proxy/openweight-small
```

`openweight-audio` n'y figure pas : le plugin écarte les modèles dont le
`model_type` n'est ni `text-generation` ni `image-text-to-text`. Un modèle de
transcription n'a rien à faire dans un sélecteur de conversation. Une entrée
sans `model_type` reste dans la liste.

## Le raisonnement

`albert-modeles.js` ne découvre pas quels modèles raisonnent : ni Albert ni `llm-proxy` ne le disent. Le `model_type` servi par `/v1/models` donne la nature du modèle, pas cette capacité. Déclarez-la vous-même, comme le décrit la documentation d'OpenCode.

## Connexion directe

L'équipe Albert publie sa propre [configuration OpenCode](https://guides.ia.numerique.gouv.fr/albert-api/guides/code) pour se connecter sans `llm-proxy`.
