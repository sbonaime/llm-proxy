# Tests

## Vérifier une installation depuis le navigateur

Posez `STATUS_ENABLED=true` dans le `.env`, relancez le proxy et ouvrez
`127.0.0.1:8080/chat`. La page liste les modèles disponibles et envoie votre
message au proxy : une réponse affichée signifie que la chaîne complète
fonctionne, du navigateur à Albert. Aucune clé n'est manipulée côté navigateur.

## Tester avec curl

### Test 1 : Correction d'une réponse mal formée (openweight-code)
```bash
./scripts-test/test_proxy.sh
```

Ce script teste la transformation XML vers JSON avec le modèle `openweight-code`.

### Test 2 : Passthrough d'une réponse bien formée (openweight-large)
```bash
./scripts-test/test_proxy_wellformed.sh
```

Ce script vérifie que le proxy ne modifie pas les réponses déjà correctes du modèle `openweight-large`.

### Exemple avec une requête curl manuelle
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

### Exemple sur l'API Responses
```bash
curl -X POST http://127.0.0.1:8080/v1/responses \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-medium",
    "input": "Capitale de la France, un mot.",
    "stream": false
  }'
```

Ajoutez `"stream": true` pour obtenir la suite d'événements SSE, qui se termine
sur `response.completed` et sans marqueur `[DONE]`.

## Tests unitaires
```bash
cargo test
```

Les tests vivent auprès du code qu'ils vérifient, dans un module `tests` du
fichier concerné ou dans un répertoire `tests/` quand le sujet se subdivise.
La suite compte plus de trois cents tests et couvre :

- la sérialisation et la désérialisation des structures OpenAI et Anthropic,
  y compris les écarts d'Albert à la spécification (`src/models/tests/`) ;
- les parseurs de tool calls mal formés, XML et `[TOOL_CALLS]` et la réparation
  des arguments JSON tronqués (`src/utils/`) ;
- le pipeline d'intercepteurs et chacun de ses trois maillons
  (`src/interceptors/`) ;
- la traduction Anthropic vers et depuis OpenAI, un fichier par sens
  (`src/translate/tests/`) ;
- la traduction Responses vers et depuis OpenAI et son émetteur SSE
  (`src/translate/responses/`, `src/flux/responses/`) ;
- la résilience aux 429 : classification, backoff, cooldown par modèle
  (`src/backend/retry/`) ;
- les adaptations de requête exigées par Albert et le journal d'usage du
  contexte (`src/backend/albert_client/`) ;
- la mise en forme des journaux console (`src/telemetry/`) ;
- la lecture de la configuration (`src/config/`) et la normalisation des URL
  (`joindre_url`).

## Tests d'intégration end-to-end
```bash
# Terminal 1 : Démarrer le proxy
cargo run

# Terminal 2 : Lancer les tests
./scripts-test/test_proxy.sh              # Test correction XML vers JSON
./scripts-test/test_proxy_wellformed.sh   # Test passthrough réponse correcte
```

Les deux portent `set -euo pipefail` : ils s'arrêtent à la première commande en
échec. Proxy non démarré, le script échoue tout de suite sur le code de retour
de `curl`, au lieu de comparer une réponse vide.

`./scripts-test/fumee.sh [URL] [VERSION]` contrôle un proxy installé contre
l'Albert réel, après l'installation du binaire d'une release : version, pages,
modèles, un chat, un embeddings, un rerank, routes du compte.

`./scripts-test/clients.sh [BINAIRE] [CLIENT...]` passe avant chaque release,
lancé par `releases.sh`. Il fait tourner les clients installés sur le poste
contre un faux Albert, qui répond par une phrase puis un appel à un outil que
le client ne connaît pas. Le client doit recevoir cet appel et poursuivre son
tour : le proxy ne l'écarte pas. Aucun jeton consommé, le proxy en service n'est pas
touché.

Un script par client dans `scripts-test/clients/`, du nom de sa page dans
`docs/clients/` : `claude-code`, `crush`, `goose`, `jcode`, `opencode`. Un
client absent du poste est sauté.

La page d'état a son propre test, sans proxy ni navigateur : il charge les onze
fichiers de `src/http/etat/js/` et vérifie ce que la page juge plutôt que ce
qu'elle compte.

```bash
node scripts-test/test_page_etat.js
```

Les cas vivent dans `scripts-test/page-etat/`, un fichier par carte, chargés
dans l'ordre d'origine : plusieurs se passent l'état du faux DOM. Le script
imprime le nombre de vérifications passées, compté à l'exécution.
