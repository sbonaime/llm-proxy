# OpenCode CLI

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Testé avec OpenCode 1.18.29 le 5 septembre 2026.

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

La configuration déclare ici les modèles `openweight-large` et `openweight-small`, le premier servant de modèle par défaut. Laissez `apiKey` vide : c'est `llm-proxy` qui détient la clé de l'API Albert. Mettez-y le jeton `PROXY_API_KEY` seulement si vous visez un `llm-proxy` installé sur une autre machine et protégé par ce jeton. OpenCode accepte `"{file:/chemin/du/jeton}"` et `"{env:VARIABLE}"`, ce qui évite d'écrire le jeton dans le fichier. Le plugin de découverte présente le même `apiKey` que le provider.

## Découvrir les modèles automatiquement

OpenCode ne sait pas découvrir les modèles par lui-même. Le plugin `clients/opencode/albert-modeles.js` proposé dans ce dépôt fait ce travail.

```bash
mkdir -p ~/.config/opencode/plugin
cp clients/opencode/albert-modeles.js ~/.config/opencode/plugin/
```

Le plugin et la configuration sont lus au démarrage : relancez OpenCode après les avoir modifiés. Il vise le provider nommé dans sa constante `PROVIDER`, à changer si le vôtre ne s'appelle pas `llm-proxy`. Si `llm-proxy` ne répond pas, OpenCode démarre avec les seuls modèles déclarés.

Pour vérifier le bon fonctionnement, lancez la commande suivante :

```bash
$ opencode models llm-proxy
llm-proxy/deepseek-v4-flash
llm-proxy/openweight-code
llm-proxy/openweight-large
llm-proxy/openweight-medium
llm-proxy/openweight-ocr
llm-proxy/openweight-small
```

`openweight-audio` n'y figure pas : le plugin écarte les modèles dont le
`model_type` n'est ni `text-generation` ni `image-text-to-text`, un modèle de
transcription n'ayant rien à faire dans un sélecteur de conversation.

## Le raisonnement

`albert-modeles.js` ne peut pas le découvrir : ni Albert ni `llm-proxy` ne disent quels modèles raisonnent. Le `model_type` servi par `/v1/models` donne la nature du modèle, pas cette capacité-là. Déclarez-le vous-même, comme le décrit la documentation d'OpenCode.

## Connexion directe

Pour se connecter à Albert sans `llm-proxy`, l'équipe Albert propose sa propre [configuration OpenCode](https://guides.ia.numerique.gouv.fr/albert-api/guides/ide).
