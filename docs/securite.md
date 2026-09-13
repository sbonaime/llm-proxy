# Fiche de sécurité - llm-proxy

**Date de mise à jour :** 19/08/2026
**Version :** 0.8.0
**Référentiel :** recommandations de l'ANSSI, guide ANSSI-PA-102
"Recommandations de sécurité pour un système d'IA générative" (29 avril 2024).
Auto-évaluation, sans revue externe ni audit.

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
  `POST /v1/messages`, `POST /v1/messages/count_tokens`,
  `POST /v1/audio/transcriptions`, `GET /v1/models`, `GET /api/v1/models`,
  `GET /v1/me/info`, `GET /v1/me/usage`, `GET /proxy/attente`,
  `POST /v1/embeddings`, `POST /v1/rerank`. Les pages locales ci-dessous n'en
  font pas partie et relèvent d'un autre régime
- **Routes du compte :** `/v1/collections`, `/v1/documents` et `/v1/chunks`
  en toutes méthodes, `POST /v1/search`. Jeton exigé comme sur l'API, pas de
  CORS, refus (403) de toute requête portant `Origin`, clé du proxy relayée,
  25 Mo au plus. Quiconque atteint le port peut lire et modifier les
  collections du compte
- **Données de compte exposées :** `/v1/me/info` et `/v1/me/usage` relaient la
  réponse d'Albert sans la filtrer, avec la clé du proxy. Adresse électronique
  du titulaire, quotas et coûts sont donc lisibles par quiconque atteint le
  port et par toute page ouverte dans le navigateur, ces routes portant le
  CORS permissif. À peser si le proxy dépasse la boucle locale
- **Envoi de fichiers :** `/v1/audio/transcriptions` accepte un fichier audio et
  le relaie à Albert avec la clé du proxy. Comme les autres routes de l'API,
  elle porte le CORS permissif : une page ouverte dans le navigateur peut donc
  faire transcrire un fichier sur le compte de l'exploitant
- **Limite de corps :** 2 Mo, au-delà desquels la requête reçoit un 413.
  `/v1/audio/transcriptions` et les routes du compte ont leur propre plafond,
  25 Mo. Le corps y est mis en mémoire avant d'être relayé
- **Délai de lecture du corps :** borné, contre les requêtes lentes de type
  slow loris. La réponse, elle, n'est pas bornée, un flux SSE devant pouvoir
  durer

### Absence d'authentification cliente

Sans `PROXY_API_KEY`, le proxy **ne vérifie aucune identité entrante** : toute
requête qui atteint le port est servie avec la clé Albert de l'exploitant, quel
que soit l'en-tête `Authorization` que le client envoie. C'est le point de
vigilance principal :

- l'écoute par défaut sur la boucle locale limite l'usage aux processus de la
  machine ;
- `PROXY_HOST=0.0.0.0` ouvre la clé à tout le réseau accessible et demande donc
  un contrôle d'accès. C'est possible, mais ce n'est pas le cas prévu : le
  proxy est conçu pour un poste, une personne et ses agents ;
- `PROXY_API_KEY` en pose un dans le proxy : les routes de l'API réclament ce
  jeton, en `Authorization: Bearer` ou en `x-api-key` et répondent 401 sinon.
  Les pairs de la boucle locale passent sans. C'est un secret unique, sans
  identité par poste : distinguer les appelants demande toujours un reverse
  proxy authentifiant.

### Destinations sortantes

- **API Albert** (`ALBERT_API_URL`, par défaut
  `https://albert.api.etalab.gouv.fr/v1`), en HTTPS par rustls, certificats
  vérifiés contre le magasin du système. Endpoints appelés :
  `/v1/chat/completions`, `/v1/models`, `/v1/audio/transcriptions` et les deux
  routes de compte. Clé transmise en en-tête `Authorization: Bearer`, jamais
  dans l'URL
- **API Anthropic** (`https://api.anthropic.com`), seulement si
  `PASSTHROUGH_ENABLED=true` et qu'une clé `ANTHROPIC_API_KEY` est fournie. Clé
  transmise en en-tête `x-api-key`
- **Collecteur OpenTelemetry** (`OTLP_ENDPOINT`), seulement si
  `OTLP_ENABLED=true`, désactivé par défaut
