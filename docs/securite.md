# Fiche de sécurité - llm-proxy

**Date de mise à jour :** 01/11/2026
**Version :** 0.26.0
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
- **Protocole :** HTTP en clair, sans TLS : ouvrir le proxy au-delà de la
  boucle locale suppose un reverse proxy TLS devant lui
- **Routes de l'API :** `POST /v1/chat/completions`, `POST /v1/responses`,
  `POST /v1/messages`, `POST /v1/messages/count_tokens`,
  `POST /v1/audio/transcriptions`, `GET /v1/models`, `GET /api/v1/models`,
  `GET /v1/me/info`, `GET /v1/me/usage`, `GET /proxy/attente`,
  `POST /v1/embeddings`, `POST /v1/rerank`. Les pages locales ci-dessous n'en
  font pas partie et relèvent d'un autre régime
- **Routes du compte :** `/v1/collections`, `/v1/documents` et `/v1/chunks`
  en toutes méthodes, `POST /v1/search`. Jeton exigé comme sur l'API, pas de
  CORS, refus (403) de toute requête portant `Origin`, clé du proxy relayée,
  25 Mo au plus (2 Mo pour `/v1/search`). Quiconque atteint le port peut lire
  et modifier les collections du compte
- **Données de compte exposées :** `/v1/me/info` et `/v1/me/usage` relaient la
  réponse d'Albert sans la filtrer, avec la clé du proxy. Quiconque atteint le
  port peut donc lire l'adresse électronique du titulaire, les quotas et les
  coûts, comme toute page ouverte dans le navigateur, puisque ces routes portent
  le CORS permissif. À peser si le proxy dépasse la boucle locale
- **Envoi de fichiers :** `/v1/audio/transcriptions` accepte un fichier audio et
  le relaie à Albert avec la clé du proxy. Comme les autres routes de l'API,
  elle porte le CORS permissif : une page ouverte dans le navigateur peut donc
  faire transcrire un fichier sur le compte de l'exploitant
- **Limite de corps :** 25 Mo sur les routes de l'API et du compte, 2 Mo sur
  `/v1/search`, au-delà desquels le proxy répond 413. Le proxy met le corps en
  mémoire avant de le relayer
- **Délai de lecture du corps :** borné, contre les requêtes lentes de type
  slow loris. La réponse n'a pas de borne : un flux SSE doit pouvoir durer

### Absence d'authentification cliente

Sans `PROXY_API_KEY`, le proxy **ne vérifie aucune identité entrante** : il
sert toute requête qui atteint le port avec la clé Albert de l'exploitant, quel
que soit l'en-tête `Authorization` du client. C'est le point de vigilance
principal :

- l'écoute par défaut sur la boucle locale limite l'usage aux processus de la
  machine ;
- `PROXY_HOST=0.0.0.0` ouvre la clé à tout le réseau accessible et demande donc
  un contrôle d'accès. Possible, mais hors de l'usage prévu : un poste, une
  personne et ses agents ;
- `PROXY_API_KEY` en pose un dans le proxy : les routes de l'API exigent ce
  jeton (`Authorization: Bearer` ou `x-api-key`) et répondent 401 sinon.
  Les pairs de la boucle locale passent sans. C'est un secret unique, sans
  identité par poste : distinguer les appelants demande toujours un reverse
  proxy authentifiant ;
- **derrière un reverse proxy installé sur la même machine, toute requête
  arrive de la boucle locale** : `PROXY_API_KEY` ne protège plus rien et les
  pages locales deviennent joignables depuis le réseau. Ce reverse proxy doit
  alors authentifier lui-même et ne pas relayer les pages locales.

### Destinations sortantes

- **API Albert** (`ALBERT_API_URL`, par défaut
  `https://albert.api.etalab.gouv.fr/v1`), en HTTPS par rustls, certificats
  vérifiés contre le magasin du système. Routes appelées :
  `/v1/chat/completions`, `/v1/models`, `/v1/audio/transcriptions`,
  `/v1/embeddings`, `/v1/rerank`, `/v1/search`, `/v1/collections`,
  `/v1/documents`, `/v1/chunks`, puis `/v1/me/info` et `/v1/me/usage` pour les
  quotas. Clé transmise en en-tête `Authorization: Bearer`, jamais dans l'URL
- **API Anthropic** (`https://api.anthropic.com`), seulement si
  `PASSTHROUGH_ENABLED=true` et qu'une clé `ANTHROPIC_API_KEY` est fournie. Clé
  transmise en en-tête `x-api-key`
- **Collecteur OpenTelemetry** (`OTLP_ENDPOINT`), seulement si
  `OTLP_ENABLED=true`, désactivé par défaut
