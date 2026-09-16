# Notes techniques

## Limitations connues

- **HTTP uniquement** : Pas de HTTPS entre le CLI et le proxy (usage local)
- **Backends : Albert et Anthropic** : traduction vers l'API Albert (Etalab) par défaut et passthrough optionnel vers l'API Anthropic pour les modèles Claude. Aucun autre fournisseur n'est prévu.
- **Endpoint Anthropic (`/v1/messages`)** :
  - Les `stop_sequences` envoyées par le client sont ignorées (la requête OpenAI du proxy ne porte pas de champ `stop`).
  - `/v1/messages/count_tokens` renvoie une estimation approximative (environ 4 caractères par token), Albert n'exposant pas de comptage exact.
  - Les appels d'outils ne sont pas streamés au fil de l'eau : ils partent d'un bloc à la clôture du flux, le pipeline de correction ayant besoin de la réponse complète.
  - Le raisonnement des tours précédents n'est pas renvoyé à Albert, dont l'API ne prévoit aucun champ pour le recevoir. C'est la convention de l'API DeepSeek, qui écarte elle-même le raisonnement qu'on lui renvoie.
  - Les blocs `thinking` produits par le proxy n'ont pas de `signature` : Anthropic signe les siens pour les authentifier, le proxy n'a rien à signer.
  - Les outils serveur d'Anthropic (`web_search`, `bash`, `text_editor`, `code_execution`) sont écartés de la requête, faute d'équivalent chez Albert : ils sont exécutés par l'infrastructure d'Anthropic et non par le client, donc envoyés sans schéma. Le renoncement est compté sous l'étiquette `outil_serveur_ignore` et le `tool_choice` part avec eux s'il ne reste aucun outil. Concrètement, la recherche web de Claude Code ne cherche pas : le modèle répond de mémoire.

## Appeler les endpoints utilitaires

En usage normal, les clients (OpenCode, Claude Code...) appellent ces routes
automatiquement. Voici comment les interroger à la main, par exemple pour
déboguer. On suppose le proxy sur `http://127.0.0.1:8080`.

### `POST /v1/messages/count_tokens`

Estime le nombre de tokens d'une requête au format Anthropic. Le corps attend
`model` (obligatoire), `system` (optionnel) et `messages` (obligatoire) ;
`max_tokens` n'est pas requis.

```bash
curl -sS -X POST http://127.0.0.1:8080/v1/messages/count_tokens \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openweight-code",
    "system": "Tu es un assistant concis.",
    "messages": [
      { "role": "user", "content": "Bonjour, peux-tu résumer ce texte ?" }
    ]
  }'
```

Réponse (estimation locale, environ 4 caractères par token) :

```json
{ "input_tokens": 13 }
```

### `GET /v1/models`

Liste les modèles Albert sous leur alias nu. Avec
`ANTHROPIC_MODELES_PREFIXE=true`, les modèles de conversation sortent sous la
forme `anthropic-albert/<alias>`, que réclame le sélecteur de Claude Code.

```bash
curl -sS http://127.0.0.1:8080/v1/models
```

Réponse :

```json
{
  "data": [
    {
      "type": "model",
      "id": "openweight-code",
      "display_name": "openweight-code",
      "aliases": ["openweight-code"],
      "model_type": "text-generation",
      "max_context_length": 262144
    }
  ],
  "has_more": false
}
```

`aliases` donne la forme nue de l'id. `/v1/chat/completions` accepte les deux
formes, quelle que soit celle que sert `/v1/models`. Les clients écrits pour Albert repèrent leurs
modèles par ce champ, `type` restant à `model` pour Claude Code.

`model_type` porte le type qu'Albert déclare : `text-generation`,
`image-text-to-text` ou `automatic-speech-recognition`. Un client qui choisit
son modèle par sa nature le lit là, `type` étant pris. Le champ est omis quand
Albert est injoignable et que le proxy sert son dernier état connu.

