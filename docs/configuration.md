# Configuration du proxy

Créez un fichier `.env` dans le répertoire du binaire téléchargé. Un fichier `.env.example` est fourni comme exemple.

```bash
# Requis
ALBERT_API_KEY=votre_clé_api_ici

# Optionnel (valeurs par défaut)
PROXY_HOST=127.0.0.1
PROXY_PORT=8080
ALBERT_API_URL=https://albert.api.etalab.gouv.fr/v1

# Modèle Albert de repli quand un modèle Claude est demandé
# alors que le passthrough Anthropic n'est pas actif.
ALBERT_FALLBACK_MODEL=openweight-large

# Repli par palier : un modèle non renseigné reprend ALBERT_FALLBACK_MODEL.
ALBERT_FALLBACK_HAIKU=openweight-small
ALBERT_FALLBACK_SONNET=openweight-code-2
ALBERT_FALLBACK_OPUS=openweight-large
ALBERT_FALLBACK_FABLE=openweight-large

# Raisonnement demandé à Albert : defaut (ne rien envoyer), client
# (suivre la demande de Claude Code), actif, coupe.
# Par palier : herite pour reprendre REASONING_POLICY.
REASONING_POLICY=defaut
REASONING_HAIKU=herite
REASONING_SONNET=herite
REASONING_OPUS=herite
REASONING_FABLE=herite

# Résilience face aux 429 (rate-limit) : retry avec backoff
# adaptatif et cooldown sur les quotas longs (RPD/TPD).
# Défaut si absent : false (une seule tentative, erreur remontée au client).
RETRY_ENABLED=false

# Passthrough Anthropic : les modèles dont le nom commence par le préfixe
# sont relayés tels quels vers l'API Anthropic, les autres passent par Albert.
# Défaut si absent : false (tout passe par Albert).
PASSTHROUGH_ENABLED=false
PASSTHROUGH_MODEL_PREFIX=claude
ANTHROPIC_API_KEY=
ANTHROPIC_API_URL=https://api.anthropic.com
ANTHROPIC_VERSION=2023-06-01

# Export des traces vers un collecteur OpenTelemetry (OTLP).
# Défaut si absent : false (logs console seuls, comportement historique).
OTLP_ENABLED=false
OTLP_ENDPOINT=http://127.0.0.1:4318/v1/traces

# Verbosité des journaux console (error, warn, info, debug, trace).
RUST_LOG=info
```

## Toutes les variables reconnues

| Variable | Rôle | Défaut |
|---|---|---|
| `ALBERT_API_KEY` | Clé d'API Albert, requise | (aucun) |
| `PROXY_HOST` | Interface d'écoute du proxy | `127.0.0.1` |
| `PROXY_PORT` | Port d'écoute du proxy | `8080` |
| `ALBERT_API_URL` | URL de base de l'API Albert | `https://albert.api.etalab.gouv.fr/v1` |
| `ALBERT_FALLBACK_MODEL` | Modèle Albert de repli si un modèle Claude est demandé sans passthrough | `openweight-large` |
| `ALBERT_FALLBACK_HAIKU` | Modèle de repli du palier Haiku | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_FALLBACK_SONNET` | Modèle de repli du palier Sonnet | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_FALLBACK_OPUS` | Modèle de repli du palier Opus | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_FALLBACK_FABLE` | Modèle de repli du palier Fable | valeur de `ALBERT_FALLBACK_MODEL` |
| `REASONING_POLICY` | Raisonnement demandé à Albert : `defaut`, `client`, `actif`, `coupe` | `defaut` |
| `REASONING_HAIKU` | Politique du palier Haiku, ou `herite` | `herite` |
| `REASONING_SONNET` | Politique du palier Sonnet, ou `herite` | `herite` |
| `REASONING_OPUS` | Politique du palier Opus, ou `herite` | `herite` |
| `REASONING_FABLE` | Politique du palier Fable, ou `herite` | `herite` |
| `ALBERT_TIMEOUT_SECS` | Délai maximal d'un appel à Albert, en secondes | `300` |
| `RETRY_ENABLED` | Réessais avec backoff sur les 429 | `false` |
| `PASSTHROUGH_ENABLED` | Relais direct des requêtes `/v1/messages` vers l'API Anthropic | `false` |
| `PASSTHROUGH_MODEL_PREFIX` | Préfixe de modèle qui déclenche le passthrough | `claude` |
| `ANTHROPIC_API_KEY` | Clé d'API Anthropic (en-tête `x-api-key`), requise si le passthrough est actif | (aucun) |
| `ANTHROPIC_API_URL` | Racine de l'API Anthropic | `https://api.anthropic.com` |
| `ANTHROPIC_VERSION` | Valeur par défaut de l'en-tête `anthropic-version` | `2023-06-01` |
| `OTLP_ENABLED` | Export des traces vers un collecteur OTLP | `false` |
| `OTLP_ENDPOINT` | URL du collecteur OpenTelemetry | `http://127.0.0.1:4318/v1/traces` |
| `RUST_LOG` | Niveau de verbosité des journaux console | `info` |

