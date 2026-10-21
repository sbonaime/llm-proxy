# VS Code

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

VS Code parle OpenAI via `/v1/chat/completions`, avec ses modèles BYOK
(*Bring Your Own Key*, [annonce du 18 juin 2026](https://code.visualstudio.com/blogs/2026/06/18/byok-vscode)).
Ils marchent sans compte GitHub ni abonnement Copilot, pour le chat et les
agents. La complétion dans l'éditeur n'en profite pas.

Configuration relevée chez un utilisateur le 21 octobre 2026, avec
`openweight-code`. Version de VS Code non relevée.

## Déclarer les modèles

*Chat: Manage Language Models*, puis *Add Models* et le fournisseur
personnalisé. VS Code ouvre alors `chatLanguageModels.json` :

```json
[
    {
        "name": "Albert",
        "vendor": "customendpoint",
        "apiKey": "none",
        "apiType": "chat-completions",
        "models": [
            {
                "id": "openweight-code",
                "name": "Openweight code",
                "url": "http://127.0.0.1:8080/v1/chat/completions",
                "toolCalling": true,
                "vision": false,
                "maxInputTokens": 98304,
                "maxOutputTokens": 32768
            }
        ]
    }
]
```

VS Code ne découvre pas les modèles seul : ajoutez une entrée par modèle sous
son alias court. La documentation générale donne la
[liste des modèles Albert](../documentation.pdf) et leurs fenêtres de contexte.

- `apiKey` : n'importe quelle valeur, ou le jeton `PROXY_API_KEY` s'il est posé.
- `url` : l'adresse complète, `/v1/chat/completions` compris.
- `vision` : `true` seulement pour un modèle `image-text-to-text` de
  `/v1/models`, comme `openweight-medium`. `openweight-code` ne lit pas les
  images.
- `maxInputTokens` : `openweight-code` annonce 262 144 jetons mais n'en sert
  qu'environ 131 072 (mesuré le 26 août 2026). 98 304 laisse la place des
  32 768 de sortie, en supposant que la limite compte les deux (à confirmer).

## Sans compte GitHub

Les tâches annexes (titre des conversations, message de commit) demandent
alors un modèle BYOK dans les réglages `chat.utilityModel` et
`chat.utilitySmallModel`, par exemple `openweight-small`. Format de la valeur
non vérifié.
