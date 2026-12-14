# Feuille de route

Ce fichier ne garde que ce qui reste à faire. Les décisions déjà prises et
livrées sont dans le CHANGELOG et dans `docs/notes-techniques.md`.

## Fenêtre de contexte réellement servie

Livrée. Le plancher observé, plus grand `usage.prompt_tokens` accepté, sert de
fenêtre au refus suivant et survit au rechargement horaire.

- [ ] Observer en usage réel : un refus alors que le plancher est bas rabat la
  fenêtre trop bas pour une heure. Les clients qui lisent `max_context_length`
  s'y tiennent et ne la font pas remonter. Pi et jcode le lisent, Crush et
  DBeaver l'ignorent, Claude Code n'a pas été sondé.

## Proxy sortant (réseau filtré)

Sans objet, `reqwest` lit `HTTPS_PROXY` nativement. Documenté dans
`.env.example` et `docs/securite.md`. Vérifié sur deux cas, proxy injoignable
et proxy qui refuse en 407 : l'appel échoue sans repli en direct et les
identifiants ne fuient ni dans le journal ni dans la réponse.

Vérifié le 2026-09-02 : un 200 traverse un vrai proxy CONNECT, en réponse
directe comme en flux. Le journal du proxy montre un tunnel par client
`reqwest` et `ss` ne voit aucune connexion directe vers Albert.

## Quotas d'Albert

Livré le 2026-09-01 : prise de place sous verrou unique, quotas journaliers
appris des refus, relevé de la consommation du jour, plafond TPM en dur.

Le plafond RPM au démarrage est livré : le proxy le déduit du compte en
alignant les routeurs sur les modèles par rang de création. `ALBERT_RPM` ne
sert plus qu'à corriger une déduction fausse.

Le TPM par modèle est livré : même rang, même garde-fou. L'avertissement sur
les plafonds sans nom de modèle ne sort plus que si le rattachement échoue. Il
nomme alors le routeur absent et son modèle.

- [ ] Surveiller l'issue #641 d'OpenGateLLM : elle remplace le système de types
  par des capacités et touche au concept de routeur dont dépend l'alignement.
  Fermée, elle permet de lire `input_modalities` et de retirer la table
  `MODELES_VISION`. La veille (`surveiller-api.py`) suit son état.
- [x] Issue #1086 d'OpenGateLLM, close le 2026-11-13 : `/v1/limits` nomme le
  modèle de chaque quota. Le proxy la lit depuis le 2026-11-14 et retombe sur
  `/v1/me` tant qu'Albert ne la sert pas. Quand elle sera déployée, retirer le
  rattachement par rang (`plafonds::aligner`) et ses tests.
- [ ] Relayer `/v1/limits` aux clients, comme `/v1/me` et `/v1/usage`. Vu le
  2026-12-13 : Albert 0.9.6 sert `/v1/limits` et ne met plus les plafonds dans
  `/v1/me`. Un client pointé sur le proxy n'en voit donc plus aucun :
  l'extension Albert Correcteur affiche "Aucune limite déclarée" et ne règle
  plus son délai sur le RPM.
- [ ] Libellé du TPD. Aucun refus journalier n'a encore été vu : le code
  accepte deux formes plausibles, `input tokens per day` et `tokens per day`.
  À réduire à une seule dès qu'un vrai refus en montre une.

Assiette du comptage TPM. Etalab veut ne plus compter que les jetons
recalculés par vLLM, sans date. Confirmé sur Tchap le 2026-09-09 : l'historique
est décompté en entier aujourd'hui, la prise en compte du cache est en cours,
sur les jetons réellement en cache dans le moteur. Albert envoie
`usage.prompt_tokens_details.cached_tokens` depuis le 2026-09-13 mais facture
toujours le cache (429 mesurés) : la fenêtre compte l'entrée entière. Voir
`docs/notes-techniques.md`.
- [ ] Retrancher le cache de la fenêtre TPM le jour où une mesure montre
  qu'Albert ne le facture plus (témoin d'assiette de
  `src/sluicer/journee/releve.rs`, compteur de 429 sur une session d'agent).
