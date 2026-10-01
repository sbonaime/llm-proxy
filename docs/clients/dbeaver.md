# DBeaver

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

L'assistant IA de [DBeaver](https://dbeaver.io/) parle l'API Responses
d'OpenAI, que le proxy sert sur `/v1/responses` depuis sa version 0.8.0.
Testé avec DBeaver CE 26.1.5.

## Configuration

Préférences, puis `AI` > `Engines`. Ajouter un moteur de profil `openai` et
renseigner :

| Champ | Valeur |
|-------|--------|
| API token | n'importe quoi de non vide ou `PROXY_API_KEY` si le proxy en porte un |
| Model | `openweight-large` |
| Context window size | `131072`, la fenêtre d'`openweight-large` |
| API base URL | `http://127.0.0.1:8080/v1/` |
| Temperature | `0.0` |

Le mode flux est actif par défaut. Il se désactive dans `AI` >
`Configuration`, sans conséquence : le proxy sert les deux.

## Le modèle

Le bouton à droite du champ `Model` recharge la liste depuis `/v1/models`.
DBeaver devine au nom du modèle s'il sait converser : son heuristique
n'accepte qu'un identifiant commençant par `gpt-` ou par `o`. La liste garde
donc les alias `openweight-*` mais écarte `deepseek-v4-flash`, alors que la
réponse du proxy est correcte. Saisir le nom du modèle à la main contourne le
filtre.

Sur un proxy réglé pour Claude Code, avec `ANTHROPIC_MODELES_PREFIXE=true`,
tous les identifiants commencent par `anthropic-albert/` : la liste revient
vide, avec le message "The engine returned no models.". Saisir alors le modèle
à la main ou retirer ce réglage au prix du sélecteur de Claude Code.

`openweight-large` donne les meilleurs résultats sur les questions qui
appellent des outils. `openweight-medium` invente des fonctions inexistantes,
comme `db_executeStatement`, que DBeaver rejette en boucle avec `Invalid
function call(s)`. Posez `131072` dans `Context window size` en même temps que
vous choisissez `openweight-large` (voir la section suivante).

## La fenêtre de contexte

Laissé vide, le champ `Context window size` vaut 16 384 jetons, le défaut de
DBeaver. Une question qui enchaîne les `Get table details` dépasse ce seuil en
quelques appels : DBeaver tronque la conversation, le modèle oublie ce qu'il a
déjà demandé et redemande la même chose indéfiniment, en signalant à chaque
tour que le contexte a été tronqué.

DBeaver ne peut pas découvrir la vraie fenêtre : sa structure de modèle ne lit
que `id`, `object`, `created` et `ownedBy` et ignore le `max_context_length`
que le proxy expose pourtant sur `/v1/models`. À renseigner soi-même :

| Modèle | Fenêtre |
|--------|---------|
| `openweight-code` | 262144 |
| `openweight-small` | 262144 |
| `openweight-large` | 131072 |
| `openweight-medium` | 128000 |

Les valeurs du jour se relèvent avec :

```bash
curl -s http://127.0.0.1:8080/v1/models | python3 -m json.tool
```

## Versions de DBeaver antérieures à 26

Le moteur `openai` visait alors `/v1/chat/completions`. Cette configuration
reste valable, la route n'a pas bougé.

## Diagnostic

Un `OpenAI request failed: HTTP 404` dans le panneau de discussion signale un
proxy antérieur à la 0.8.0, qui ne sert pas encore `/v1/responses`. Vérifier
la route :

```bash
curl -s -o /dev/null -w "%{http_code}\n" -X POST \
  http://127.0.0.1:8080/v1/responses \
  -H "Content-Type: application/json" \
  -d '{"model":"openweight-large","input":"bonjour"}'
```

Le journal de DBeaver se lit dans
`~/.local/share/DBeaverData/workspace6/.metadata/dbeaver-debug.log`. La case
`Write AI queries to debug log` du moteur y ajoute les requêtes envoyées.
