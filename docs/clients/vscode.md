# VS Code

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

VS Code parle OpenAI via `/v1/chat/completions`, avec ses modèles BYOK
(*Bring Your Own Key*, [annonce du 18 juin 2026](https://code.visualstudio.com/blogs/2026/06/18/byok-vscode)).
Ils marchent sans compte GitHub ni abonnement Copilot, pour le chat et les
agents. La complétion dans l'éditeur n'en profite pas.

Version en place au 21 octobre 2026 : 1.142.0. Chat et mode *Agent* testés
avec `openweight-code`, lecture d'une image avec `openweight-medium`, avec et sans compte GitHub.

## Déclarer les modèles

*Chat: Manage Language Models*, puis *Add Models* et le fournisseur
personnalisé. VS Code ouvre alors `chatLanguageModels.json` :

```json
[
    {
        "name": "llm-proxy",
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
                "maxInputTokens": 245760,
                "maxOutputTokens": 16384
            },
            {
                "id": "openweight-medium",
                "name": "Openweight medium",
                "url": "http://127.0.0.1:8080/v1/chat/completions",
                "toolCalling": true,
                "vision": true,
                "maxInputTokens": 111616,
                "maxOutputTokens": 16384
            },
            {
                "id": "openweight-large",
                "name": "Openweight large",
                "url": "http://127.0.0.1:8080/v1/chat/completions",
                "toolCalling": true,
                "vision": false,
                "maxInputTokens": 114688,
                "maxOutputTokens": 16384
            },
            {
                "id": "openweight-small",
                "name": "Openweight small",
                "url": "http://127.0.0.1:8080/v1/chat/completions",
                "toolCalling": true,
                "vision": true,
                "maxInputTokens": 245760,
                "maxOutputTokens": 16384
            },
            {
                "id": "deepseek-v4-flash",
                "name": "Deepseek v4 flash",
                "url": "http://127.0.0.1:8080/v1/chat/completions",
                "toolCalling": true,
                "vision": false,
                "maxInputTokens": 114688,
                "maxOutputTokens": 16384
            }
        ]
    }
]
```

Dans le sélecteur de modèles du chat, le groupe `llm-proxy` n'est pas sous
l'onglet *Copilot* : il est sous le deuxième onglet, marqué d'étincelles.

VS Code ne découvre pas les modèles seul : ajoutez une entrée par modèle sous
son alias court. La documentation générale donne la
[liste des modèles Albert](../documentation.pdf) et leurs fenêtres de contexte.

- `apiKey` : n'importe quelle valeur ou le jeton `PROXY_API_KEY` s'il est posé.
- `url` : l'adresse complète, `/v1/chat/completions` compris.
- `vision` : `true` seulement pour un modèle que `/api/v1/models` déclare
  `capabilities.vision`, comme `openweight-medium`. Le type de `/v1/models` ne
  le dit plus : Albert déclare tous ses modèles `text-generation` depuis
  septembre 2026. `openweight-code` ne lit pas les images.
- `maxOutputTokens` : 16 384 au plus, le plafond que le proxy applique par
  défaut (`MAX_TOKENS_PLAFOND`).
- `maxInputTokens` : la fenêtre du modèle moins `maxOutputTokens`, Albert
  comptant les deux ensemble. Pour `openweight-code`, 262 144 moins
  16 384, soit 245 760 (mesuré le 21 octobre 2026). Pour `openweight-medium`,
  128 000 annoncés moins 16 384, fenêtre servie non mesurée.

## À savoir

- Chaque requête porte environ 31 000 jetons de consignes et d'outils, même
  pour une question d'une ligne. Ils comptent dans le plafond de jetons par
  minute.
- En mode *Agent*, chaque appel d'outil ajoute une requête.

## Sans compte GitHub

Les tâches annexes du chat, comme le titre des conversations, demandent alors
un modèle BYOK dans `settings.json` :

```json
"chat.utilityModel": "customendpoint/openweight-code",
"chat.utilitySmallModel": "customendpoint/openweight-code"
```

Chaque message de chat ajoute alors trois petites requêtes d'environ 250
jetons. Le bouton qui génère le message de commit demande toujours la connexion
GitHub, sans appeler le proxy : bug ouvert
[microsoft/vscode#325252](https://github.com/microsoft/vscode/issues/325252).
Contournement, testé : un raccourci clavier sur la commande, absente de la
palette. Dans `keybindings.json` :

```json
{ "key": "ctrl+shift+alt+a", "command": "github.copilot.git.generateCommitMessage" }
```

Le raccourci génère le message par le modèle annexe, sans connexion.