Sous `ANTHROPIC_MODELES_PREFIXE=true`, le préfixe ne touche que les modèles de
conversation. Les modèles de transcription gardent leur id nu et restent ainsi
hors du sélecteur `/model` de Claude Code. Ils sont absents de
`/api/v1/models`, qui remplit des sélecteurs de chat.

`max_context_length` reprend le nom du champ d'Albert et n'est présent que
quand Albert le déclare : un modèle sans fenêtre annoncée voit la clé omise
plutôt que nulle. Claude Code l'ignore, mais un client qui découvre les modèles
par cette route en a besoin pour gérer le remplissage du contexte, ce dont se
sert le plugin OpenCode du dépôt (voir `docs/clients/opencode.md`).

## Transcription audio

`POST /v1/audio/transcriptions` relaie le formulaire multipart chez Albert, tel
quel, avec la clé du proxy. Le client n'a donc pas de clé Albert à gérer.

```bash
curl -sS http://127.0.0.1:8080/v1/audio/transcriptions \
  -F "file=@enregistrement.wav" \
  -F "model=openweight-audio" \
  -F "language=fr"
```

Le modèle se prend dans `/v1/models`, parmi les entrées dont le `model_type`
vaut `automatic-speech-recognition`, sous son id nu.

Ni régulateur ni reprise sur cette route, contrairement au chat : Albert range
la transcription dans un routeur à part sans plafond de jetons. L'appel reste
même absent de `/v1/me/usage`, donc le compter fausserait le témoin d'assiette
TPM, qui compare les compteurs du proxy à ce relevé.

Corps plafonné à 25 Mo, au-delà le proxy répond 413. Un corps qui n'est pas un
`multipart/form-data` est refusé par un 400 sans appeler Albert. Le reste des
erreurs vient d'Albert, statut et corps relayés tels quels.

## Log d'usage du contexte et de la génération

Après chaque réponse, le proxy journalise le pourcentage de contexte utilisé et
ce que la génération a coûté, par exemple :

```
INFO 📊 http{POST /v1/messages}:albert_send{openweight-code}: Contexte openweight-code : 230145 / 262144 tokens (88%) -- réponse en 12.4 s pour 512 jeton(s), 41 jeton(s)/s
```

Si le portillon a retenu la requête, l'attente de quota s'affiche en fin de
ligne, hors durée et hors débit :

```
INFO 📊 http{POST /v1/chat/completions}:albert_send{openweight-large}: Contexte openweight-large : 568 / 131072 tokens (0%) -- réponse en 7.4 s pour 1111 jeton(s), 150 jeton(s)/s, après 46.8 s d'attente de quota
```

L'icône précède le contexte de spans, au contact du niveau, pour rester
reconnaissable dans un journal qui défile ; le contexte, lui, ne garde que les
attributs utiles à l'oeil, les autres restant réservés à l'export OTLP.

Le nombre de tokens d'entrée est le compte **exact** renvoyé par Albert
(`usage.prompt_tokens`) et non une estimation. La fenêtre de contexte du modèle
(`max_context_length`) est chargée depuis `/v1/models` au démarrage.
Au-delà de 85 %, la ligne passe en `WARN` et suggère de compacter la conversation
(`/compact`, `/new` côté client), pour anticiper le rejet 400 "input tokens >
context length". Si la fenêtre du modèle n'a pas pu être chargée, seul le
nombre de tokens est affiché, sans pourcentage.

La fenêtre annoncée n'est pas toujours celle qui est servie et le refus ne cite
pas la valeur exacte. Le 22 août 2026, `deepseek-v4-flash` était déclaré à
524 288 jetons, refusait en citant 131 072 et n'acceptait pas plus de 109 500
environ. Réduction annoncée comme temporaire par l'équipe Albert. Le proxy lit
la valeur du refus, corrige sa table sous tous les noms du modèle, en plafonne
`/v1/models` et la montre en rouge sur la page d'état. Cette valeur reste
au-dessus de la limite servie, donc l'alerte à 85 % ne part pas avant le rejet.
Un élargissement ne refuse rien : la table périme au bout d'une heure et se
recharge à la réponse suivante. Vaut pour tous les modèles.

