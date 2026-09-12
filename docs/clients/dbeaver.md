# DBeaver

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

L'assistant IA de [DBeaver](https://dbeaver.io/) parle l'API Responses
d'OpenAI, servie par le proxy sur `/v1/responses` depuis la version 0.8.0.
Testé avec DBeaver CE 26.1.5.

## Configuration

Préférences, puis `AI` > `Engines`. Ajouter un moteur de profil `openai` et
renseigner :

| Champ | Valeur |
|-------|--------|
| API token | n'importe quoi de non vide ou `PROXY_API_KEY` si le proxy en porte un |
| Model | `openweight-large`, saisi à la main |
| Context window size | `131072`, la fenêtre d'`openweight-large` |
| API base URL | `http://127.0.0.1:8080/v1/` |
| Temperature | `0.0` |

Le mode flux est actif par défaut. Il se désactive dans `AI` >
`Configuration`, sans conséquence : le proxy sert les deux.

Deux champs se remplissent à la main, chacun pour sa raison.

## Le modèle, sans le préfixe

Le bouton à droite du champ `Model` recharge la liste depuis `/v1/models`,
mais elle revient toujours vide, avec le message "The engine returned no
models."

DBeaver ne garde que les modèles dont il déduit du nom qu'ils savent
converser et son heuristique n'accepte qu'un identifiant commençant par
`gpt-` ou par `o`. Le proxy, lui, préfixe les siens en `anthropic-albert/`
pour que Claude Code les voie : les six entrées sont donc écartées, alors que
la réponse du proxy est correcte.

Saisir le nom du modèle à la main contourne le filtre. Les alias
`openweight-*` conviennent, leur nom commençant par `o` ; `deepseek-v4-flash`
sera refusé par la même heuristique.

Autre voie si vous n'utilisez pas Claude Code : poser `ANTHROPIC_MODELES_PREFIXE=false`
dans le `.env` du proxy. Les alias sont alors servis nus et la liste déroulante
se remplit. Le prix est la découverte automatique côté Claude Code, qui ne voit
plus les modèles Albert dans son sélecteur.

`openweight-large` donne les meilleurs résultats sur les questions qui
appellent des outils. Posez `131072` dans `Context window size` en même temps
que vous le choisissez : les deux champs vont ensemble et la section suivante
dit pourquoi. `openweight-medium` invente des fonctions inexistantes, comme
`db_executeStatement`, que DBeaver rejette en boucle avec `Invalid function
call(s)`.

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
reste valable, l'endpoint n'a pas bougé.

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
