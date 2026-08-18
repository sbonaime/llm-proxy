# DBeaver

L'assistant IA de [DBeaver](https://dbeaver.io/) parle l'API Responses
d'OpenAI, servie par le proxy sur `/v1/responses` depuis la version 0.8.0.
Testé avec DBeaver CE 26.1.5.

## Configuration

Préférences, puis `AI` > `Engines`. Ajouter un moteur de profil `openai` et
renseigner :

| Champ | Valeur |
|-------|--------|
| API token | n'importe quoi de non vide, le proxy ne le vérifie pas |
| Model | `openweight-medium`, saisi à la main |
| API base URL | `http://127.0.0.1:8080/v1/` |
| Temperature | `0.0` |

Le mode flux est actif par défaut. Il se désactive dans `AI` >
`Configuration`, sans conséquence : le proxy sert les deux.

## Le modèle se saisit sans préfixe

Le bouton à droite du champ `Model` recharge la liste depuis `/v1/models`,
mais elle revient toujours vide, avec le message "The engine returned no
models."

DBeaver ne garde que les modèles dont il déduit du nom qu'ils savent
converser, et son heuristique n'accepte qu'un identifiant commençant par
`gpt-` ou par `o`. Le proxy, lui, préfixe les siens en `anthropic-albert/`
pour que Claude Code les voie : les six entrées sont donc écartées, alors que
la réponse du proxy est correcte.

Saisir le nom du modèle à la main contourne le filtre. Les alias
`openweight-*` conviennent, leur nom commençant par `o` ; `deepseek-v4-flash`
sera refusé par la même heuristique.

## Versions de DBeaver antérieures à 26

Le moteur `openai` visait alors `/v1/chat/completions`. Cette configuration
reste valable, l'endpoint n'a pas bougé.

## Diagnostic

Un `OpenAI request failed: HTTP 404` dans le panneau de discussion signale un
proxy antérieur à la 0.8.0, qui ne sert pas encore `/v1/responses`. Vérifier
la route :

```bash
curl -s -o /dev/null -w "%{http_code}\n" -X POST \
  http://127.0.0.1:8080/v1/responses \
  -H "Content-Type: application/json" \
  -d '{"model":"openweight-medium","input":"bonjour"}'
```

Le journal de DBeaver se lit dans
`~/.local/share/DBeaverData/workspace6/.metadata/dbeaver-debug.log`. La case
`Write AI queries to debug log` du moteur y ajoute les requêtes envoyées.