Le refus ne permet pas de mesurer : il annonce `at least N input tokens`, avec
N = `fenêtre - max_tokens + 1`, quelle que soit la taille envoyée. La limite
réelle se trouve par dichotomie, une sonde par minute pour ne pas la confondre
avec les 429 du plafond TPM.

Trois libellés relevés le 22 août 2026, en sondant les cinq modèles de
conversation : `maximum context length is 16384 tokens`, `context length is
only 128000 tokens`. Sur `openweight-large`, un refus qui ne cite aucune
fenêtre, `max_tokens must be at least 1, got -3830`. Le troisième n'est pas
rattrapable, la valeur ne s'y déduirait que par soustraction.

Le libellé Mistral, lui, donne l'entrée exacte : `You passed 139117 input
tokens`. Le proxy la lit pour juger si le refus prouve une fenêtre plus étroite
que déclarée. Sur le libellé vLLM, il se rabat sur le plus grand compte accepté,
qui sous-estime la requête refusée.

Second cas, mesuré le 26 août 2026 : `openweight-code`, qui sert alors
qwen3-coder, est déclaré à 262 144 jetons et refuse vers 131 072. Dichotomie :
accepté à 126 098, refusé à 133 025. La correction par le refus ne mord pas ici :
le refus cite 262 144, la fenêtre déclarée, non celle que le modèle sert.
C'est le cas qui motive le plancher observé.

Ce sont les seules valeurs de référence : la déclaration de
`deepseek-v4-flash` est depuis passée seule à 131 072, sans que la limite servie
change. D'où le refus d'une table de fenêtres écrite à la main dans le `.env` :
un chiffre recopié vieillit sans le dire.

La sortie demandée entre dans ce calcul. C'est elle qui cause le plus de
refus. Mesuré le 16 septembre 2026 en direct sur Albert : sans `max_tokens`, un
prompt de 100 010 jetons passe sur `deepseek-v4-flash` et un de 80 010 sur
`openweight-medium`. Albert ne réserve donc aucune sortie au client muet. Le
même prompt avec `max_tokens: 65536` est refusé. Le compte annoncé suit la
formule ci-dessus : 131 072 - 65 536 + 1 = 65 537. Le refus vient de la valeur
demandée par le client, jamais d'un défaut du serveur. D'où
`MAX_TOKENS_PLAFOND`, défaut 16 384 : le proxy rabote les demandes trop grosses
et laisse le client muet tel quel. Claude Code en réclame 32 000 ou 64 000.

Sur une réponse qui contient un appel d'outil, la ligne annonce l'appel au lieu
d'un compte de jetons :

```
INFO 📊 http{POST /v1/chat/completions}:albert_send{deepseek-v4-flash}: Contexte deepseek-v4-flash : 11 / 524288 tokens (0%) -- réponse en 1.4 s (appel d'outil, jetons de sortie non comptés par Albert)
```

Albert renvoie en effet `completion_tokens: 0` sur ces réponses, vérifié le
2026-07-30 sur un appel dont les arguments étaient pourtant complets. Le compte
est faux en amont et l'afficher tel quel laisserait croire à une réponse vide,
donc à un défaut du proxy. En session agentique, où la plupart des tours sont
des appels d'outils, cette ligne revient souvent : ce n'est pas une anomalie.

La durée va du départ de la requête à la clôture du flux, sans l'attente de
quota. Les réessais 429 restent comptés, la couche retry en donne la cause. Le
débit n'est affiché qu'au-delà d'une seconde, en dessous il mesurerait surtout
la latence réseau.

En streaming, le client voit le texte arriver pendant ce temps. Avec
`STREAM_ENABLED=false`, il ne voit rien jusqu'à la fin.

## Support du streaming SSE

Un client qui demande `stream: true` reçoit un flux SSE (Server-Sent Events). Le
proxy demande à son tour le flux à Albert et le relaie au fil de l'eau
(`src/flux/`) : le texte et le raisonnement partent en direct, les appels
d'outils partent à la fin, le pipeline d'intercepteurs travaillant sur une
réponse complète.

**Processus de streaming :**
1. Le client envoie une requête avec `stream: true`
2. Le proxy demande le flux au backend et décode ses deltas au fil de l'eau
3. Chaque delta est accumulé (pour reconstituer la réponse) et proposé au
   portillon (pour décider ce qui peut déjà partir)
4. À la fin du flux, les intercepteurs corrigent la réponse assemblée
5. Ce que le client n'a pas encore reçu part alors : appels d'outils, fin de
   texte retenue, `usage` et raison d'arrêt

Le portillon existe parce qu'Albert écrit parfois ses appels d'outils en XML dans
le texte. Il retient les octets susceptibles d'ouvrir un marqueur, les relâche
quand la suite dément l'amorce et ferme le flux de texte dès qu'un marqueur
complet apparaît. Sans lui, un appel d'outil fuirait en texte brut avant que
l'intercepteur ait pu le convertir.

`STREAM_ENABLED=false` rétablit l'ancien chemin : réponse entière, corrigée, puis
convertie en SSE par `src/streaming/openai/` (OpenAI) et `src/streaming/anthropic/`
(Anthropic). Ces deux modules servent aussi les réponses non streamées.

Les deux conversions relaient le raisonnement du modèle quand Albert en renvoie
un. Le flux Anthropic émet pour cela un bloc `thinking` complet, soit un
`content_block_start`, un `thinking_delta`, un `signature_delta` si une
signature avait été reçue, puis un `content_block_stop`. Le flux OpenAI émet un
chunk dédié, placé entre le chunk de rôle et celui du contenu, portant le champ
sous le nom reçu d'Albert (`reasoning` ou `reasoning_content`) plutôt que sous
les deux, pour ne pas faire afficher le raisonnement en double à un client qui
lirait les deux.

**Ce que le client accepte comme silence.** Le proxy reste muet tant qu'Albert
ne lui a rien envoyé : les en-têtes ne partent qu'avec le premier delta, donc
aucun octet ne part pendant l'attente du backend, retries 429 compris. C'est ce
qui permet au relais de garder intacte la résilience aux quotas, qui se joue sur
les en-têtes de la réponse d'Albert et donc avant le premier octet envoyé au
client. Reste à savoir combien de temps le client accepte ce silence.

La mesure, faite contre un endpoint qui accepte la requête et ne répond jamais,
donne pour Claude Code une coupure de chaque tentative aux alentours de **300
secondes**, suivie d'une réémission de la requête, observée deux fois à
intervalle régulier. Ce seuil ne correspond à aucune des deux constantes
lisibles dans le client : ni le chien de garde d'inactivité de flux ni le
timeout global de requête. Il reste inexpliqué. La marge n'en demeure pas
moins confortable face aux 132 secondes que peut cumuler le backoff dans le
pire cas.

Deux précautions en découlent. La première tient à la mesure elle-même : toute
fenêtre d'observation inférieure à cinq minutes conclut à tort qu'aucune
réémission n'a lieu, ce qui a d'abord été notre cas. La seconde porte sur le
backoff : l'allonger au point d'approcher les 300 secondes ferait réémettre le
client pendant que le proxy attend encore et cette requête supplémentaire
reconsommerait précisément le quota que le backoff cherche à laisser se
reconstituer.

Une seconde contrainte s'ajoute depuis le relais. Claude Code arme un chien de
garde d'inactivité à 180 secondes sur le corps de la réponse, mais seulement une
fois le flux commencé. Il ne tournait jamais du temps de la réponse en tampon ;
il tourne maintenant dès le premier delta relayé et coupe donc plus tôt que les
300 secondes qui valent avant. Un modèle qui produit du texte régulièrement n'en
approche pas.

D'où la règle de ne pas écrire un octet tôt pour "rassurer" le client pendant
l'attente : cela engagerait le statut HTTP à 200, ferait perdre la capacité de
répondre 429 ou 502 et armerait le chien de garde pendant la seule phase où le
proxy n'a rien à envoyer. Le relais n'émet qu'à partir de ce qu'Albert lui donne.

## Le sluicer et le spreader

Le sluicer (`src/sluicer/`) est la vanne du débit vers Albert : il retient une
requête à l'entrée tant que la fenêtre d'une minute est pleine, puis la relâche.
Le spreader en est le pendant côté sortie, qui retient la fin d'une réponse pour
étaler les tours d'un agent.

Ce qu'Albert compte, mesuré le 29 août 2026 sur `deepseek-v4-flash` : les jetons
d'entrée seuls, la sortie ne comptant pas ; à l'admission de la requête et non à
sa réponse, si bien qu'un 429 coûte son volume comme une requête servie ; sur une
fenêtre glissante et non remise à zéro à la minute d'horloge. Le cache de préfixe
d'Albert accélère le traitement sans rien changer au compte.

Trois chemins attendent donc sur le même calcul : le portillon avant l'envoi, la
reprise après un 429, qui dort la plus longue de son backoff et de la fenêtre, et
la retenue du spreader après la réponse. Tous relâchent trois secondes après la
réouverture calculée, le proxy datant sa fenêtre au départ quand Albert compte à
l'arrivée.

À charge égale, une conversation de trois tours de 75 000 à 117 000 jetons a essuyé 8
refus 429 sans le sluicer contre 1 avec et la prédiction du coût est restée sous
5 % d'écart avec le compte réel.

Au-dessus de 25 % d'occupation de la fenêtre (`SPREADER_LISSAGE`), le spreader
retient chaque fin de réponse de la part que le tour suivant représente dans ce
qu'il reste de la fenêtre, au lieu de laisser la rafale saturer puis de bloquer
d'un coup. Le budget restant sert de dénominateur, non le plafond entier : la
rafale a déjà rempli le seuil et le rythme d'une fenêtre vide laissait cette
dette se solder par une dernière pause. Mesuré le
29 août 2026 sur un agent qui lit des fichiers, la pause la plus longue tombe de
54 à 19 secondes, sans refus dans les deux cas ; `SPREADER_LISSAGE=0` rend la
conduite d'avant.

### Assiette du comptage TPM

La fenêtre compte `prompt_tokens`, l'entrée complète, datée au départ de la
requête. C'est ce qu'Albert facture aujourd'hui.

Etalab a annoncé le 1er septembre 2026 vouloir ne plus compter que les jetons
réellement recalculés par vLLM, sans date de bascule. Le jour venu, notre
fenêtre surestimera la consommation, surtout en usage agentique où le même
contexte repart à chaque tour.

Symptôme : le portillon retient beaucoup, le compteur de 429 reste à zéro, le
plafond TPM ne bouge pas. Le témoin de `src/sluicer/journee/releve.rs` le dit
explicitement, en comparant ce qu'Albert facture à ce que le proxy a vu.

Correction : retrancher les jetons servis par le cache. Albert ne les expose
pas encore, mesuré le 1er septembre 2026, `usage` n'a pas de
`prompt_tokens_details`. C'est ce champ à guetter.

Etalab a confirmé sur Tchap le 9 septembre 2026 : l'historique est décompté en
entier aujourd'hui, la prise en compte du cache est en cours et portera sur
les jetons réellement en cache dans le moteur, pas sur l'historique.

Mesure du 9 septembre 2026, deux appels identiques de 4221 jetons d'entrée sur
`openweight-code`, aucun autre trafic sur le compte : la réponse ne porte aucun
`prompt_tokens_details`, le premier enregistrement arrive dans `/me/usage` après
trois minutes, trois enregistrements finissent par sortir pour deux appels et le
total se fige à la dixième minute, à 20 395 jetons pour 8 446 envoyés. Albert
facture donc plus que ce que sa propre réponse annonce, pas moins.

Le témoin ne compare qu'une fois ce total figé. La garde de 300 secondes sans
requête ne suffisait pas : une session lourde met bien plus longtemps à finir
d'être facturée, d'où le faux positif signalé le 9 septembre 2026 après une
session de 1,8 million de jetons.

Le proxy lit `usage.prompt_tokens_details.cached_tokens`, format OpenAI. En
flux, le détail du chunk de vLLM survit au chunk d'Albert qui ne le porte pas.
Une ligne "Albert rapporte des jetons en cache" sort dans le journal la
première fois que le champ arrive non nul.

Depuis le 13 septembre 2026, Albert renvoie ce champ mais compte toujours le
cache. La v0.17.0 le retranchait : la fenêtre voyait 6 043 jetons pour 175 557
réels et Albert refusait en 429. La fenêtre compte donc l'entrée entière.

### Plafonds RPM du compte, mesurés le 2 septembre 2026

`GET /v1/me/info` donne les quotas par `router_id`, sans dire quel routeur sert
quel modèle : 10 requêtes par minute pour un routeur, 50 pour huit, 500 pour
les deux d'embeddings et de rerank. L'appariement s'est fait par sondage, onze
requêtes de deux jetons par modèle, arrêt au premier refus.

| Modèle | RPM |
|---|---|
| `openweight-large` | 10 |
| `openweight-medium`, `openweight-small`, `openweight-code` | 50 |
| `deepseek-v4-flash`, `gemma-4-31b-it` | 50 |

`openweight-large` à 10 explique à lui seul les rafales de 429 au démarrage :
c'est le modèle par défaut, donc le plus sollicité.

Le corps du refus est `{"detail":"10 requests per minute exceeded (remaining:
0)."}` : il ne nomme pas le modèle. Le proxy range donc le plafond sous le nom
qu'il a résolu pour la requête refusée, le nom court de la page d'état, et
c'est ce nom que `ALBERT_RPM` attend.

Le compte peut changer sans prévenir : redater la mesure avant de recopier ces
valeurs ailleurs.

### Ce que la régulation donne sous charge, mesuré le 2 septembre 2026

Session Crush du 2 septembre 2026 : 39 requêtes, pointe à 16 requêtes et
237 000 jetons dans la minute pour un plafond de 246 000. Spreader : 30
retenues. Portillon : 0. Refus 429 : 0.

Témoin d'assiette, même jour, 16 h 30 : 77 %, soit 267 227 jetons vus par le
proxy contre 348 189 facturés par Albert. Premier point de comparaison, avant
la bascule vers les jetons recalculés par vLLM.

Crush, 2 septembre 2026 au soir : 48 requêtes, 46 sur deepseek-v4-flash,
1,2 million de jetons d'entrée. Pic : 240 088 jetons dans la minute pour un
plafond de 246 000. Spreader : 40 retenues (15 fenêtre pleine, 26 lissages).
Portillon : 0. Refus 429 : 0. Refus après retenue : 0.

OpenCode, même soir, openweight-code : 17 tours, contexte de 585 à 35 244
jetons. Pic : 127 301 jetons dans la minute pour un plafond de 128 000.
Spreader : 14 retenues (8 fenêtre pleine, 6 lissages), la plus longue 30 s.
Refus 429 : 0. Une correction tool_calls_xml.

## Statuts HTTP et `Retry-After` relayés au client

Quand Albert (ou le passthrough Anthropic) renvoie une erreur, le proxy relaie
son vrai statut HTTP au client au lieu de l'aplatir en 500. Un 429 (quota) ou un
5xx d'Albert arrive donc tel quel et le client peut appliquer son propre backoff
plutôt que de recevoir une erreur opaque.

Deux statuts font exception sur les envois vers Albert : **502 et 503
n'atteignent plus le client**, repris indéfiniment (voir "Reprise sur panne
d'Albert"). Le 504 reste relayé : le modèle a pu traiter la requête, la
renvoyer la ferait payer deux fois.

Un échec de transport n'est pas un statut : une connexion qui expire avant
toute réponse remonte sans `StatusHint` et repart en 500.

En interne, l'erreur du backend porte un `StatusHint` (le statut à renvoyer et,
quand il est connu, la valeur de `Retry-After`), que la couche HTTP relit pour
construire la réponse. Le cooldown local du proxy (quota long terme, armé sur le
seul modèle en cause) est lui aussi renvoyé en 429, avec le temps restant en
`Retry-After`.