- [ ] Deux questions posées à Etalab restent sans réponse : comment le nombre
  de jetons est évalué (usage du moteur ou ratio de mots) et comment le cache
  pèsera sur le TPM. La prédiction au départ en dépend, pas seulement la
  confirmation.
- [-] Signaler à Etalab : `usage.prompt_tokens` vaut zéro dès que le contenu
  d'un message est une liste de parties, même du texte seul. Mesuré le
  2026-10-12 sur quatre modèles. Plus rien à signaler : le 2026-12-02, les
  quatre modèles de chat comptent une liste de texte (hors flux).

## Liste des modèles

Livré le 2026-10-07 : la liste est relue chaque heure, même sans trafic. Un
modèle disparu sort en WARN. Un alias réaffecté aussi, depuis le 2026-10-09.

- [ ] Pannes courtes : la liste est relue chaque heure, le compte toutes les
  six heures. Une panne plus brève reste invisible, comme celle du 2026-10-07.
  Avant de resserrer, mesurer si `/v1/models` et `/v1/limits` comptent dans
  les quotas.

## Pastille "reasoning" sur la page d'état (PR 105)

- [ ] Vers le 2026-12-23 : sans nouvelle d'alnguyen, invité le 2026-12-09
  dans la PR 105, la coder nous-mêmes. Même chemin que `tools` :
  `compter_outils` repère aussi un `reasoning` ou `reasoning_content` non
  vide, compteur `reponses_raisonnement` (`#[serde(default)]`, état
  persistant), filtre `> 0` côté page, couleur à elle. Aucune table de noms :
  la pastille dit "a déjà raisonné", pas "sait raisonner".

## Contournements d'Albert : lesquels servent encore

Albert change ses modèles, le proxy garde des corrections écrites pour des
refus d'hier. Mesuré le 2026-09-02, une requête par cas en direct sur Albert,
sur openweight-large, -medium et -small.

Toujours nécessaire, ne pas toucher :

- Appels d'outils en texte : openweight-code répond en `<tool_call>`,
  openweight-medium en `[TOOL_CALLS]`. Seul openweight-large rend du JSON.
- Identifiants d'outil : medium et small valident sur `^[a-zA-Z0-9]{9}$`.
- Repli des `system` en cours de conversation, pas de `chat_template_kwargs` :
  400 sur medium et small (tokenizer Mistral).
- Pont entre `tool` et `user` : 400 sur medium seul. small l'acceptait sur sept
  passes le 2026-09-04, alors que la mesure du 2026-09-02 le disait refusé.
- Traduction `/v1/messages` et `/v1/responses` : Albert répond 404.

Fréquence sur un agent réel, session Crush du 2026-09-02 : 7 requêtes, 7 ponts
`tool` -> `user` et 7 raccourcissements d'identifiants. Un agent à outils
déclenche les deux à chaque tour.

Nuance : openweight-large accepte le `user` après `tool` et l'identifiant
long (mesuré 200 les deux). Ces deux rejets sont certains sur medium et
small. Le bilan de la page d'état ne le sait pas, il classe sans regarder le
modèle.

Ces corrections ne coûtent rien tant qu'elles ne se déclenchent pas. Une
variable à `false` par défaut casserait medium, small et code au premier appel
d'outil. Pas d'interrupteur. "Accepté aujourd'hui" ne suffit pas non plus à
supprimer : le catalogue change. On garde et on rejoue le script.

- [x] Suppression de `tool_calls: []` : gardée, décidé le 2026-09-04. Les six
  modèles l'acceptent, elle n'évite donc plus de 400 et sort de `REJET_ALBERT`.
  Mais le prochain modèle peut la redemander : cinq lignes inertes valent
  mieux qu'un 400 chez un utilisateur.
  Revu le 2026-10-10 : toujours acceptée, elle passe derrière
  `RETRAIT_TOOL_CALLS_VIDES`, coupée par défaut.

### Identifiants d'outil : la règle et ce qu'elle a corrigé

Corrigé le 2026-09-04. vLLM tronque l'identifiant à ses neuf derniers
caractères s'il en compte plus de neuf (`truncate_tool_call_ids` dans
`vllm/tokenizers/mistral.py`), puis mistral-common valide `^[a-zA-Z0-9]{9}$`
(`_TOOL_CALL_ID_REGEX`). D'où l'erreur qui cite les neuf derniers caractères
et non l'identifiant envoyé.