- **La forge Codeberg** (`https://codeberg.org/api/v1/repos/.../releases/latest`),
  uniquement quand quelqu'un clique sur le bouton *màj* d'une page locale puis
  confirme. Le bouton annonce d'abord ce que la forge apprendra et redemande
  l'accord à chaque vérification. Requête `GET` anonyme, sans jeton,
  identifiant ni paramètre, `User-Agent` réduit à `llm-proxy` : la forge
  n'apprend ni la version installée ni l'usage qui en est fait, puisque le proxy
  compare les versions lui-même. Aucun appel au démarrage ni sur minuterie. Le
  proxy signale une nouvelle version sans se mettre à jour : l'installation
  reste manuelle

- **Aucun CDN, aucune télémétrie vers un tiers, aucune mise à jour automatique**

Sur un réseau filtré, le client HTTP joint ces destinations par le proxy
sortant que désigne `HTTPS_PROXY`. Non vérifié sur un vrai proxy CONNECT. Ses
identifiants vivent dans le `.env` comme la clé Albert et demandent les mêmes
droits de fichier, `chmod 600`.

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

`STATUS_ENABLED` vaut `false` par défaut : le proxy ne monte alors pas les
pages locales, qui répondent 404 comme tout chemin inconnu. Montées, elles
**refusent tout pair qui n'est pas sur l'interface locale** (403), même quand
`PROXY_HOST` ouvre l'écoute sur le réseau, sauf derrière un reverse proxy local
(voir "Absence d'authentification cliente"). Elles restent en lecture seule :
aucune n'agit sur le proxy. Le binaire embarque leurs ressources (style,
scripts) : aucune ne vient d'un CDN.

Une page locale de plus n'élargit donc pas la surface exposée aux clients : rien
à reconfigurer côté agent, rien de plus à atteindre depuis le réseau.

### CORS

Les routes de l'API portent un CORS permissif (origine, méthodes et en-têtes
libres), sans credentials : un widget web local peut ainsi appeler le proxy,
alors qu'Albert n'émet aucun en-tête CORS. Les pages locales n'en ont pas, pour
qu'une page tierce ouverte dans le navigateur ne puisse pas lire l'état du
proxy.

Les routes du compte (`/v1/collections`, `/v1/documents`, `/v1/chunks`,
`/v1/search`) n'ont pas de CORS et refusent toute requête portant `Origin` :
une page tierce ne peut ni lire ni modifier les collections.

### Stockage

- **Clés :** dans le fichier `.env` lu au démarrage ou dans les variables
  d'environnement du service. Le `.env` est à protéger en `chmod 600` :
  l'installeur Linux le crée ainsi, un `.env` posé à la main reste à régler.
  Sous Windows, ranger le dossier du proxy dans le profil de l'utilisateur
  (`%USERPROFILE%`) : à la racine d'un disque, comme dans `C:\llm-proxy`, les
  autres comptes de la machine peuvent lire et modifier son contenu, `.env` et
  binaire compris. Avec `ALBERT_API_KEY_CRYPT=true` (désactivé par défaut),
  le proxy réécrit la clé Albert encodée dans le `.env` : elle échappe à un
  scan qui cherche `sk-...`, pas à un programme qui rejoue son décodage ou
  lance `llm-proxy --key`. La réécriture remplace le fichier : ses droits de
  base sont recopiés, mais pas son propriétaire, son groupe ni des droits
  Windows posés sur le seul `.env`
- **`etat.json`**, à côté du `.env`, seulement avec `ETAT_PERSISTANT=true`
  (désactivé par défaut) : les compteurs de la page d'état. Aucune
  conversation ni clé, seulement les noms de clients (`User-Agent` abrégé) déjà
  présents dans le journal
- **`fenetre.json`**, à côté du `.env` : la minute de quota en cours (noms de
  modèles, horodatages, jetons), écrite à l'arrêt, reprise au démarrage si elle
  a moins de 60 s, puis effacée
- **`cache-relais/`**, à côté du `.env` : les embeddings et rerank déjà servis,
  corps de requête et réponse d'Albert, 5 000 entrées au plus. Il contient les
  textes envoyés aux embeddings : à protéger comme le journal. Le supprimer le
  vide
- **Aucune conversation n'est conservée** : les messages transitent en mémoire
  le temps de la requête. Pas de journal sur disque : les traces partent sur la
  sortie standard