- **La forge Codeberg** (`https://codeberg.org/api/v1/repos/.../releases/latest`),
  uniquement quand quelqu'un clique sur le bouton *màj* d'une page locale, puis
  confirme : le bouton annonce d'abord ce que la forge apprendra et l'appel ne
  part qu'après un accord explicite, redemandé à chaque vérification.
  Requête `GET` anonyme, sans jeton ni identifiant, `User-Agent` réduit à
  `llm-proxy` : la forge n'apprend ni la version installée ni l'usage qui en est
  fait, la comparaison se faisant dans le proxy. Aucun appel au démarrage ni sur
  minuterie et le proxy ne se met pas à jour lui-même : il signale, l'installation
  reste manuelle

- **Aucun CDN, aucune télémétrie vers un tiers, aucune mise à jour automatique**

Sur un réseau filtré, ces destinations passent par le proxy sortant que désigne
`HTTPS_PROXY`, variable lue par le client HTTP. Non vérifié sur un vrai proxy
CONNECT. Ses identifiants vivent dans le `.env` comme la clé Albert, et
appellent les mêmes droits de fichier, `chmod 600`.

### Pages locales

Le proxy sert deux familles de routes, qui n'ont ni le même public ni les mêmes
protections.

| | Routes de l'API | Pages locales |
|---|---|---|
| Lesquelles | `/v1/chat/completions`, `/v1/responses`, `/v1/messages`, `/v1/messages/count_tokens`, `/v1/audio/transcriptions`, `/v1/models`, `/api/v1/models`, `/v1/me/info`, `/v1/me/usage`, `/proxy/attente`, `/v1/embeddings`, `/v1/rerank` ; routes du compte `/v1/collections`, `/v1/documents`, `/v1/chunks`, `/v1/search` | `/`, `/status`, `/chat`, `/log`, `/journal`, `/maj` |
| Public | les clients CLI et les agents | un navigateur, sur la machine elle-même |
| Montées | toujours | seulement si `STATUS_ENABLED=true` |
| Pair accepté | selon `PROXY_HOST` | interface locale uniquement, 403 sinon |
| Jeton | `PROXY_API_KEY`, 401 sinon | aucun |
| CORS | permissif, sauf routes du compte | aucun |

`STATUS_ENABLED` vaut `false` par défaut : sur une installation qui n'y touche
pas, les pages locales ne sont pas montées du tout et répondent 404 comme
n'importe quel chemin inconnu. Montées, elles **refusent tout pair qui n'est pas
sur l'interface locale** (403), y compris quand `PROXY_HOST` ouvre l'écoute sur
le réseau et restent en lecture seule : aucune n'agit sur le proxy. Leurs
ressources (style, scripts) sont embarquées dans le binaire, aucune n'est
chargée depuis un CDN.

Ajouter une page locale n'ajoute donc rien à la surface exposée aux clients : il
n'y a rien à reconfigurer côté agent et rien de plus à atteindre depuis le
réseau.

### CORS

Les routes de l'API portent un CORS permissif (origine, méthodes et en-têtes
libres), sans credentials : il permet à un widget web local d'appeler le proxy
quand Albert n'émet aucun en-tête CORS. Les routes des pages locales en sont
délibérément exclues, pour qu'une page tierce ouverte dans le navigateur ne
puisse pas lire l'état du proxy.

Les routes du compte (`/v1/collections`, `/v1/documents`, `/v1/chunks`,
`/v1/search`) n'ont pas de CORS et refusent toute requête portant `Origin` :
une page tierce ne peut ni lire ni modifier les collections.

### Stockage

- **Clés :** dans le fichier `.env` lu au démarrage ou dans les variables
  d'environnement du service
- **`etat.json`**, à côté du `.env` : les compteurs de la page d'état. Aucune
  conversation ni clé, seulement les noms de clients (`User-Agent` abrégé) déjà
  présents dans le journal
- **`cache-relais/`**, à côté du `.env` : les embeddings et rerank déjà servis,
  corps de requête et réponse d'Albert, 5 000 entrées au plus. Il contient les
  textes envoyés aux embeddings : à protéger comme le journal. Le supprimer le
  vide
- Ni historique de conversation ni journal sur disque : les traces partent sur
  la sortie standard
- **Aucune conversation n'est conservée** : les messages transitent en mémoire
  le temps de la requête
- **Les 300 dernières lignes de journal restent en mémoire**, pour la page
  `/log` qui les sert sur `/journal`. Ce tampon est borné en nombre de lignes et
  en longueur (1000 caractères), il disparaît à l'arrêt du proxy et son niveau
  est figé à `info` indépendamment de `RUST_LOG` : au-delà de `info`, le proxy
  journalise les requêtes et les réponses brutes, c'est-à-dire les
  conversations, qui ne doivent pas atteindre une route HTTP

## Modèle de menaces