Seule la clé d'API Albert n'a pas de valeur par défaut : sans elle, le proxy ne
peut pas s'authentifier. Les autres variables conviennent telles quelles à un
usage local, et les trois fonctions optionnelles (résilience aux quotas,
passthrough Anthropic, télémétrie) sont désactivées par défaut afin de préserver
le comportement historique.

**Mise à jour depuis une version antérieure : aucun ajout n'est nécessaire.** Un
fichier `.env` existant continue de fonctionner tel quel. Les variables de repli
par palier reprennent `ALBERT_FALLBACK_MODEL` quand elles sont absentes, et
`REASONING_POLICY` vaut `defaut`, qui n'ajoute rien à la requête envoyée à
Albert. Le routage et les requêtes sortantes sont donc identiques tant qu'on ne
touche à rien.

Deux comportements changent en revanche sans qu'aucune variable n'intervienne :
le raisonnement renvoyé par un modèle qui en produit est désormais relayé au
client, et les erreurs de `/v1/messages` portent leur vrai statut HTTP au lieu
d'un 502 uniforme.

Pour le passthrough Anthropic (routeur par modèle), voir la section correspondante sur
[la page Claude Code](clients/claude-code.md#passthrough-anthropic-routeur-par-modèle).

## Repli par palier de modèle

Le sélecteur de Claude Code ne propose que des modèles Claude. Sans passthrough,
chacun d'eux est redirigé vers un modèle Albert : `ALBERT_FALLBACK_MODEL` fixe
la destination commune, et les quatre variables `ALBERT_FALLBACK_HAIKU`,
`ALBERT_FALLBACK_SONNET`, `ALBERT_FALLBACK_OPUS` et `ALBERT_FALLBACK_FABLE`
permettent de la préciser palier par palier. Un palier non renseigné reprend la
destination commune, si bien qu'une configuration existante garde exactement son
comportement.

Distinguer les paliers a un intérêt concret : Claude Code n'envoie pas que sa
boucle principale sur `/v1/messages`. Les tâches de fond (titre de conversation,
résumé, compactage de l'historique) partent en Haiku. Les traiter avec le même
modèle lourd que la boucle principale consomme des jetons au moment où la
fenêtre TPM d'Albert est la plus tendue. Router Haiku vers `openweight-small`
suffit à les rendre presque gratuites.

La détection se fait par présence du nom de palier dans le nom du modèle, et non
par égalité : `claude-haiku-4-5-20251001` relève du palier Haiku. Un modèle
Claude qui ne nomme aucun palier connu prend `ALBERT_FALLBACK_MODEL`.

## Raisonnement

`REASONING_POLICY` décide de ce que le proxy demande à Albert en matière de
raisonnement, et les quatre variables `REASONING_*` par palier la précisent.

| Valeur | Effet |
|---|---|
| `defaut` | N'envoie rien, Albert applique le comportement du modèle |
| `client` | Suit le champ `thinking` de la requête Claude Code |
| `actif` | Force le raisonnement |
| `coupe` | Coupe le raisonnement |
| `herite` | Par palier seulement : reprend `REASONING_POLICY` |

Techniquement, `actif` et `coupe` posent `chat_template_kwargs.thinking` dans la
requête envoyée à Albert, alors que `defaut` n'ajoute rien du tout. Cette
distinction compte : relevé le 30 juillet 2026, `openweight-code-2` et
`openweight-large` acceptent ce champ, tandis que `openweight-medium` et
`openweight-small` le refusent par un 400 `chat_template is not supported for
Mistral tokenizers`. C'est pourquoi la politique se règle par palier, et pourquoi
la valeur par défaut reste `defaut` : router Haiku vers un modèle Mistral tout en
forçant le raisonnement globalement ferait échouer toutes les requêtes de fond.

Attention aux modèles Albert demandés nommément, par exemple depuis le sélecteur
de Claude Code : n'ayant pas de palier, ils prennent `REASONING_POLICY`. Régler
cette variable sur `actif` fait donc échouer une requête vers `openweight-small`
ou `openweight-medium`. La valeur `client` est plus sûre, le champ ne partant
alors que si le client l'a demandé.

Dans l'autre sens, le raisonnement renvoyé par Albert (champ `reasoning`, ou
`reasoning_content` selon le moteur) est relayé au client. Sur `/v1/messages` il
devient un bloc `thinking` placé devant la réponse, que Claude Code affiche. Sur
`/v1/chat/completions` il est transmis tel quel. Les réponses en flux le portent
aussi : `thinking_delta` côté Anthropic, chunk dédié placé avant le contenu côté
OpenAI, sous le nom de champ reçu d'Albert. Le raisonnement des tours
précédents n'est pas renvoyé à Albert : son API ne prévoit aucun champ pour le
recevoir, et c'est aussi la convention de l'API DeepSeek, qui écarte elle-même
le raisonnement qu'on lui renvoie.

## Traces OpenTelemetry (OTLP)

Quand `OTLP_ENABLED=true`, le proxy exporte ses traces vers un collecteur
OpenTelemetry (Grafana Alloy, Jaeger, collecteur OTel...) en HTTP/protobuf.

Chaque requête HTTP ouvre un span nommé d'après l'opération
(`POST /v1/messages`) ; l'appel au backend ouvre un span fils `albert_send`.
Les attributs suivent les conventions sémantiques OpenTelemetry
(`http.request.method`, `url.path`, `http.response.status_code`,
`gen_ai.request.model`) : les tableaux de bord HTTP standards les
reconnaissent sans configuration. Tous les événements de log émis pendant le
traitement s'y rattachent : pourcentage de contexte utilisé, corrections de
tool calls, retries 429. Une requête se lit alors comme une seule trace dans
le collecteur, au lieu de lignes de journal séparées.

Points de comportement à connaître :

- **Préfixe de span dans les logs console** : que l'export soit actif ou
  non, chaque ligne de log émise pendant une requête porte désormais le
  préfixe du span (`http{...}:`), qui distingue les requêtes concurrentes.
  C'est le seul changement de format des logs par rapport aux versions
  précédentes.
- **Verbosité de l'export indépendante de `RUST_LOG`** : l'export OTLP
  reste au niveau `info` même si la console est réduite (`RUST_LOG=warn`).
  Baisser la verbosité console ne coupe donc pas les traces.
- **Collecteur injoignable** : le proxy continue de servir normalement ;
  l'export échoue en arrière-plan et une erreur
  `BatchSpanProcessor.ExportError` apparaît dans les logs.
- **URL malformée** : le proxy démarre quand même, sans export, avec un
  avertissement au démarrage.
- **Extinction propre** : sur SIGINT (Ctrl-C) ou SIGTERM (`systemctl stop`),
  le serveur termine les requêtes en cours puis vide le tampon d'export,
  pour ne pas perdre les derniers spans.

## Délais (timeouts)

Le délai des appels à Albert se règle par `ALBERT_TIMEOUT_SECS`, en secondes,
avec 300 par défaut. Il borne une tentative et non la boucle de réessais : un
appel qui essuie des 429 peut donc dépasser ce délai au total.

Deux mesures expliquent cette valeur. D'abord, le temps mis par Albert à lire
un contexte croît beaucoup plus vite que sa taille : relevé le 30 juillet 2026,
un prompt inédit de 12 400 jetons coûte 6 secondes, un de 28 100 jetons en
coûte 71, et le même renvoyé aussitôt 0,4 seconde grâce au cache de préfixe
d'Albert. Les 120 secondes retenues jusque-là coupaient donc les conversations
devenues longues, avec une erreur de timeout que rien n'expliquait côté client.
Ensuite, Claude Code abandonne chaque tentative aux alentours de 300 secondes et
réémet sa requête : au-delà, le proxy attendrait une réponse dont plus personne
ne veut, tout en laissant partir une seconde requête qui reconsomme le quota.

Une valeur illisible, négative ou nulle est ignorée avec un avertissement, et le
défaut s'applique. Zéro en particulier ne désactive pas le délai, il le rendrait
immédiat.

Deux autres délais restent fixés en dur dans le code :

- **Lecture du corps d'une requête entrante** : 60 s, protection contre les
  clients "slow loris", sans limiter la durée des réponses en streaming.
- **Délai de grâce à l'arrêt** : 10 s après un signal d'arrêt, puis sortie
  forcée pour ne pas rester bloqué par une connexion en streaming.