- **Les 300 dernières lignes de journal restent en mémoire**, pour la page
  `/log` qui les sert sur `/journal`. Ce tampon coupe aussi chaque ligne à 1000
  caractères et disparaît à l'arrêt du proxy. Son niveau reste figé à `info`,
  quel que soit `RUST_LOG` : au-delà, le proxy journalise les requêtes et les
  réponses brutes, donc les conversations, qui ne doivent pas atteindre une
  route HTTP. Au niveau `info`, une erreur garde pourtant des extraits : 400
  caractères au plus du corps d'erreur d'Albert (qui recopie parfois la
  requête) et 200 caractères d'une réponse illisible du modèle. Ces extraits
  peuvent contenir un bout de conversation et atteignent `/journal`

## Modèle de menaces

| Menace | Mesure |
|--------|--------|
| Usage de la clé Albert par un tiers | Écoute sur la boucle locale par défaut. Au-delà, `PROXY_API_KEY` exige un jeton partagé des pairs distants, inopérant derrière un reverse proxy local : le contrôle d'accès relève alors de l'infrastructure d'accueil. |
| Lecture de l'état du proxy par une page web tierce | Pages locales désactivées par défaut, réservées à l'interface locale et exclues du CORS permissif. |
| Écriture dans les collections par une page web tierce | Routes du compte sans CORS, toute requête portant `Origin` refusée (403). |
| Chemin qui sort des routes relayées | Tout chemin contenant `..`, en clair ou encodé, refusé (400). |
| Fuite d'une conversation par la page de journal | Le tampon servi sur `/journal` est figé au niveau `info`, quel que soit `RUST_LOG`. Les corps de requête et de réponse ne sont journalisés qu'en `trace`, qui ne l'alimente jamais et reste dans le terminal. Seuls les messages d'erreur y portent un court extrait, 400 caractères au plus. |
| Divulgation à un tiers lors d'une vérification de version | Requête anonyme vers la forge, au clic puis confirmation explicite, jamais au démarrage ni sur minuterie. La forge ne reçoit que l'adresse IP publique, inhérente à toute requête web. Route absente si `STATUS_ENABLED=false`. |
| Interception réseau vers Albert | HTTPS avec vérification des certificats. Clé en en-tête, jamais dans l'URL ni dans les journaux. |
| Requête entrante volumineuse | Corps borné à 25 Mo, 2 Mo pour `/v1/search`, réponse 413 au-delà. |
| Connexion lente maintenue ouverte (slow loris) | Délai de lecture du corps de la requête, arrêt gracieux avec délai de grâce. |
| Backend qui ne répond pas | Délai d'attente sur les appels Albert (`ALBERT_TIMEOUT_SECS`, 300 s par défaut). |
| Abus de quota et 429 en cascade | Classification des 429 par nature (RPM, TPM, RPD, TPD), lecture du `Retry-After`, temporisation exponentielle, cooldown par modèle, abandon plutôt que réessai quand la limite est journalière. |
| Réponse backend non conforme | Analyse structurelle avant exploitation, erreur lisible plutôt que panique. |
| Compromission par une dépendance | Dix-neuf dépendances directes, toutes largement utilisées dans l'écosystème Rust (axum, tokio, reqwest, serde). Aucune dépendance JavaScript distante. |

## Pratiques de développement

- **Langage :** Rust, sans `unsafe` dans le code du projet
- **Tests :** 621 tests, exécutés à chaque étape de développement
- **Pas de code dynamique** : aucune évaluation de chaîne, côté serveur comme
  dans les pages locales, qui insèrent les réponses de modèle par `textContent`,
  jamais comme du balisage
- **Déploiement :** un exécutable unique, sans répertoire de ressources à
  installer ni à protéger. Le service systemd posé par
  `services/service_linux.sh` est durci : `NoNewPrivileges`, `PrivateTmp`,
  `ProtectSystem=strict`, `ProtectHome=read-only` avec écriture limitée à
  `~/.local/share/llm-proxy`, `MemoryMax=200M`, `CPUQuota=50%`
- **Secrets :** la clé n'apparaît ni dans les journaux ni dans les URL ni
  dans la page d'état

## Conformité RGPD

- Aucun appel réseau en dehors du backend configuré par l'utilisateur, de
  l'API Anthropic si le passthrough est activé, du collecteur OTLP s'il est
  activé et de la forge quand l'utilisateur clique sur le bouton de
  vérification de version
- API souveraine hébergée en France (DINUM)
- Pas de compte, pas de cookie, pas de collecte
- **Vérification de version** : seul appel vers un tiers qui ne soit pas un
  backend d'IA. Le proxy ne transmet rien à la forge (voir "Destinations
  sortantes"). Reste ce que toute requête web révèle : l'adresse IP publique de
  la machine, ici auprès de Codeberg e.V., association allemande. D'où l'appel
  au clic, après confirmation seulement : la question annonce ce qui sera
  visible et n'est jamais mémorisée. Une installation qui n'accepte jamais ne
  contacte jamais la forge et `STATUS_ENABLED=false` retire la route