`shorten_id` ne réécrivait qu'au-delà de neuf caractères : il traitait le cas
qu'Albert accepte de toute façon et laissait passer les deux qui cassent, un
identifiant trop court et un identifiant de neuf caractères non alphanumérique.
Devenu `conformer_id`, qui réécrit tout ce qui ne passe pas la regex. Seules
les entrées refusées changent de sortie.

Mesuré sur medium et small, mêmes verdicts : `123456789` et
`call_0Ouv...123456789` passent, `c1`, `abcdefgh` et `abc-defgh` sont refusés.
Les quatre autres modèles n'ont pas ce filtre. Les trois refus se rejouent,
cas 06, 07 et 08 de `scripts-test/utilite-proxy/`.

- [x] Réparation du JSON des arguments : ne pas supprimer. Décidé le
  2026-09-04. L'entrée mélangeait deux mécanismes.

  La normalisation d'une chaîne vide en `{}` (`json_repair.rs:50`) traite un
  cas légal, la convention des appels d'outil sans paramètre. Elle n'a rien
  d'une réparation et se garde sans discussion.

  La réparation structurelle ne se supprimera pas sur une preuve d'absence :
  aucune source ne couvre le parc (voir ci-dessous) et les modèles qui
  produisent le défaut sont justement ceux qu'on n'observe pas. Le coût est
  asymétrique, cinq lignes inertes contre un appel d'outil cassé en silence.

- [x] Script de mesure posé dans `scripts-test/utilite-proxy/` : neuf
  cas, six modèles, plusieurs passes, motif de chaque refus. Le rejouer quand
  Albert change ses modèles.
  Rejoué le 2026-10-12, trois passes : mêmes refus sur medium et small.
- [ ] Fonctionnalités qui semblent inutiles, mesure du 2026-10-17 (six
  modèles, trois passes). Règle : on ne retire rien, on les coupe par défaut
  avec une variable du `.env`, au cas où Albert les redemanderait.
  - [x] Retrait des `tool_calls` vides (cas 01) : acceptés par les six
    modèles. Coupé par défaut, variable `RETRAIT_TOOL_CALLS_VIDES`.
  - Identifiant d'outil de plus de neuf caractères (cas 02) : accepté par les
    six modèles, mais pas de code à part. Il fait partie de `conformer_id`,
    encore utile pour les cas 06, 07 et 08. Rien à couper.
  - Appel d'outil écrit en texte (cas 09) : 0 sur 6, mais le cas ne provoque
    aucun appel en texte, donc non mesuré. Remplacé par les cas 10 (XML), 11
    (crochets) et 12 (DSML), une passe le 2026-10-17 : le proxy convertit les
    18 couples, Albert en direct n'en accepte que 6. Reste actif, variable
    `CORRECTION_APPELS_OUTIL_TEXTE` déjà là.
  - `chat_template_kwargs` (cas 05) : refusé des deux côtés, le proxy n'y
    change rien. Pas une correction.
  - Reprise sur 429 : pas de cas dans `mesurer.sh`. Forcer un 429 coupe aussi
    Crush et le pi4, qui partagent les plafonds du compte (50 requêtes par
    minute sur large, 100 sur medium). Mesure passive : poser
    `ETAT_PERSISTANT=true`, lire `reprise` dans l'état après une semaine. À 0,
    couper par défaut avec `RETRY_ENABLED=false`, sans supprimer le code.
- [x] Cas 10, 11 et 12 ajoutés pour provoquer un appel écrit en texte.
- [ ] Rejouer les cas 10, 11 et 12 sur plusieurs passes : en direct,
  deepseek-v4-flash a accepté les trois formats sur une passe.
- [x] `appel-outil.sh` : contrôler la clé au départ et dire d'où elle vient,
  comme `mesurer.sh`. Fait le 2026-11-18.

### Arguments irréparables vus avec Cherry Studio

Le 2026-09-20, sur openweight-large, un agent Cherry Studio 2.1.0 écrit un
script Python puis un fichier. Deux appels d'outil de suite, `PowerShell` puis
`Write`, sortent en `Arguments JSON irréparables`. Le client abandonne après
2 min 11 s. Aucune requête n'a échoué côté proxy.

