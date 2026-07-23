# Configuration du proxy

Créez un fichier `.env` dans le répertoire du binaire téléchargé. Un fichier `.env.example` est fourni comme exemple.

```bash
# Requis
ALBERT_API_KEY=votre_clé_api_ici

# Optionnel (valeurs par défaut)
PROXY_HOST=127.0.0.1
PROXY_PORT=8080
ALBERT_API_URL=https://albert.api.etalab.gouv.fr/v1

# Résilience face aux 429 (rate-limit) : retry avec backoff
# adaptatif et cooldown sur les quotas longs (RPD/TPD).
# Défaut si absent : false (une seule tentative, erreur remontée au client).
RETRY_ENABLED=false

# Export des traces vers un collecteur OpenTelemetry (OTLP).
# Défaut si absent : false (logs console seuls, comportement historique).
OTLP_ENABLED=false
OTLP_ENDPOINT=http://127.0.0.1:4318/v1/traces
```

Pour le passthrough Anthropic (routeur par modèle), voir la section correspondante sur
[la page Claude Code](clients/claude-code.md#passthrough-anthropic-routeur-par-modèle).

## Traces OpenTelemetry (OTLP)

Quand `OTLP_ENABLED=true`, le proxy exporte ses traces vers un collecteur
OpenTelemetry (Grafana Alloy, Jaeger, collecteur OTel...) en HTTP/protobuf.

Chaque requête HTTP ouvre un span nommé d'après l'opération
(`POST /v1/messages`) ; l'appel au backend ouvre un span fils `albert_send`.
Les attributs suivent les conventions sémantiques OpenTelemetry
(`http.request.method`, `url.path`, `http.response.status_code`,
`gen_ai.request.model`) : les dashboards HTTP standards les reconnaissent
sans configuration. Tous les événements de log émis pendant le traitement
s'y rattachent : pourcentage de contexte utilisé, corrections de tool calls,
retries 429. Une requête se lit alors comme une seule trace dans le
collecteur, au lieu de lignes de log séparées.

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

Trois délais sont fixés en dur dans le code (constantes), non configurables par
variable d'environnement :

- **Requête vers Albert** : 120 s (`ALBERT_TIMEOUT_SECS`).
- **Lecture du corps d'une requête entrante** : 60 s, protection contre les
  clients "slow loris", sans limiter la durée des réponses en streaming.
- **Délai de grâce à l'arrêt** : 10 s après un signal d'arrêt, puis sortie
  forcée pour ne pas rester bloqué par une connexion en streaming.