Sur le passthrough Anthropic, les en-têtes utiles de l'amont sont recopiés tels
quels : `Retry-After`, les quotas `anthropic-ratelimit-*` et `x-request-id`.

### `x-should-retry: false`

Le proxy encaisse déjà les 429 pour le compte du client, avec backoff et
cooldown. Si le client relance de son côté après l'échec final, deux boucles de
reprise se superposent et consomment deux fois le quota que le proxy venait de
protéger. Le proxy ajoute donc `x-should-retry: false` à sa réponse quand il a
lui-même tranché : retries épuisés, quota long terme reconnu ou refus local
pendant un cooldown. C'est une convention du SDK Anthropic, que Claude Code
respecte en désarmant sa boucle de reprise pour cette réponse.

L'en-tête accompagne aussi les statuts dont la relance ne peut rien changer
(400, 401, 403, 404, 422), y compris quand c'est le proxy qui les produit sur
une requête qu'il n'arrive pas à désérialiser.

À l'inverse, un 429 encore rattrapable ou un 5xx amont laissent la reprise du
client ouverte : le proxy n'a pas de verdict à imposer dans ces cas.

Ces trois informations (statut, `Retry-After`, consigne de reprise) sont
calculées au même endroit pour tous les endpoints, dans `src/http/erreurs.rs`.
`/v1/messages` en tire en plus le nom d'erreur de la nomenclature Anthropic
(`rate_limit_error` pour un 429, `invalid_request_error` pour un 400...), là où
toute erreur était auparavant présentée comme un `api_error` en 502.