La réparation ne traite pas ce défaut. Deux formes possibles ici, vu que le
modèle écrit un script multiligne et des chemins Windows : un saut de ligne
réel dans une chaîne ou un échappement invalide comme `\U` dans `C:\Users`.
Les deux s'échappent sans rien deviner.

Depuis le 2026-10-12, le `WARN` donne l'erreur du parseur et le texte autour
du défaut. Huit essais en direct sur openweight-large le même jour : défaut
non reproduit.

- [ ] Classer le défaut à sa prochaine occurrence, puis décider si la
      réparation l'absorbe.

### D'où viennent les journaux et ce qu'ils ne voient pas

Relevé du 2026-09-04, à refaire avant toute conclusion : aucune source
existante ne mesure la fréquence de ces corrections sur le parc.

Le journal systemd ne voit que le trafic passé par le service. Les sessions
Crush et OpenCode du 2 septembre au soir, 48 requêtes sur `deepseek-v4-flash`
et 17 tours sur `openweight-code` relatées dans `docs/notes-techniques.md`,
n'y figurent pas : le journal local de ce jour-là est vide. Le trafic sur les
modèles non couverts par la mesure est donc invisible et un "zéro" y est un
artefact de la source.

Les étiquettes de correction n'entrent jamais dans le journal. Elles vont de
`preparation.rs:96` aux compteurs de `src/metriques/`, que `etat.json`
conserve entre deux démarrages depuis la v0.19.0. Dans le journal, seuls les
`WARN` de `tool_call_args_repair.rs` en laissent une trace.

Sur 60 jours, le service du pi4 compte 402 requêtes dont 398 sur
`openweight-large`, celui du poste 35 dont 31 : 98 % d'un seul modèle. Le
journal compte aussi quatre arguments irréparables, tous des cas où le modèle
avait émis autre chose que du JSON. Un client, un modèle : la preuve est la
mesure directe, pas ce journal.

## Catalogue d'Albert au 1er décembre 2026

Courriel de la DINUM du 2026-11-27. Retirés : Qwen3-Coder-30B,
Mistral-Small-3.2-24B, Qwen3-VL-Embedding-8B et LightOnOCR-2-1B.
openweight-code passe provisoirement sur deepseek-v4-flash, openweight-medium
sur gemma-4-31b-it, openweight-ocr sur lightonocr-3-4b.

- [x] Lire le journal au premier démarrage après la bascule : les plafonds
  doivent encore se rattacher aux modèles, alors que quatre routeurs
  disparaissent et qu'un autre est créé. Lu le 2026-12-02 sur le poste et le
  pi4 : chaque modèle a ses plafonds, aucun 503.
- [x] Rejouer `scripts-test/utilite-proxy/` : medium n'est plus un Mistral.
  Ses contournements (identifiants, `system`, pont `tool` -> `user`,
  `[TOOL_CALLS]`) ne lui servent peut-être plus. small en reste un. Mesuré le
  2026-12-02 : identifiants et pont `tool` -> `user` ne servent plus à aucun
  des quatre modèles, `system` seulement à small. La conversion des appels
  écrits en texte reste utile.
- [x] Vers le 2026-12-09, relancer `mesurer.sh`. Si les cas 02, 03 et 06 à 08
  restent à zéro, couper les identifiants et le pont `tool` -> `user`, une
  variable du `.env` chacun. Fait le 2026-12-10 : `TOOL_CALL_ID_REWRITE` et
  `TOOL_USER_BRIDGE`, coupées par défaut.
- [ ] Surveiller small (Mistral) : sur un 400 d'identifiant ou de `user` après
  `tool`, rétablir la correction par sa variable.
- [x] Mesurer si lightonocr-3-4b lit une image par le chat, puis décider de
  l'ajouter à `MODELES_VISION`. L'entrée de Mistral-Small y devient inerte : on
  la laisse. Fait le 2026-12-02 : il la lit, il est dans la table.
- [x] Mettre à jour le tableau des modèles de `docs/documentation.tex` (medium,
  code, ocr) et recompiler le PDF dans le même commit. Fait le 2026-12-02.