| Menace | Mesure |
|--------|--------|
| Usage de la clé Albert par un tiers | Écoute sur la boucle locale par défaut. Au-delà, le contrôle d'accès relève de l'infrastructure d'accueil, le proxy n'en offre pas. |
| Lecture de l'état du proxy par une page web tierce | Pages locales désactivées par défaut, réservées à l'interface locale et exclues du CORS permissif. |
| Écriture dans les collections par une page web tierce | Routes du compte sans CORS, toute requête portant `Origin` refusée (403). |
| Chemin qui sort des routes relayées | Tout chemin contenant `..`, en clair ou encodé, refusé (400). |
| Fuite d'une conversation par la page de journal | Le tampon servi sur `/journal` est figé au niveau `info`, quel que soit `RUST_LOG`. Les corps de requête et de réponse ne sont journalisés qu'en `trace`, qui ne l'alimente jamais et reste dans le terminal. |
| Divulgation à un tiers lors d'une vérification de version | Requête anonyme vers la forge, au clic puis confirmation explicite, jamais au démarrage ni sur minuterie. Rien n'est transmis hormis l'adresse IP publique, inhérente à toute requête web. Route absente si `STATUS_ENABLED=false`. |
| Interception réseau vers Albert | HTTPS avec vérification des certificats. Clé en en-tête, jamais dans l'URL ni dans les journaux. |
| Requête entrante volumineuse | Corps borné à 2 Mo, 25 Mo pour l'audio et les routes du compte, réponse 413 au-delà. |
| Connexion lente maintenue ouverte (slow loris) | Délai de lecture du corps de la requête, arrêt gracieux avec délai de grâce. |
| Backend qui ne répond pas | Délai d'attente sur les appels Albert (`ALBERT_TIMEOUT_SECS`, 300 s par défaut). |
| Abus de quota et 429 en cascade | Classification des 429 par nature (RPM, TPM, RPD, TPD), lecture du `Retry-After`, temporisation exponentielle, cooldown par modèle, abandon plutôt que réessai quand la limite est journalière. |
| Réponse backend non conforme | Analyse structurelle avant exploitation, erreur lisible plutôt que panique. |
| Compromission par une dépendance | Dix-neuf dépendances directes, toutes largement utilisées dans l'écosystème Rust (axum, tokio, reqwest, serde). Aucune dépendance JavaScript distante. |

## Pratiques de développement

- **Langage :** Rust, sans `unsafe` dans le code du projet
- **Tests :** 358 tests, exécutés à chaque étape de développement
- **Pas de code dynamique** : aucune évaluation de chaîne, côté serveur comme
  dans les pages locales, où les réponses de modèle sont insérées par
  `textContent` et jamais interprétées comme du balisage
- **Déploiement :** un exécutable unique, sans répertoire de ressources à
  installer ni à protéger
- **Secrets :** la clé n'apparaît ni dans les journaux ni dans les URL ni
  dans la page d'état

## Conformité RGPD

- Aucun appel réseau en dehors du backend configuré par l'utilisateur, de
  l'API Anthropic si le passthrough est activé et de la forge quand
  l'utilisateur clique sur le bouton de vérification de version
- API souveraine hébergée en France (DINUM)
- Pas de compte, pas de cookie, pas de collecte
- **Vérification de version** : c'est le seul appel vers un tiers qui ne soit
  pas un backend d'IA et il mérite d'être traité à part. Le proxy ne transmet
  rien à la forge : requête `GET` anonyme, sans jeton, sans identifiant, sans
  paramètre, `User-Agent` réduit à `llm-proxy` et la comparaison de versions se
  fait dans le proxy. Reste ce que toute requête web révèle par construction,
  l'adresse IP publique de la machine, ici auprès de Codeberg e.V., association
  allemande. D'où le déclenchement au clic suivi d'une confirmation et lui
  seul : la question annonce ce qui sera visible et n'est jamais mémorisée, une
  installation qui n'accepte jamais ne contacte jamais la forge, et
  `STATUS_ENABLED=false` retire la route entièrement
- Aucune conservation des conversations : ni en mémoire au-delà de la requête ni
  sur disque. Seuls les textes des embeddings et du rerank restent, dans le
  cache. Le tampon de journal en mémoire ne porte pas de contenu de message :
  il est figé au niveau `info`, où le proxy ne journalise que des compteurs, des
  noms de modèles et des tailles

## Auto-évaluation ANSSI-PA-102

