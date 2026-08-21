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
ALBERT_FALLBACK_MODEL=openweight-medium

# Repli par palier : un modèle non renseigné reprend ALBERT_FALLBACK_MODEL.
ALBERT_FALLBACK_HAIKU=openweight-small
ALBERT_FALLBACK_SONNET=openweight-code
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
# Défaut si absent : true.
RETRY_ENABLED=true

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
| `ALBERT_API_URL` | URL de base de l'API Albert | `https://albert.api.etalab.gouv.fr/v1` |
| `ALBERT_FALLBACK_FABLE` | Modèle de repli du palier Fable | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_FALLBACK_HAIKU` | Modèle de repli du palier Haiku | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_FALLBACK_MODEL` | Modèle Albert de repli si un modèle Claude est demandé sans passthrough | `openweight-medium` |
| `ALBERT_FALLBACK_OPUS` | Modèle de repli du palier Opus | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_FALLBACK_SONNET` | Modèle de repli du palier Sonnet | valeur de `ALBERT_FALLBACK_MODEL` |
| `ALBERT_TIMEOUT_SECS` | Délai maximal d'un appel à Albert, en secondes | `300` |
| `ANTHROPIC_API_KEY` | Clé d'API Anthropic (en-tête `x-api-key`), requise si le passthrough est actif | (aucun) |
| `ANTHROPIC_API_URL` | Racine de l'API Anthropic | `https://api.anthropic.com` |
| `ANTHROPIC_MODELES_PREFIXE` | Préfixe `anthropic-albert/` sur les identifiants servis par `/v1/models` | `true` |
| `ANTHROPIC_VERSION` | Valeur par défaut de l'en-tête `anthropic-version` | `2023-06-01` |
| `OTLP_ENABLED` | Export des traces vers un collecteur OTLP | `false` |
| `OTLP_ENDPOINT` | URL du collecteur OpenTelemetry | `http://127.0.0.1:4318/v1/traces` |
| `PASSTHROUGH_ENABLED` | Relais direct des requêtes `/v1/messages` vers l'API Anthropic | `false` |
| `PASSTHROUGH_MODEL_PREFIX` | Préfixe de modèle qui déclenche le passthrough | `claude` |
| `PROXY_HOST` | Interface d'écoute du proxy | `127.0.0.1` |
| `PROXY_NOM` | Nom de l'instance, qui titre la page d'état | `llm-proxy` |
| `PROXY_PORT` | Port d'écoute du proxy | `8080` |
| `REASONING_FABLE` | Politique du palier Fable, ou `herite` | `herite` |
| `REASONING_HAIKU` | Politique du palier Haiku, ou `herite` | `herite` |
| `REASONING_OPUS` | Politique du palier Opus, ou `herite` | `herite` |
| `REASONING_POLICY` | Raisonnement demandé à Albert : `defaut`, `client`, `actif`, `coupe` | `defaut` |
| `REASONING_SONNET` | Politique du palier Sonnet, ou `herite` | `herite` |
| `RETRY_ENABLED` | Réessais avec backoff sur les 429 | `true` |
| `RUST_LOG` | Niveau de verbosité des journaux console | `info` |
| `STATUS_ENABLED` | Pages locales : état sur `/` et `/status`, bac à sable sur `/chat`, journal sur `/log` et `/journal`, réservées à l'interface locale | `false` |
| `STREAM_ENABLED` | Relais de la réponse d'Albert au fil de l'eau quand le client demande un flux | `true` |
| `TPM_LIMITES` | Plafond de jetons d'entrée par minute, au-delà duquel la requête attend au lieu de partir. `auto` le relève sur le compte, sinon une table `modele:jetons` séparée par des virgules | vide |

Seule la clé d'API Albert n'a pas de valeur par défaut : sans elle, le proxy ne
peut pas s'authentifier. Les autres variables conviennent telles quelles à un
usage local, et les trois fonctions optionnelles (résilience aux quotas,
passthrough Anthropic, télémétrie) sont désactivées par défaut afin de préserver
le comportement historique.

`TPM_LIMITES=auto` évite d'écrire le moindre chiffre : le proxy lit les
plafonds du compte sur `GET /v1/me/info` au démarrage, puis toutes les six
heures. Albert change ses quotas sans préavis, un nombre recopié dans un `.env`
vieillit sans le dire.