- [x] Changer l'exemple `ALBERT_FALLBACK_SONNET=openweight-code` de
  `.env.example` : il enverra Sonnet sur DeepSeek, puis sur un alias retiré.
  Fait le 2026-12-01, l'exemple passe à `openweight-large`.
- [ ] Le jour où l'alias openweight-code disparaît (la DINUM promet un
  préavis) : relire les guides clients et les `.env` qui le nomment.

## Veille amont : en attente d'un signal

Relevé du 2026-11-23 : Albert est en OpenGateLLM 0.9.3 et rien n'oblige à
changer le code. Le même jour, deepseek-v4-flash, gemma-4-31b-it et
gpt-oss-120b ont accepté un `max_tokens` égal à leur fenêtre, comme le fait
vLLM depuis la 0.32. Les modèles Mistral et Qwen le refusent encore : ils
tournent sur un vLLM plus ancien et leurs contournements restent utiles.

- [x] Albert passe en 0.9.4 (mail de la veille) : passer
  `scripts-test/avant-release/fumee.sh` et `scripts-test/utilite-proxy/`, car
  OpenGateLLM y monte le SDK openai en version 3. Passés le 2026-12-02.
  Rattrapage DSML gardé.
- [ ] Fin décembre, lire les journaux du poste et du pi4. Aucune correction
  DSML depuis le 2026-12-01 : couper le rattrapage, avec une variable du
  `.env`.
- [ ] Un 503 "Model is too busy" au journal : c'est le refus d'admission QoS
  d'OpenGateLLM 0.9.3. Le proxy le traite comme une panne : il ignore son
  `Retry-After` et marque le modèle en panne sur la page. Respecter ce délai
  et ne plus compter la panne. Aucun cas vu au 2026-11-23.
- [ ] Un ticket sur deepseek ou sur les appels d'outil : le régler avant de
  couper le rattrapage DSML. Personne n'a vérifié le cas exact du ticket 95
  (balise fermante seule) sur un vLLM corrigé.

## Indispensable à tout utilisateur d'Albert

Objectif posé le 2026-09-13 : que le proxy vaille pour tout client de l'API
Albert, pas seulement pour les contournements, qui disparaîtront. Les pistes
suivent l'ordre où elles se font.

- [x] Couvrir toute l'API Albert : embeddings et rerank par le régulateur,
  collections, documents, chunks et search relayés tels quels (PR 64, 65).
  Vérifié avec Camille pour le chat et le rerank, avec `scripts-test/avant-release/fumee.sh`
  pour les embeddings et `GET /v1/collections`.
- [x] Essayer le dépôt d'un document et une recherche via le proxy : fait à la
  main le 2026-09-13. Création de collection, dépôt multipart, liste, recherche,
  chunks et suppression passent tous.
- [x] Compteurs persistants : les cumuls de la page d'état survivent au
  redémarrage dans `etat.json` (PR 66).
- [x] Cache local des embeddings et du rerank : un corps identique repart du
  disque, sans appel ni jeton facturé.
- [x] Compter `/v1/search` dans le régulateur : route régulée à modèle
  implicite openweight-embeddings, qu'Albert facture en embeddings (mesuré
  dans `/v1/me/usage` le 2026-09-13).
- [x] Une variable du `.env` pour conserver ou non les statistiques au
  redémarrage (`ETAT_PERSISTANT`, défaut `false`). Les effacer demande toujours
  d'arrêter le proxy et de supprimer `etat.json`.
- [ ] Le dépôt d'un document (`POST /v1/documents`) vectorise aussi en
  embeddings, 46 jetons pour trois lignes, hors fenêtre. À réguler si les dépôts
  en masse font tomber des 429.
- [-] Jetons par client avec budget : Albert donne une clé par compte, sans
  sous-comptes. Des jetons nommés, avec plafond par jour et priorité dans le
  régulateur, pour donner l'accès sans donner sa clé. Impose de traiter
  l'exposition réseau et TLS : une version à part.
  Écartée le 13 septembre 2026 : un proxy par poste, pas de proxy partagé.