[Le guide](https://messervices.cyber.gouv.fr/documents-guides/Recommandations_de_s%C3%A9curit%C3%A9_pour_un_syst%C3%A8me_d_IA_g%C3%A9n%C3%A9rative.pdf)
vise un système d'IA générative complet, de l'entraînement à
l'exploitation. Le proxy n'est qu'une passerelle placée devant un système tiers,
l'API Albert : il n'entraîne, n'héberge et ne sert aucun modèle. Le tableau ne
retient donc que les recommandations sur lesquelles il a prise ou qu'il déplace
vers quelqu'un d'autre.

| Reco | Statut | Ce qu'il en est |
|------|--------|-----------------|
| R3 Confiance dans les bibliothèques externes | Partielle | Dix-neuf dépendances directes, toutes courantes, versions figées par `Cargo.lock` versionné. Aucun audit automatisé de vulnérabilités, faute d'intégration continue. |
| R5 Principes DevSecOps | Partielle | Suite de tests exécutée à chaque étape, revue par paires sur un dépôt partagé. Pas de chaîne d'intégration continue, donc pas de contrôle automatique avant fusion. |
| R7 Confidentialité des données dès la conception | Couverte | Aucune conversation conservée : les échanges vivent en mémoire le temps de la requête. Sur disque, les compteurs et le cache des embeddings, qui garde les textes vectorisés. |
| R8 Besoin d'en connaître | Couverte | Le proxy ne lit pas le contenu des échanges, il adapte des enveloppes. La clé reste chez lui et n'est jamais renvoyée au client. |
| R9 Pas d'usage automatisé pour des actions critiques | Côté client | Le proxy sert des agents qui exécutent des commandes. La décision d'exécuter appartient au client et à son mode d'approbation, pas au proxy. |
| R10 Accès à privilèges maîtrisés | Partielle | Clé unique dans un `.env` ou dans les variables du service. Aucun rôle, aucune distinction d'appelant : le proxy n'authentifie pas ses clients. |
| R13 Passerelle sécurisée si exposition Internet | Hors périmètre assumé | Le proxy est conçu pour la boucle locale, sans TLS ni contrôle d'accès. L'exposer suppose une passerelle en amont, qu'il ne fournit pas. |
| R20 Intégrité des fichiers du système | Partielle | Exécutable unique sans ressource externe, archives de version accompagnées d'un `SHA256SUMS`. Pas de signature cryptographique. |
| R22 Chaîne de déploiement sécurisée | Partielle | Publication scriptée depuis une version taguée, empreintes publiées. Compilation sur poste de développement, non reproductible. |
| R23 Audit de sécurité avant production | Non couverte | Aucune revue externe. Ce document en tient lieu, à ses limites près. |
| R24 Tests fonctionnels avant production | Couverte | 358 tests, plus des tests de bout en bout par client documentés dans `docs/tests.md`. |
| R25 Filtrage des entrées et des sorties | Non couverte | Le proxy borne la taille (2 Mo) et valide la structure JSON, mais ne filtre aucun contenu : ni les requêtes ni les réponses du modèle. Ce n'est pas son rôle. |
| R26 Interactions maîtrisées avec les applications métier | Partielle | Deux backends seulement, Albert et le passthrough Anthropic, tous deux déclarés en configuration, plus la forge sur demande explicite pour la vérification de version. Aucune destination découverte à l'exécution. |
| R27 Limiter les actions automatiques sur entrées non maîtrisées | Côté client, à connaître | Le proxy répare les appels d'outils malformés du modèle, donc il rend exécutable ce qui ne l'était pas. Le garde-fou reste entièrement chez le client. |
| R29 Journalisation des traitements | Partielle | Chaque requête est tracée, avec compteurs et corrections appliquées et exportable en OTLP. Rien n'est écrit sur disque par le proxy lui-même : la conservation revient à systemd ou au collecteur. Les 300 dernières lignes restent en mémoire pour la page `/log`, au niveau `info` et sans contenu de message. |
| R30 à R32 Contrôle du code généré par IA | Côté utilisateur | Le proxy sert des agents de développement : ces trois recommandations visent précisément ses utilisateurs, pas lui. |
| R33 Durcissement des services grand public | Hors périmètre | Outil de poste de travail, jamais destiné à un service exposé au public. |
| R34 Pas d'IA générative publique sur données sensibles | Favorisée | Le backend par défaut est Albert, API souveraine hébergée en France. |

Les recommandations R1, R2, R4, R6, R11, R12, R14 à R19, R21, R28 et R35 portent
sur l'entraînement, l'hébergement et l'exploitation d'un système d'IA. Le proxy
n'en assure aucun : elles relèvent d'Albert et de l'infrastructure d'accueil.

Pour signaler une vulnérabilité, ouvrez un ticket sur la forge :
<https://codeberg.org/jbousquie/llm-proxy/issues>
