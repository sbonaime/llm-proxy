# Fiche de sécurité - llm-proxy

**Date de mise à jour :** 2026-08-18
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

## Auto-évaluation ANSSI-PA-102

[Le guide](https://messervices.cyber.gouv.fr/documents-guides/Recommandations_de_s%C3%A9curit%C3%A9_pour_un_syst%C3%A8me_d_IA_g%C3%A9n%C3%A9rative.pdf)
vise un système d'IA générative complet, de l'entraînement à
l'exploitation. Le proxy n'est qu'une passerelle placée devant un système tiers,
l'API Albert : il n'entraîne, n'héberge et ne sert aucun modèle. Le tableau ne
retient donc que les recommandations sur lesquelles il a prise, ou qu'il déplace
vers quelqu'un d'autre.

| Reco | Statut | Ce qu'il en est |
|------|--------|-----------------|
| R3 Confiance dans les bibliothèques externes | Partielle | Dix-neuf dépendances directes, toutes courantes, versions figées par `Cargo.lock` versionné. Aucun audit automatisé de vulnérabilités, faute d'intégration continue. |
| R5 Principes DevSecOps | Partielle | Suite de tests exécutée à chaque étape, revue par paires sur un dépôt partagé. Pas de chaîne d'intégration continue, donc pas de contrôle automatique avant fusion. |
| R7 Confidentialité des données dès la conception | Couverte | Rien n'est conservé : ni fichier, ni cache, ni journal sur disque. Les échanges vivent en mémoire le temps de la requête. |
| R8 Besoin d'en connaître | Couverte | Le proxy ne lit pas le contenu des échanges, il adapte des enveloppes. La clé reste chez lui et n'est jamais renvoyée au client. |
| R9 Pas d'usage automatisé pour des actions critiques | Côté client | Le proxy sert des agents qui exécutent des commandes. La décision d'exécuter appartient au client et à son mode d'approbation, pas au proxy. |
| R10 Accès à privilèges maîtrisés | Partielle | Clé unique dans un `.env` ou dans les variables du service. Aucun rôle, aucune distinction d'appelant : le proxy n'authentifie pas ses clients. |
| R13 Passerelle sécurisée si exposition Internet | Hors périmètre assumé | Le proxy est conçu pour la boucle locale, sans TLS ni contrôle d'accès. L'exposer suppose une passerelle en amont, qu'il ne fournit pas. |
| R20 Intégrité des fichiers du système | Partielle | Exécutable unique sans ressource externe, archives de version accompagnées d'un `SHA256SUMS`. Pas de signature cryptographique. |
| R22 Chaîne de déploiement sécurisée | Partielle | Publication scriptée depuis une version taguée, empreintes publiées. Compilation sur poste de développement, non reproductible. |
| R23 Audit de sécurité avant production | Non couverte | Aucune revue externe. Ce document en tient lieu, à ses limites près. |
| R24 Tests fonctionnels avant production | Couverte | 345 tests, plus des tests de bout en bout par client documentés dans `docs/tests.md`. |
| R25 Filtrage des entrées et des sorties | Non couverte | Le proxy borne la taille (2 Mo) et valide la structure JSON, mais ne filtre aucun contenu : ni les requêtes, ni les réponses du modèle. Ce n'est pas son rôle. |
| R26 Interactions maîtrisées avec les applications métier | Partielle | Deux backends seulement, Albert et le passthrough Anthropic, tous deux déclarés en configuration. Aucune destination découverte à l'exécution. |
| R27 Limiter les actions automatiques sur entrées non maîtrisées | Côté client, à connaître | Le proxy répare les appels d'outils malformés du modèle, donc il rend exécutable ce qui ne l'était pas. Le garde-fou reste entièrement chez le client. |
| R29 Journalisation des traitements | Partielle | Chaque requête est tracée, avec compteurs et corrections appliquées, et exportable en OTLP. Rien n'est écrit sur disque par le proxy lui-même : la conservation revient à systemd ou au collecteur. |
| R30 à R32 Contrôle du code généré par IA | Côté utilisateur | Le proxy sert des agents de développement : ces trois recommandations visent précisément ses utilisateurs, pas lui. |
| R33 Durcissement des services grand public | Hors périmètre | Outil de poste de travail, jamais destiné à un service exposé au public. |
| R34 Pas d'IA générative publique sur données sensibles | Favorisée | Le backend par défaut est Albert, API souveraine hébergée en France. |

Les recommandations R1, R2, R4, R6, R11, R12, R14 à R19, R21, R28 et R35 portent
sur l'entraînement, l'hébergement et l'exploitation d'un système d'IA. Le proxy
n'en assure aucun : elles relèvent d'Albert et de l'infrastructure d'accueil.

Pour signaler une vulnérabilité, ouvrez un ticket sur la forge :
<https://codeberg.org/jbousquie/llm-proxy/issues>