- [-] Équité entre clients : un tour de rôle par client au portillon, livré le
  2026-10-12, retiré le 2026-11-03. Albert ne compte pas les requêtes en
  cours : quand la place se libère, toutes les requêtes en attente partent
  ensemble et l'ordre ne change plus rien.
- [-] PDF et images pour les clients qui ne savent pas : extraire le texte d'un
  PDF joint, router une image vers un modèle vision d'Albert, remettre le
  résultat dans le prompt. Mesure préalable faite le 2026-09-13 : vision et OCR
  passent par le chat, `/v1/ocr` n'a pas besoin d'être relayé.
  Mesuré le 2026-10-12 : un modèle sans vision ignore l'image en silence et
  répond 200. Un PDF est refusé en 400, en `file` comme en `image_url`.
  Écartée le même jour : lire une pièce jointe n'est pas le rôle du proxy.
  L'outil `ocr` du LLM-Kit s'en charge, scans compris.
- [x] albert-atelier derrière le proxy : son `api_base` vise le proxy depuis le
  2026-09-13.
- [x] Tenir un client qui envoie plus vite que le quota. Observé le 2026-09-16
  avec open-code-review sur 127 fichiers : huit sous-tâches simultanées à
  83 000 jetons chacune, fenêtre montée à 850 % du TPM, 171 refus remontés au
  client sur 498 requêtes. Le portillon réserve sur une estimation d'avant
  l'envoi : fenêtre vide, huit requêtes voient toutes de la place et partent
  ensemble. Deux pistes, à mesurer : un plafond de requêtes simultanées par
  modèle (le portillon en tiendrait le compte) ou dire au client ce qui
  l'attend, par un en-tête de réponse ou une ligne du journal quand la fenêtre
  passe un seuil.
  Le même soir, réglé côté client : 146 requêtes sans un seul refus, à 2 937
  jetons chacune au lieu de 274 000, en découpant le scan par dossier pour que
  la mémoire de l'outil n'ait pas le temps de gonfler. Réglages notés dans
  `~/Nextcloud/AI/open-code-review/`. Livré côté proxy le 17 septembre 2026 :
  une requête dont le plancher (octets nets / 6, images base64 déduites)
  dépasse déjà le TPM du modèle est refusée en 400 avant l'envoi, sans
  réserver de place ni passer par la reprise. Depuis le 2026-10-12, une
  requête sous ce plancher mais estimée au-dessus du TPM ne part qu'une fois :
  le 429 d'Albert devient un 400, sans reprise. Ne pas s'appuyer sur la fenêtre de
  contexte du modèle pour resserrer ce refus : elle est parfois déclarée au
  double de ce qu'Albert sert.

  Images : corrigé le 2026-10-12, la prédiction part des octets nets. Mesuré le
  même jour : Albert ne compte pas une image en base64.
- [ ] Reprendre une requête dont l'envoi échoue avant toute réponse, connexion
  coupée ou refusée, au lieu de rendre un 500. Vu le 2026-10-12 en coupant le
  VPN : jcode relance seul, Crush lâche la connexion sans erreur. À décider :
  le nombre de tentatives, les délais dépassés à exclure, le double comptage
  dans la fenêtre si Albert a déjà reçu la requête. Ne vaut qu'avant le
  premier octet rendu au client.

## Page de statut d'Albert : ce qui reste à en reprendre

`albert.status.etalab.gouv.fr` est un Gatus : 18 sondes en trois groupes
(modèles Mistral, modèles openweight, services), 50 relevés gardés par sonde,
JSON ouvert sur `/api/v1/endpoints/statuses`.

Repris le 2026-09-23 : les conditions affichées comme verdicts, six critères
par modèle dans le pli de la carte des appels aboutis, avec le seuil de p95 à
10 s emprunté tel quel à Gatus ; et l'historique par heure, un histogramme des
24 dernières heures nourri par les seaux de `src/metriques/disponibilite.rs`.

Repris le 2026-10-12 : le journal des vingt dernières pannes (gardé dans
`etat.json`), le ruban des cinquante derniers échanges par modèle (en mémoire),
le temps de réponse moyen par heure. Les modèles sont rangés par famille dès
que la carte en compte deux.