### Reprise sur panne d'Albert

Un 502 ou un 503 signifie que la requête n'a pas atteint le modèle : frontal
nginx sans backend joignable ou modèle arrêté. La renvoyer ne coûte rien.

Elle repart après 6, 12, 24 puis 48 secondes, ensuite toutes les
`RETRY_PANNE_INTERVALLE_SECS` (défaut 60), sans **aucun** plafond de tentatives
contrairement aux 429 : jusqu'à ce qu'Albert réponde ou que le client
raccroche. `RETRY_ENABLED=false` la coupe avec le reste.

Elle n'arme pas de cooldown : indexé par modèle comme le quota qui le
déclenche, il ferait refuser localement, avec un 429 mensonger, un modèle qui
n'y est pour rien.

La page d'état reste le seul signal d'une panne : `src/backend/sante.rs` retient
par modèle la panne en cours et la dernière réponse obtenue, d'où le `down` ou
`online` de la liste des modèles, rien pour un modèle jamais appelé. Un 502,
venant du frontal, touche tout Albert : ligne à part.

## Normalisation du couple `tools` / `tool_choice`

L'API Albert attend un couple `tools` / `tool_choice` bien formé : pas de
tableau vide, pas de `tool_choice` sans les outils qui vont avec. Les clients en
mode agent envoient pourtant l'un et l'autre. Le proxy fait le joint. La
fonction `ajuster_outils` (`src/backend/albert_client/preparation.rs`) les met en
conformité juste avant la sérialisation de la requête, donc pour les deux
endpoints du proxy et non pour le seul `/v1/messages`.

