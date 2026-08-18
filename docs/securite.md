# Fiche de sécurité - llm-proxy

**Date de mise à jour :** 2026-08-18
**Version :** 0.8.0
**Référentiel :** Guide ANSSI de développement sécurisé

llm-proxy est un exécutable Rust unique qui tourne sur le poste ou le serveur
de l'utilisateur. Il reçoit des requêtes au format OpenAI ou Anthropic, les
adapte, les relaie vers l'API Albert de l'État et renvoie la réponse. Il détient
la clé Albert pour que les agents et les CLI branchés dessus n'aient pas à la
porter.

## Surface d'attaque

### Écoute réseau

- **Adresse par défaut :** `127.0.0.1:8080`, réglable par `PROXY_HOST` et
  `PROXY_PORT`
- **Protocole :** HTTP en clair. Le proxy ne termine aucun TLS : l'ouvrir
  au-delà de la boucle locale suppose un reverse proxy TLS devant lui
- **Routes de l'API :** `POST /v1/chat/completions`, `POST /v1/responses`,
  `POST /v1/messages`, `POST /v1/messages/count_tokens`, `GET /v1/models`,
  `GET /api/v1/models`
- **Limite de corps :** 2 Mo, au-delà desquels la requête reçoit un 413
- **Délai de lecture du corps :** borné, contre les requêtes lentes de type
  slow loris. La réponse, elle, n'est pas bornée, un flux SSE devant pouvoir
  durer

### Absence d'authentification cliente

Le proxy **ne vérifie aucune identité entrante**. Toute requête qui atteint le
port est servie avec la clé Albert de l'exploitant, quel que soit l'en-tête
`Authorization` que le client envoie. C'est le point de vigilance principal :

- l'écoute par défaut sur la boucle locale limite l'usage aux processus de la
  machine ;
- `PROXY_HOST=0.0.0.0` ouvre la clé à tout le réseau accessible et demande donc
  un contrôle d'accès en amont (reverse proxy authentifiant, filtrage réseau).

### Destinations sortantes

- **API Albert** (`ALBERT_API_URL`, par défaut
  `https://albert.api.etalab.gouv.fr/v1`), en HTTPS par rustls, certificats
  vérifiés contre le magasin du système. Endpoints appelés :
  `/v1/chat/completions` et `/v1/models`. Clé transmise en en-tête
  `Authorization: Bearer`, jamais dans l'URL
- **API Anthropic** (`https://api.anthropic.com`), seulement si
  `PASSTHROUGH_ENABLED=true` et qu'une clé `ANTHROPIC_API_KEY` est fournie. Clé
  transmise en en-tête `x-api-key`
- **Collecteur OpenTelemetry** (`OTLP_ENDPOINT`), seulement si
  `OTLP_ENABLED=true`, désactivé par défaut
- **Aucun CDN, aucune télémétrie vers un tiers, aucune mise à jour automatique**

### Pages locales

La page d'état (`/`), son JSON (`/status`) et le bac à sable (`/chat`) ne sont
montés que si
`STATUS_ENABLED=true`, désactivé par défaut. Même montés, ils **refusent tout
pair qui n'est pas sur l'interface locale** (403), y compris quand `PROXY_HOST`
ouvre l'écoute sur le réseau. Leurs ressources (style, scripts) sont embarquées
dans le binaire, aucune n'est chargée depuis un CDN.

### CORS

Les routes de l'API portent un CORS permissif (origine, méthodes et en-têtes
libres), sans credentials : il permet à un widget web local d'appeler le proxy
quand Albert n'émet aucun en-tête CORS. Les routes des pages locales en sont
délibérément exclues, pour qu'une page tierce ouverte dans le navigateur ne
puisse pas lire l'état du proxy.

### Stockage

- **Clés :** dans le fichier `.env` lu au démarrage, ou dans les variables
  d'environnement du service
- **Le proxy n'écrit aucun fichier** : ni historique, ni cache, ni journal sur
  disque. Les traces partent sur la sortie standard, que systemd ou le terminal
  recueille
- **Aucune conversation n'est conservée** : les messages transitent en mémoire
  le temps de la requête

## Modèle de menaces

| Menace | Mesure |
|--------|--------|
| Usage de la clé Albert par un tiers | Écoute sur la boucle locale par défaut. Au-delà, le contrôle d'accès relève de l'infrastructure d'accueil, le proxy n'en offre pas. |
| Lecture de l'état du proxy par une page web tierce | Pages d'état et bac à sable désactivés par défaut, réservés à l'interface locale, et exclus du CORS permissif. |
| Interception réseau vers Albert | HTTPS avec vérification des certificats. Clé en en-tête, jamais dans l'URL ni dans les journaux. |
| Requête entrante volumineuse | Corps borné à 2 Mo, réponse 413 au-delà. |
| Connexion lente maintenue ouverte (slow loris) | Délai de lecture du corps de la requête, arrêt gracieux avec délai de grâce. |
| Backend qui ne répond pas | Délai d'attente sur les appels Albert (`ALBERT_TIMEOUT_SECS`, 300 s par défaut). |
| Abus de quota et 429 en cascade | Classification des 429 par nature (RPM, TPM, RPD, TPD), lecture du `Retry-After`, temporisation exponentielle, cooldown par modèle, abandon plutôt que réessai quand la limite est journalière. |
| Réponse Albert malformée | Analyse structurelle avant exploitation, erreur lisible plutôt que panique. |
| Compromission par une dépendance | Dix-neuf dépendances directes, toutes largement utilisées dans l'écosystème Rust (axum, tokio, reqwest, serde). Aucune dépendance JavaScript distante. |

## Pratiques de développement

- **Langage :** Rust, sans `unsafe` dans le code du projet
- **Tests :** 345 tests, exécutés à chaque étape de développement
- **Pas de code dynamique** : aucune évaluation de chaîne, côté serveur comme
  dans les pages locales, où les réponses de modèle sont insérées par
  `textContent` et jamais interprétées comme du balisage
- **Déploiement :** un exécutable unique, sans répertoire de ressources à
  installer ni à protéger
- **Secrets :** la clé n'apparaît ni dans les journaux, ni dans les URL, ni
  dans la page d'état

## Conformité RGPD

- Aucun appel réseau en dehors du backend configuré par l'utilisateur, et de
  l'API Anthropic si le passthrough est activé
- API souveraine hébergée en France (DINUM)
- Pas de compte, pas de cookie, pas de collecte
- Aucune conservation des échanges, ni en mémoire au-delà de la requête, ni sur
  disque

Pour signaler une vulnérabilité, ouvrez un ticket sur la forge :
<https://codeberg.org/jbousquie/llm-proxy/issues>
