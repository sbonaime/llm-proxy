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

Pour le passthrough Anthropic (routeur par modèle), voir la section correspondante sur
[la page Claude Code](clients/claude-code.md#passthrough-anthropic-routeur-par-modèle).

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
