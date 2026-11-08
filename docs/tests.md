# Tests

## Vérifier une installation depuis le navigateur

Posez `STATUS_ENABLED=true` dans le `.env`, relancez le proxy et ouvrez
`127.0.0.1:8080/chat`. La page liste les modèles disponibles et envoie votre
message au proxy : une réponse affichée signifie que la chaîne complète
fonctionne, du navigateur à Albert. Aucune clé n'est manipulée côté navigateur.

## Tester avec curl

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
sur `response.completed`, sans marqueur `[DONE]`.

## Tests unitaires
```bash
cargo test
```

Les tests vivent auprès du code qu'ils vérifient, dans un module `tests` du
fichier concerné ou dans un répertoire `tests/` quand le sujet se subdivise.
La suite compte plus de trois cents tests et couvre :

- la sérialisation et la désérialisation des structures OpenAI et Anthropic,
  y compris les écarts d'Albert à la spécification (`src/models/tests/`) ;
- les parseurs d'appels d'outils mal formés (XML, `[TOOL_CALLS]` et DSML) et la
  réparation des arguments JSON tronqués (`src/utils/`) ;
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

## Scripts de test

Les scripts sont dans `scripts-test/`, rangés par moment d'usage : avant un
commit, avant une release, mesure de l'utilité du proxy, veille. La table est
dans [scripts-test/README.md](../scripts-test/README.md).

```bash
./scripts-test/avant-commit/qualite.sh        # avant de commiter
./scripts-test/utilite-proxy/appel-outil.sh   # direct puis proxy, par modèle
```