**Tableau `tools` vide.** Claude Code envoie `"tools": []` sur ses requêtes
auxiliaires, par exemple la génération du titre de session. L'API répond alors,
et la requête entière est perdue :

```
400 Bad Request: `tools` must not be an empty array. Either provide at least
one tool or omit the field entirely.
```

Le champ est retiré et `tool_choice` avec lui puisqu'il n'a plus d'objet.

**`tool_choice` sans `tools`.** Le cas symétrique produit le refus inverse :

```
400 Bad Request: When using `tool_choice`, `tools` must be set.
```

Le champ resté seul est retiré.

**Liste d'outils non vide sans `tool_choice`.** Aucune erreur cette fois, mais
un comportement bien pire parce que silencieux : quatre des cinq modèles de
conversation d'Albert répondent par du texte là où ils auraient dû appeler un
outil, même sur une consigne impérative triviale à outil unique.
`deepseek-v4-flash` s'arrête après une phrase d'annonce, les autres rédigent
une longue réponse à la place de l'appel. Vu de Claude Code, l'agent commente
au lieu d'agir et rien dans les journaux ne signale d'anomalie. Le proxy
explicite donc la valeur `"auto"` dès qu'il transmet des outils.

Cette dernière normalisation est la seule à ajouter un champ que le client
n'avait pas envoyé. Elle reste sans effet sur le sens de la requête :
`"auto"` est la valeur que la spécification OpenAI donne déjà pour défaut en
présence d'outils et elle rend l'appel possible sans le forcer, un modèle
restant libre de répondre du texte quand c'est pertinent. Le proxy ne remplace
jamais un `tool_choice` fourni par le client.