Le compte rend ses limites par routeur, sans nommer les modèles. Le relevé ne
s'applique donc que s'il ne donne qu'une valeur, ce qui est le cas courant :
246 000 jetons par minute pour tous les modèles de conversation en offre
Production Limitée, 128 000 en offre Expérimentation, d'après la
[page des tarifs et limites](https://ia.numerique.gouv.fr/outils-ia/albert-api/tarifs-et-limites/)
relevée le 2026-08-20. Plusieurs valeurs, le proxy le signale et n'applique
rien : c'est alors à la table `modele:jetons` de trancher. Elle prime sur le
relevé, et sert aussi à freiner plus tôt qu'Albert ne l'exige.

**Mise à jour depuis une version antérieure : aucun ajout n'est nécessaire.** Un
fichier `.env` existant continue de fonctionner tel quel. Les variables de repli
par palier reprennent `ALBERT_FALLBACK_MODEL` quand elles sont absentes, et
`REASONING_POLICY` vaut `defaut`, qui n'ajoute rien à la requête envoyée à
Albert. Le routage et les requêtes sortantes sont donc identiques tant qu'on ne
touche à rien.

Trois comportements changent en revanche sans qu'aucune variable n'intervienne :
le raisonnement renvoyé par un modèle qui en produit est désormais relayé au
client, les erreurs de `/v1/messages` portent leur vrai statut HTTP au lieu d'un
502 uniforme, et la réponse d'Albert repart au fil de l'eau, `STREAM_ENABLED`
valant `true` par défaut. Cette dernière est la seule variable dont le défaut
n'est pas le comportement historique : `STREAM_ENABLED=false` le rétablit.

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
distinction compte : relevé le 19 août 2026, `openweight-code` et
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

## Relais du flux

`STREAM_ENABLED` vaut `true` par défaut : la réponse d'Albert repart vers le
client au fil de l'eau. Le texte et le raisonnement partent en direct, les appels
d'outils sont retenus jusqu'à la fin, le pipeline de correction ayant besoin de
la réponse complète.

Albert écrivant parfois ses appels d'outils en XML dans le texte, le relais
retient les octets susceptibles d'en ouvrir un et coupe le flux de texte dès
qu'un marqueur complet apparaît.

Corrections, ligne de journal, compteurs et résilience aux 429 sont inchangés :
les 429 se jouent sur les en-têtes, donc avant le premier octet envoyé au client.

`STREAM_ENABLED=false` rétablit l'ancien chemin sans recompiler, au cas où le
relais se révélerait fautif sur un modèle ou un client donné.

## Préfixe des identifiants de modèles

Albert sert ses modèles sous des noms nus, `openweight-code`. `/v1/models` et
`/api/v1/models` les annoncent préfixés, `anthropic-albert/openweight-code`,
avec le nom court dans `display_name`.

C'est une exigence de Claude Code : sa découverte de modèles
(`CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`) n'accepte que les
identifiants commençant par `claude` ou `anthropic`. Sans le préfixe, son
sélecteur `/model` reste vide.

Le préfixe est retiré à la réception, sur les trois routes de conversation. Un
client peut donc envoyer l'une ou l'autre forme.

`ANTHROPIC_MODELES_PREFIXE=false` sert les alias nus, pour un parc sans Claude
Code. Les identifiants préfixés restent acceptés : une configuration client
existante continue de marcher.

Rien à voir avec `PASSTHROUGH_MODEL_PREFIX`, qui déclenche le relais vers
l'API Anthropic.

## Page d'état

`STATUS_ENABLED=true` ajoute six routes, toutes réservées à l'interface
locale : `GET /status`, l'état du proxy en JSON ; `GET /`, une page HTML
autonome qui relit ce JSON toutes les cinq secondes ; `GET /chat`, le bac à
sable ; `GET /log`, le journal en direct, et `GET /journal`, ses lignes en JSON. Une
sixième, `GET /maj`, demande à Codeberg si une version plus récente est publiée,
et seulement quand on clique sur le bouton du bandeau. Ce bandeau, commun aux
trois pages, passe de l'une à l'autre. Sans cette variable,
ces routes répondent 404 et le proxy expose exactement ses six endpoints
habituels.

`PROXY_NOM` donne un nom à l'instance : il titre la page et son onglet. Deux
proxys ouverts côte à côte dans le navigateur, par exemple celui du poste et
celui d'une machine distante atteinte par tunnel SSH, écoutent tous deux sur la
boucle locale vus depuis leur propre machine, et portent sinon exactement le
même titre. Le nom remplace le titre au lieu de s'y ajouter, un onglet
tronquant par la droite : `pi4` se lit, `llm-proxy - pi4` se lirait
`llm-proxy -...`.

La page reprend la forme du journal du proxy, en version agrégée : mêmes icônes,
mêmes niveaux, et le préfixe de span (`quota{openweight-code}:`, `pipeline:`,
`retry:`) en tête de chaque carte. Elle se rafraîchit seule toutes les cinq
secondes en relisant `/status`, sans recharger la page.

En tête, une carte de saturation donne une ligne par modèle actif dans la
dernière minute, du plus gourmand au moins gourmand : part du quota consommée,
marge restante, et cette marge traduite en nombre d'appels de la taille de ceux
qui viennent de passer. Suivent six cartes : appels aboutis par modèle, les
mêmes appels par client, corrections appliquées, refus et abandons, requêtes
par endpoint, fenêtres de contexte connues.

**Les appels par client** répondent à une question que la carte des modèles ne
peut pas trancher : lequel de vos agents consomme le quota. Le client est
reconnu à son `User-Agent`, réduit à son premier jeton (`Charm-Crush/v0.88.0`,
`claude-cli/...`). Deux sessions sur le même modèle sont ainsi distinguées.

**Les corrections appliquées** sont la carte la plus parlante pour ce projet,
puisqu'elles mesurent sa raison d'être. Chaque type est compté séparément
(`tool_calls_xml`, `arguments_json_repares`, `identifiants_raccourcis`,
`tour_assistant_insere`...), avec son taux rapporté au nombre de requêtes. Ce
taux est ce qui se compare d'une semaine à l'autre : un correcteur qui ne se
déclenche plus est un correcteur qu'on peut envisager de retirer, et une
proportion qui grimpe signale une régression du modèle.

**La fidélité de traduction** mesure ce que le proxy renonce à transmettre entre
les deux formats. Ces renoncements sont assumés, faute d'équivalent d'un côté ou
de l'autre, mais ils étaient muets y compris en `RUST_LOG=trace` :
`stop_sequences_ignorees`, `bloc_non_modelise`, `raisonnement_non_rejoue`,
`image_inexploitable`, `outil_serveur_ignore`, `arguments_non_json`,
`usage_absent`. La carte donne la
part des passes de traduction n'ayant rien laissé de côté, la distribution des
`stop_reason` (une part notable de `max_tokens` signale des réponses tronquées,
ce qui explique bien des enchaînements erratiques en session agentique), et
l'expansion du nombre de messages, qui dit combien de tours le pontage `tool`
vers `user` et l'éclatement des `tool_result` ajoutent au contexte. Cette carte
ne concerne que `/v1/messages` : sur `/v1/chat/completions` aucune traduction
n'a lieu, et elle le dit plutôt que d'afficher des zéros trompeurs.

**Les refus 429** sont ventilés par type de limite, `TPM`, `TPD`, `RPM`, `RPD`
ou `Retry-After`. La distinction commande la conduite : un TPM se résorbe en une
minute, un TPD signifie que la journée est finie et qu'il faut changer de
modèle. Les erreurs renvoyées au client sont comptées par statut, et le nombre
de réponses portant `x-should-retry: false` isole les échecs que le proxy a
tranchés lui-même.

**Les latences** sont données en médiane et au 95e centile sur la fenêtre d'une
minute, plutôt qu'au seul dernier appel : c'est le 95e centile qui révèle les
appels lents qu'une moyenne noierait. Le pic d'occupation du contexte, lui,
montre à quel point les sessions ont frôlé la fenêtre du modèle avant compactage.

Tous ces compteurs repartent de zéro à chaque redémarrage du proxy : ils
décrivent la vie du processus courant, pas un historique. Ce qui a un axe des
temps relève de l'export OTLP et de son collecteur.

La colonne qui justifie la page est celle des jetons d'entrée des soixante
dernières secondes. Les quotas d'Albert comptent par minute, et rien ne
permettait jusqu'ici de voir la saturation venir autrement qu'en la subissant
sur un 429. La jauge rapporte la valeur au plafond du modèle, celui que
`TPM_LIMITES` déclare. Sans cette table, elle retombe sur un repère unique de
246 000 jetons, indicatif puisque les modèles ont chacun leur limite.

### Deux protections, aucune ne remplaçant l'autre

Ces routes n'acceptent que l'interface locale. La vérification porte sur
l'adresse réelle du client, pas sur l'interface d'écoute : un proxy exposé par
`PROXY_HOST=0.0.0.0` continue donc de les réserver à la machine elle-même. Cela
écarte le réseau local.

Elles sont par ailleurs tenues à l'écart du CORS permissif appliqué aux quatre
endpoints de l'API. Ce second point ne fait pas double emploi avec le premier :
une page web ouverte dans votre navigateur s'adresse elle aussi à l'interface
locale, et la première protection la laisserait donc passer. C'est l'absence
d'en-tête `Access-Control-Allow-Origin` qui l'empêche de lire la réponse.

Enfin, la page est en lecture seule. Elle ne propose aucune action sur le proxy,
redémarrage compris : `systemctl --user restart llm-proxy` fait déjà ce travail
sans ouvrir de surface, et le durcissement du service (`NoNewPrivileges`,
`ProtectSystem=strict`) rendrait de toute façon l'opération contournée.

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

En flux, la même valeur ne borne plus l'appel entier mais les silences : un flux
qui avance pendant dix minutes est légitime et n'est pas coupé, un flux resté
muet pendant le délai imparti l'est. Les deux modes ont pour cela deux clients
HTTP distincts, dont seul le délai de connexion est commun, fixé à 10 secondes :
une machine injoignable doit être signalée en quelques secondes, alors qu'un
modèle qui réfléchit a droit à des minutes.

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