- Aucune conservation des conversations : ni en mémoire au-delà de la requête
  ni sur disque, hormis les textes des embeddings et du rerank gardés dans le
  cache. Le tampon de journal en mémoire, figé au niveau `info`, reçoit des
  compteurs, des noms de modèles et des tailles ; seuls les messages d'erreur
  peuvent y porter un court extrait de conversation (voir "Stockage")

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
| R5 Principes DevSecOps | Partielle | Suite de tests exécutée à chaque étape. Les commits vont directement sur la branche principale, sans revue par paires systématique. Pas de chaîne d'intégration continue, donc pas de contrôle automatique avant publication. |
| R7 Confidentialité des données dès la conception | Couverte | Aucune conversation conservée : les échanges vivent en mémoire le temps de la requête. Sur disque, les compteurs et le cache des embeddings, qui garde les textes vectorisés. |
| R8 Besoin d'en connaître | Couverte | Le proxy ne lit pas le contenu des échanges, il adapte des enveloppes. La clé reste chez lui et n'est jamais renvoyée au client. |
| R9 Pas d'usage automatisé pour des actions critiques | Côté client | Le proxy sert des agents qui exécutent des commandes. La décision d'exécuter appartient au client et à son mode d'approbation, pas au proxy. |
| R10 Accès à privilèges maîtrisés | Partielle | Clé unique dans un `.env` ou dans les variables du service. `PROXY_API_KEY` pose un jeton partagé pour les pairs distants, sans rôle ni distinction d'appelant. |
| R13 Passerelle sécurisée si exposition Internet | Hors périmètre assumé | Le proxy est conçu pour la boucle locale, sans TLS, avec au mieux un jeton partagé. L'exposer suppose une passerelle en amont, qu'il ne fournit pas et qui doit authentifier elle-même. |
| R20 Intégrité des fichiers du système | Partielle | Exécutable unique sans ressource externe, archives de version accompagnées d'un `SHA256SUMS`. Pas de signature cryptographique. |
| R22 Chaîne de déploiement sécurisée | Partielle | Publication scriptée depuis une version taguée, empreintes publiées. Compilation sur poste de développement, non reproductible. |
| R23 Audit de sécurité avant production | Non couverte | Aucune revue externe. Ce document en tient lieu, à ses limites près. |
| R24 Tests fonctionnels avant production | Couverte | 621 tests, plus des tests de bout en bout par client documentés dans `docs/tests.md`. |
| R25 Filtrage des entrées et des sorties | Non couverte | Le proxy borne la taille (25 Mo) et valide la structure JSON, mais ne filtre aucun contenu : ni les requêtes ni les réponses du modèle. Ce n'est pas son rôle. |
| R26 Interactions maîtrisées avec les applications métier | Partielle | Deux backends seulement, Albert et le passthrough Anthropic, tous deux déclarés en configuration, plus la forge sur demande explicite pour la vérification de version. Aucune destination découverte à l'exécution. |
| R27 Limiter les actions automatiques sur entrées non maîtrisées | Côté client, à connaître | Le proxy répare les appels d'outils malformés du modèle, donc il rend exécutable ce qui ne l'était pas. Le garde-fou reste entièrement chez le client. |
| R29 Journalisation des traitements | Partielle | Le proxy trace chaque requête avec ses compteurs et ses corrections, exportables en OTLP. Il n'écrit lui-même aucune trace sur disque : la conservation revient à systemd ou au collecteur. Les 300 dernières lignes restent en mémoire pour la page `/log`, au niveau `info`, avec au plus de courts extraits dans les messages d'erreur. |
| R30 à R32 Contrôle du code généré par IA | Côté utilisateur | Le proxy sert des agents de développement : ces trois recommandations visent ses utilisateurs, pas lui. |
| R33 Durcissement des services grand public | Hors périmètre | Outil de poste de travail, jamais destiné à un service exposé au public. |
| R34 Pas d'IA générative publique sur données sensibles | Favorisée | Le backend par défaut est Albert, API souveraine hébergée en France. |

Les recommandations R1, R2, R4, R6, R11, R12, R14 à R19, R21, R28 et R35 portent
sur l'entraînement, l'hébergement et l'exploitation d'un système d'IA. Le proxy
n'en assure aucun : elles relèvent d'Albert et de l'infrastructure d'accueil.

Pour signaler une vulnérabilité, ouvrez un ticket sur la forge :
<https://codeberg.org/jbousquie/llm-proxy/issues>