Écartés le 2026-09-23, à rouvrir si la carte reste plate à l'usage : les
rangées de segments sous les critères chiffrés (p95, contexte, refus) et la
pastille verte sur chaque ligne. La pastille contredit la règle de la carte,
rien quand tout va bien pour que l'alerte se voie.

Pas repris du tout :

- La sonde active périodique, le cœur de Gatus. Elle consomme le quota que le
  proxy passe son temps à protéger. C'est aussi ce qui permet à Gatus de dire
  quelque chose d'un modèle au repos : le proxy répondra toujours inconnu là où
  Gatus affiche vert.
- L'expiration du certificat TLS (`[CERTIFICATE_EXPIRATION] > 48h`). Le proxy
  ne la voit pas : il verrait un échec de connexion, sans la date.
- Le groupe des services (Playground, Swagger, documentation, recherche). Le
  proxy ne les appelle pas, il n'a rien à en dire.
- Le tri, le filtre et la limite de cent relevés. La carte tient en dix lignes.
- Une page de statut publique. Les pages locales restent réservées à
  l'interface de bouclage.

## Référencement dans la documentation d'Albert

`guides/code.md` de `betagouv/doc.albert-api` recommande llm-proxy pour Pi.
Le fichier s'appelait `guides/ide.md` jusqu'à début octobre 2026 ; la citation a
survécu au renommage.

Trois erreurs signalées sur Tchap le 2026-09-18 : une route `/v1/completions`
que le proxy n'a pas, un lien vers `pi.md` seul au lieu du dossier,
`STREAM_ENABLED=false` prescrit pour Pi alors que le flux marche.

`/v1/completions` ne sera pas implémentée : Albert ne la sert pas et le FIM
demande des jetons spéciaux qu'on ne peut pas passer par `chat/completions`.

- [x] Proposer la PR si le signalement reste sans suite : PR 9 ouverte le
  2026-10-13, avec deux erreurs de plus (`thinkingFormat` de Pi, lien des
  clés en 404).
- [x] Dire dans le README ce qu'on s'engage à maintenir. Fait le 2026-11-18.

## Démarrage automatique et clé sous Windows (#100)

- [ ] Revoir les scripts de démarrage automatique avant de les mettre dans
  les archives. Ils ignorent le `.env` posé à côté d'eux et en créent un
  second, sans clé. Le `.cmd` risque aussi d'alerter un antivirus, non mesuré.
- [ ] Vérifier sur un vrai Windows les droits de `C:\` cités dans la fiche de
  sécurité : `icacls C:\llm-proxy\.env`.
- [-] Clé dans le Gestionnaire d'identification Windows : écartée le
  2026-11-01. Le coffre n'arrête pas un outil lancé sous le même compte. À
  rouvrir si d'autres utilisateurs la demandent.
- [x] Clé encodée au repos dans le `.env` : la réécrire encodée au démarrage
  si elle est en clair. Échappe au scan par mot-clé, pas à un outil qui vise
  le proxy. Proposé à Ivan le 2026-11-01 (#100), fait le 2026-11-02 sous
  `ALBERT_API_KEY_CRYPT`.

## Version 1.0.0

Demandée par Jérôme le 2026-09-13. Une 1.0.0 promet de ne plus casser
l'interface sans passer en 2.0. Pas avant :

- [ ] Écrire le contrat d'interface dans le manuel : variables d'environnement,
  routes, JSON de `/status` et de `/proxy/attente`.
- [ ] Découpler le JSON de `/status` des structures internes : renommer un
  champ interne le change aujourd'hui.
- [ ] Tenir un mois sans changement cassant de configuration ni de `/status`
  (compteur reparti le 16 septembre 2026 avec la 0.21.0 : deux défauts et deux
  champs de `/status` changés le même jour ; pas de 1.0.0 avant la mi-octobre).
- [ ] Attendre qu'Albert se stabilise : comptage du cache et plafonds du compte
  changent encore sans prévenir.

## Prochaine publication

- [ ] Recompiler `docs/documentation.pdf` : trois passes, puis vérifier la
  table des matières.
- [ ] Dater la section `[Non publié]` du CHANGELOG.
- [ ] Passer `scripts-test/avant-release/fumee.sh` après l'installation du binaire.