## Mise en conformité de l'ordre des rôles (tool puis user)

L'API Albert attend une séquence de rôles où un message `tool` n'est suivi que
d'un autre `tool` ou d'un message `assistant`, jamais directement d'un `user`
(ou `system`). Les clients en mode agent (OpenCode, Claude Code via
`/v1/messages`) produisent pourtant une séquence `tool` puis `user` dès que
l'utilisateur envoie une nouvelle instruction juste après un tour d'outil.
L'API répond alors :

```
400 Bad Request: Unexpected role 'user' after role 'tool'
```

Avant l'envoi à Albert, la fonction `bridge_tool_to_user` (dans
`src/backend/albert_client/message_sanitize.rs`) insère un message `assistant`
minimal à chaque
frontière de ce type. Son contenu est une simple espace `" "` : un `content`
vide n'est pas accepté non plus et l'espace reste invisible pour le modèle. Cette
passe s'applique aux trois endpoints de conversation, car ils convergent
vers le même envoi.

## Formats de tool calls XML supportés

Le proxy détecte et corrige deux formats de tool calls XML :

### Format 1 : avec balise englobante `<tool_call>`

Certains modèles encapsulent la fonction dans une balise `<tool_call>` :

```xml
<tool_call>
<function=write_file>
<parameter=filename>toto.txt</parameter>
<parameter=content>Hello World</parameter>
</function>
</tool_call>
```

### Format 2 : sans balise englobante

D'autres réponses, observées notamment avec OpenCode, omettent cette balise et commencent directement par `<function=...>` :

```xml
<function=write>
<parameter=content>toto</parameter>
<parameter=filePath>/home/user/toto.txt</parameter>
</function>
```

**Détection automatique :** le parseur reconnaît le format utilisé et applique l'extraction appropriée :
- Si `<tool_call>` est présent : extraction par blocs `<tool_call>...</tool_call>`
- Sinon, si `<function=` est présent : extraction directe des blocs `<function=...></function>`

**Conversion en format OpenAI :**
Les deux formats sont convertis en structure JSON OpenAI standard :

```json
{
  "id": "call_xxxxxxxx",
  "type": "function",
  "function": {
    "name": "write_file",
    "arguments": "{\"filename\":\"toto.txt\",\"content\":\"Hello World\"}"
  }
}
```

Le proxy génère des identifiants uniques au format `call_` suivi de 24 caractères hexadécimaux, conforme au format OpenAI.
