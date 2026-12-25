# Journal des modifications

Toutes les modifications notables de ce projet sont documentées dans ce fichier.

Le format s'inspire de [Keep a Changelog](https://keepachangelog.com/fr/1.0.0/)
et ce projet suit le [versionnage sémantique](https://semver.org/lang/fr/).

## [Non publié]

### Documentation
- `services/service_linux.md` : corriger à la main une unité installée avant la 0.30.0, dont le cycle de dépendances peut aussi faire échouer la connexion automatique de KDE. Relancer `service_linux.sh` ne met pas l'unité à jour, contrairement à ce qu'indiquait la 0.27.0.

## [0.32.0] - 2026-12-19

### Ajouté
- Guide de configuration de Claude Agent ACP, pour les éditeurs compatibles ACP (`docs/clients/claude-agent-acp.md`). Écrit par csantosb. (#107)
- Le proxy relaie `GET /v1/limits`, les plafonds du compte par modèle. Albert les a retirés de `/v1/me` dans sa version 0.9.6.
- `GET /v1/models/{nom}` rend un seul modèle, sous n'importe lequel de ses noms.
- `/status` expose `tool_call_id_rewrite` et `tool_user_bridge` dans `config`. La page d'état les affiche avec les autres réglages.

### Modifié
- `/v1/chunks` n'est plus relayée : Albert l'a remplacée par `/v1/documents/{id}/chunks`, qui passe déjà.
- Le proxy ne lit plus les plafonds du compte que sur `/v1/limits`. Le repli sur `/v1/me` et le rattachement par rang sont retirés.
- Le plafond TPM commun à tous les modèles est retiré. `/status` perd `tpm_plafond` et `sluicer.plafonds.tpm` ; les plafonds par modèle restent dans `sluicer.plafonds.tpm_modeles`.
- Par défaut, le proxy ne réécrit plus les identifiants d'appel d'outil ni n'insère de tour assistant entre `tool` et `user`. Les quatre modèles de conversation d'Albert acceptent les deux depuis le 2 décembre (`scripts-test/utilite-proxy/mesurer.md`). `TOOL_CALL_ID_REWRITE=true` et `TOOL_USER_BRIDGE=true` les rétablissent.

### Corrigé
- Un modèle saturé (503 "Model is too busy") n'est plus montré en panne. Le proxy attend le délai donné par Albert avant de réessayer.
- `REASONING_POLICY=actif` ou `coupe` agit enfin sur gemma (openweight-medium) : le proxy pose `enable_thinking` à côté de `thinking`, que gemma ignorait.
- `dsh-albert.mjs` écarte `openweight-ocr` par son nom : sa fenêtre ne l'écarte plus et Albert lui refuse les outils (400).
- Page d'état : la légende des 24 h écrit "pannes : hier 20 h" au lieu de "pannes à hier 20 h".

## [0.31.1] - 2026-12-02

### Modifié
- Page d'état : la carte modèles liste aussi les modèles sans fenêtre de contexte, comme `openweight-audio`.
- Dans `/status`, `fenetre` et `declaree` de `fenetres_contexte` sont nuls pour ces modèles. Un script qui y attend toujours un nombre doit le prévoir.

### Corrigé
- Les lanceurs Claude Code démarrent sur openweight-large. Ils prenaient la première entrée de `/v1/models`, aujourd'hui un modèle d'embeddings de 8192 jetons : Claude Code répondait `Context limit reached` à chaque message. (#104)
- `openweight-ocr` est annoncé avec la vision : lightonocr-3-4b lit une image par le chat.
- Page d'état : les infobulles de charge des modèles parlent désormais de la limite d'Albert. Depuis OpenGateLLM 0.9.4, la couleur ne vient plus de la file d'attente.

## [0.31.0] - 2026-11-26

### Ajouté
- Guide de configuration de whisper.el, la dictée d'Emacs (`docs/clients/whisper-el.md`). `whisper-translate` reste à `nil` : Albert ne sert pas `/v1/audio/translations`. Configuration de csantosb. (#103)
- Quand une connexion vers Albert est coupée dès l'ouverture, le proxy le signale une fois et conseille de changer de réseau ou de compiler avec `--features reqwest/native-tls` : certains équipements réseau rejettent le ClientHello de rustls alors qu'ils laissent passer celui d'OpenSSL. README et documentation PDF décrivent le contournement. (#90)

### Corrigé
- Consommation du jour fausse depuis Albert 0.9.3 : la page d'état donnait à chaque modèle le total du compte. Albert ignore désormais `models` et ne filtre que sur `model`, avec le nom de routeur exact et une seule valeur par appel. Le relevé fait un appel par nom du modèle et garde le plus grand total.

## [0.30.0] - 2026-11-18

### Modifié
- Le proxy relève les plafonds du compte sur `GET /v1/limits`, qui nomme le modèle de chaque quota. Il retombe sur `GET /v1/me` tant qu'Albert ne la sert pas (0.9.2). Le rattachement par rang ne sert plus qu'à ce repli : la prochaine version d'Albert trie `/v1/models` par nom et le rang se serait trompé sans le dire.
- Relais du compte : `/v1/me` et `/v1/usage` s'ajoutent à `/v1/me/info` et `/v1/me/usage`, qui restent servies. Côté Albert, le proxy n'appelle plus que les nouveaux noms : `/v1/me/info` disparaît après la 0.9.2.
- `scripts-test/veille/surveiller-api.py` relève aussi les modèles d'Albert avec leurs champs et la dernière release vLLM. Il imprime le relevé entier, sans webhook : hermes le compare chaque jour et n'écrit un mail que si le code doit changer (`consigne-hermes.md`). `compte-rendu.py` dit chaque lundi si la veille a tourné.
- README : une section dit ce qu'on s'engage à maintenir.
- `appel-outil.sh` vérifie la clé au départ et dit d'où elle vient, comme `mesurer.sh`.

### Corrigé
- Albert injoignable : la liste de secours de `/v1/models` sortait les modèles sans `model_type`. Un client qui les découvrait à ce moment-là proposait embeddings, rerank et audio dans son menu (Albert Correcteur, maintenance du 2026-11-18). La table garde le type déclaré au dernier chargement et la liste de secours le rend.
- Sous KDE, le service systemd utilisateur ne démarrait parfois pas à l'ouverture de session. drkonqi 6.8.2 crée un cycle d'ordonnancement ; pour le casser, systemd supprime un job de la boucle, parfois celui de llm-proxy. L'unité ne dépend plus de `basic.target`. Régénérer les unités déjà installées.

## [0.29.0] - 2026-11-10

### Modifié
- Page d'état : chaque pastille des échanges récents donne au survol la date et l'heure de l'échange. Dans `/status`, `ruban` devient une liste de `{issue, unix}`. Les barres horaires de la veille portent "hier".

### Corrigé
- Vision annoncée fausse pour tous les modèles : depuis septembre, Albert les déclare tous `text-generation`. Crush refusait alors toute image. Le proxy reconnaît gemma-4-31b-it, openweight-medium et openweight-small par leur nom, en attendant que l'issue OpenGateLLM 641 donne les capacités de chaque modèle. Sur la page d'état, la pastille "vision" en contour signale cette vision déduite par le proxy.

## [0.28.0] - 2026-11-09

### Modifié
- Lanceurs Claude Code (`claude-albert.sh`, `claude-albert.ps1`) : Claude Code démarre en mode `manual` et demande avant chaque action, car derrière le proxy le mode auto ne peut pas vérifier les commandes. Les lanceurs coupent aussi le trafic non essentiel vers Anthropic.
- Plus de tour de rôle entre clients au portillon. Les requêtes en cours ne comptant plus, toutes celles qui attendent partent ensemble quand la place se libère.

### Corrigé
- Une panne qu'Albert signale en plein flux (`event: error`, OpenGateLLM 0.9) coupe maintenant la réponse : le client reçoit l'erreur au lieu d'une fin en `stop`. La fenêtre compte ce flux coupé, comme Albert.
- Carte `empreinte` vide depuis Albert 0.9, qui envoie `usage.impacts` au lieu de `usage.carbon`. Le proxy relaie les deux champs et cumule `impacts`, sinon `carbon`.
- La fenêtre compte désormais une requête à la fin de sa réponse, comme Albert 0.9.1, pas à son départ. Les requêtes en cours ne retiennent plus les suivantes : Albert les ignore quand il en accepte une nouvelle. Le proxy libérait la place trop tôt dès qu'une réponse durait plus de 3 s, d'où des salves de 429 sous forte charge.
- Greffon OpenCode `albert-modeles.js` : le premier `opencode models` d'une instance neuve ne montrait que les modèles écrits dans `opencode.json`, la découverte n'arrivant qu'au passage suivant. Le greffon interroge maintenant `http://127.0.0.1:8080/v1` dès son chargement ; une autre adresse, un proxy protégé ou arrêté gardent l'ancien fonctionnement.

## [0.27.0] - 2026-11-02

### Ajouté
- `ALBERT_API_KEY_CRYPT=true` : le proxy encode au démarrage la clé Albert du `.env` (`crypt:...`). Un scan qui cherche `sk-...` ne la trouve plus. Désactivé par défaut. (#100)
- `llm-proxy --key` affiche la clé Albert en clair, encodée ou non, pour un outil qui en a besoin. (#100)

### Modifié
- La fenêtre TPM compte comme Albert 0.9.1 : l'entrée plus la sortie, moins 80 % des jetons servis par le cache. Elle comptait le cache en entier et retenait trop longtemps les agents qui profitent du cache. `TPM_REMISE_CACHE` règle la remise, `0` rend l'ancien compte.
- Le proxy lit les plafonds de chaque modèle dans les en-têtes `x-ratelimit-*` qu'Albert joint à ses réponses depuis sa 0.9.1. Ils l'emportent sur le compte et sur `ALBERT_RPM`. La page d'état les marque "en-têtes".
- Un 429 ne compte plus dans la fenêtre : Albert 0.9.1 ne le compte plus. La requête refusée garde sa place pour la reprise. `REFUS_DANS_FENETRE=true` rend l'ancien compte.

### Corrigé
- Les 429 d'Albert 0.9.1 ("Token limit per minute exceeded.") sont de nouveau reconnus comme des refus de jetons ou de requêtes. Le journal affichait "R/T" au lieu de "TPM". Les anciens textes restent lus.
- Service Linux (`services/service_linux.sh`) : l'unité ne s'ordonne plus après `graphical-session.target`. Sous KDE Neon, cette ligne fermait un cycle avec `default.target` et systemd pouvait annuler le démarrage du proxy. Une unité déjà installée se corrige à la main ou en relançant le script. (#99)

## [0.26.0] - 2026-10-31

### Ajouté
- Page d'état : un feu devant chaque modèle de la carte des fenêtres donne sa couleur dans `GET /health/models` d'Albert. Le proxy ne la lit que carte ouverte : au chargement, puis au plus une fois par minute s'il a envoyé des requêtes.
- Champ `charge` dans `/status`, pour chaque modèle de `fenetres_contexte` : la couleur et son âge. `?charge` demande la lecture, `?charge=relire` la force.
- `services/systemd-user/install.sh` : service systemd utilisateur qui lance le proxy depuis un clone du dépôt, avec son binaire et son `.env`. Contribution de Raphaël Flores (INRAE). (#96)
- Lanceurs `claude-albert.sh` et `claude-albert.ps1` : `LLM_PROXY_URL` change l'adresse du proxy (`http://127.0.0.1:8080` par défaut), comme pour `dsh-albert.mjs`. Un lanceur en lecture seule suit ainsi un `PROXY_PORT` modifié. (#97)
- Guide de configuration de VS Code en mode BYOK (`docs/clients/vscode.md`). Chaque modèle se déclare à la main dans `chatLanguageModels.json`, avec sa fenêtre et sa prise en charge des images.
- Guide de configuration de Claude Desktop en mode inférence tierce (`docs/clients/claude-desktop.md`). Les modèles se déclarent sous la forme `anthropic-albert/<modèle>` : l'application refuse tout identifiant qui ne contient ni `claude` ni `anthropic`.
- `ALIAS_MODELES="modele:alias,..."` : autres noms acceptés en entrée, sur les routes de conversation et `/proxy/attente`. Claude Desktop refuse tout nom qui contient `deepseek` ou `gemma` : `deepseek-v4-flash:flash,gemma-4-31b-it:g4-31b` lui ouvre ces deux modèles. Vide par défaut. Au démarrage, le proxy liste les alias et signale une erreur de nom.
- Bac à sable : sous chaque réponse, la durée mesurée par le navigateur, les jetons et l'empreinte rendus par Albert. Une anomalie passe en orange avec un signe, aux seuils de la page d'état : plus de 10 s, débit sous la moitié de l'habitude du modèle, contexte à 90 %, réponse coupée.

### Modifié
- Page d'état : chaque carte se replie par son en-tête. Modèles et agents partent repliés.
- Page d'état : les cartes et les plis qu'elles contiennent retrouvent leur état au rechargement.
- Page d'état : plus de flèche devant les modèles de la carte des fenêtres, le feu ouvre la ligne.
- Page d'état : les barres TPM et RPM de la carte compte prennent une seule couleur, du vert au rouge selon la part du plafond. Le seuil du lissage devient un trait sur la barre.
- `.env.example` regroupe ses variables en sections : Albert, écoute et accès, réseau sortant, page d'état, quotas, requêtes, Anthropic (noms des modèles, repli Claude, passthrough), traces.

### Corrigé
- Les schémas d'outils partent vers Albert avec leurs champs dans l'ordre du client. Le proxy les triait par ordre alphabétique : sur un appel d'outil forcé, le modèle remplit le schéma dans cet ordre et sautait un champ facultatif passé en tête (vu avec trail, qui perdait tous ses liens entre concepts).
- Bac à sable : le modèle choisi, l'historique et la saisie restent quand on passe par une autre page. Pendant l'attente, un clic sur le bouton d'envoi arrête la requête.
- Page d'état : un modèle qui renvoie 500 ou 504, ou qu'Albert laisse sans réponse, apparaît en panne en tête de page. Avant, seuls les 502 et 503 comptaient et la page restait au vert pendant une panne d'Albert.
- Page d'état : les lignes de modèle n'ont plus de marge en double.
- Un rappel système placé juste avant une réponse rejoint le message précédent, plus la réponse. Le modèle le prenait pour son propre texte et le recopiait en tête de ses réponses (vu avec Claude Desktop sur `deepseek-v4-flash`).
- Un `.env` illisible est signalé au démarrage. Une valeur non citée qui contient un espace arrête sa lecture : la suite du fichier était ignorée sans un mot.

## [0.25.0] - 2026-10-16

### Ajouté
- `CORRECTION_APPELS_OUTIL_TEXTE=false` coupe la conversion des appels d'outil écrits dans le texte.
- Page d'état : la carte config montre ces deux réglages.
- Page d'état : les vingt dernières pannes d'Albert, dans un pli de la carte des appels aboutis. `ETAT_PERSISTANT=true` les garde au redémarrage.
- Liste `incidents` dans `/status`, sous `backend`.
- Page d'état : le pli d'un modèle montre ses cinquante derniers échanges, une pastille chacun : abouti, refus 429, panne ou flux coupé.
- Liste `ruban` dans `/status`, pour chaque modèle.
- Page d'état : le pli d'un modèle trace son temps de réponse moyen, heure par heure sur vingt-quatre heures.
- `/status` : durée moyenne et durée la plus longue de chaque heure, par modèle.
- `scripts-test/utilite-proxy/` : chaque cas part en direct puis par le proxy, pour savoir si une correction sert encore.

### Modifié
- Une requête estimée au-dessus du quota d'une minute ne part qu'une fois : si Albert la refuse sur les jetons, le proxy répond 400 sans la relancer.
- Page d'état : la carte des appels aboutis range ses modèles par famille dès qu'elle en compte deux.
- Régulateur : les clients qui attendent la même fenêtre passent chacun leur tour. La rafale d'un agent ne passe plus devant la requête d'un autre.
- Journal : des arguments d'outil irréparables sortent avec l'erreur du parseur et le texte autour du défaut.
- `tool_calls: []` n'est plus retiré par défaut. `RETRAIT_TOOL_CALLS_VIDES=true` le rétablit.
- `scripts-test/` est rangé par moment d'usage, avec un README.
- Notes de version : la section du CHANGELOG redevient la source courante. Une note à la main dans `docs/notes-de-version/` ne s'écrit plus que si cette section est trop longue.
- Page d'état : la carte des modèles passe sous le régulateur, au-dessus de celle des agents.
- Page d'état : dans la carte compte, les modèles gardent leur ordre de mise en route au lieu d'être triés par charge.
- Page d'état : la tortue d'un modèle ralenti suit son nom et reste visible à côté du 🔴.
- Greffon OpenCode : réécrit pour OpenCode 2, qui refuse celui de la version 1.

### Corrigé
- Refus, pannes et cooldowns d'un modèle appelé par un autre nom rejoignent sa ligne, sous son nom canonique.
- Une image en base64 ne gonfle plus le coût prédit d'une requête : le régulateur ne réserve que la place de son texte.
- `MAX_TOKENS_PLAFOND` borne aussi `max_completion_tokens`, le champ par lequel OpenCode 2 demande sa sortie.
- Greffon OpenCode : une découverte des modèles qui échoue est retentée, sans attendre `opencode reload`.
- Un appel d'outil que `deepseek-v4-flash` écrit dans le texte au format DSML devient un `tool_calls`, en flux comme hors flux (ticket 95). Contournement provisoire : vLLM le corrige à partir de sa version 0.30.

## [0.24.0] - 2026-10-10

### Ajouté
- Page d'état : deux barres continues suivent l'allure de chaque modèle actif, en jetons et en requêtes par minute. Un trait y marque le total réel de la minute.
- Page d'état : un feu 🚦 remplace le point devant le modèle que le régulateur retient. Un changement de couleur marque le seuil du lissage.
- Page d'état : la carte du régulateur s'ouvre sur son état, son décompte et ses interventions.
- Liste `allures` dans `/status`.
- `scripts-test/clients.sh` passe avant chaque release : les clients installés sur le poste doivent recevoir un appel à un outil qu'ils ne connaissent pas et poursuivre leur tour.

### Modifié
- Le repli par défaut passe d'`openweight-medium` à `openweight-large` : `openweight-medium` n'appelait pas les outils. Au démarrage, le journal signale une variable `ALBERT_FALLBACK_*` réglée sur un modèle qui n'existe pas ou qui n'existe plus.

### Corrigé
- Un appel d'outil écrit en texte n'est converti en vrai appel que vers un outil déclaré par la requête : un exemple cité reste du texte. Une réponse dont tous les appels sont écartés finit en `stop`.
- En flux, le proxy comptait les jetons d'entrée de vLLM, de 11 à 46 % au-dessus de ceux d'Albert : il retenait pour rien. Le régulateur prend le compte d'Albert ; le `usage` relayé garde celui de vLLM, ce que le modèle a lu.
- Une requête retenue avant l'envoi n'attend plus une seconde fois en fin de réponse.
- Une réponse coupée par `max_tokens` garde son motif de fin `length` quand ses appels d'outils sont écartés.
- Sous Windows, le proxy pouvait planter au démarrage juste après un redémarrage de la machine.
- `reasoning_effort` : le niveau `max` manquait à l'échelle, le dernier niveau d'un modèle restait hors d'atteinte.
- Quand Albert réaffecte un alias à un autre modèle, le proxy oublie le plancher de fenêtre et les efforts appris sur le précédent.
- Page d'état : un modèle demandé par un alias n'avait pas son feu.
- Journal : le cache annoncé pouvait dépasser l'entrée ("23808 jetons en cache sur 8171"). Les deux chiffres viennent du même compte.

## [0.23.0] - 2026-10-07

### Ajouté
- `scripts-test/surveiller-api.py` : prévient quand la version, une route ou un paramètre de l'API d'Albert change.
- La liste des modèles d'Albert est relue chaque heure, même sans trafic. Un proxy au repos ne la relisait jamais : un modèle pouvait disparaître sans trace au journal.

### Modifié
- `/v1/models` nomme un modèle comme la page d'état : l'alias `openweight-*`, sinon son nom le plus court. `deepseek-v4-flash-0731` redevient `deepseek-v4-flash` dans les sélecteurs des clients, l'ancien nom reste accepté.
- Une requête retenue repart dès que la fenêtre a de la place, sans dormir jusqu'à l'échéance calculée.
- Journal : `Modèle disparu` sort en WARN au lieu d'INFO.
- Journal : quand le compte déclare moins de routeurs que de modèles, l'avertissement nomme le routeur absent et son modèle.

### Corrigé
- Consommation du jour : le relevé échouait en silence depuis la version 0.8.0 de l'API d'Albert et ne voyait plus que le trafic du proxy. Il interroge `/v1/me/usage` modèle par modèle. Un relevé raté sort maintenant en WARN, une fois.
- Page d'état : la part du proxy dans les appels de la clé ne s'affichait plus. Albert exige `end_time` sur `/v1/me/usage` depuis sa version 0.8.0 et rend un total par jour.
- Service Linux : le `.env` est créé en `chmod 600`.
- Service Linux : la description de l'unité systemd est à jour.
- `logprobs` : en flux, les probabilités des jetons n'atteignaient pas le client. Chaque morceau porte de nouveau les siennes, raisonnement compris.

## [0.22.0] - 2026-09-29

### Ajouté
- Une requête plus grosse que le quota d'une minute du modèle est refusée en 400 avant l'envoi, au lieu de finir en 429 chez Albert.
- Page d'état : les segments des barres changent un par un, en fondu. Les barres de la minute montent du quart de l'écart à chaque relevé au lieu de la moitié.
- Journal et page d'état : sur un appel d'outil, Albert ne compte aucun jeton de sortie et le débit devenait aveugle, une session d'agent entière pouvant n'afficher aucun chiffre. Le proxy compte alors les caractères produits, raisonnement et arguments d'outil compris : le débit se lit en caractères par seconde. Le verdict de ralentissement reste relatif à l'ordinaire du modèle, dans l'unité qui l'a mesuré.
- Page d'état : chaque modèle de la carte des appels aboutis se déplie sur six critères jugés (p95 sous 10 s, débit conforme à son ordinaire, débit régulier, contexte, pannes, refus 429), sa disponibilité sur 24 h et 7 j, ainsi qu'un histogramme d'une barre par heure. La disponibilité est la part des requêtes n'ayant rencontré aucune panne, les refus 429 comptant à part. Les heures sans relevé restent vides : un proxy arrêté n'est pas une heure calme. Les compteurs horaires ne survivent au redémarrage qu'avec `ETAT_PERSISTANT=true`.
- La fenêtre de la minute survit au redémarrage : le proxy l'écrit dans `fenetre.json` à l'arrêt et la reprend si elle a moins de 60 s. Un redémarrage en pleine rafale ne provoque plus de 429. Le fichier est effacé après lecture et ne dépend pas d'`ETAT_PERSISTANT`.

### Corrigé
- Un refus 4xx n'est plus préfixé par "Erreur interne".
- Plafond TPM appris d'un 429 : Albert compte moins de jetons que le proxy, le plafond oscillait. Le proxy retient maintenant la charge admise avant le refus, au moins le chiffre cité.
- Plafonds du compte : un relevé raté au démarrage attendait six heures, sans régulation ni barres TPM et RPM. Il est retenté chaque minute.
- `reasoning_effort` refusé par un modèle : le proxy lit dans le refus d'Albert les valeurs admises, relance une fois avec la plus proche et la retient pour ce modèle. Hermes Agent envoie `none` pour titrer ses sessions et `openweight-large` le refusait. (#91)
- Un corps de requête de plus de 2 Mo n'est plus refusé en 413. La limite des routes de l'API passe à 25 Mo, comme l'audio : une longue conversation ou une compression de mémoire y tiennent. Le refus venait d'axum, avant les handlers, donc sans trace au journal.
- Page d'état : la barre de régulation ne reste plus grise pendant une reprise après 429. Seule une panne d'Albert, qui n'a pas de fin connue, la laisse à zéro.

## [0.21.0] - 2026-09-16

### Ajouté
- `MAX_TOKENS_PLAFOND` : le proxy ramène le `max_tokens` demandé à 16384 par défaut, Albert le comptant dans la fenêtre du modèle. Couvre les trois endpoints de conversation. Le rabotage compte parmi les corrections de la page d'état. Contribution de Raphaël Flores (Inrae), déplacée au point d'envoi.

### Modifié
- `ETAT_PERSISTANT` : les compteurs de la page d'état ne survivent plus au redémarrage par défaut. Poser `true` pour reprendre `etat.json`, qui n'est jamais supprimé.
- `ANTHROPIC_MODELES_PREFIXE` vaut désormais `false` par défaut : `/v1/models` sert les identifiants Albert nus. Claude Code n'accepte que les identifiants commençant par `claude` ou `anthropic` : poser `ANTHROPIC_MODELES_PREFIXE=true` dans le `.env` du proxy pour qu'il voie les modèles. L'entrée accepte toujours les deux formes.
- `.env.example` : chaque variable indique sa valeur par défaut.
- Carte compte : pendant une attente de fenêtre pleine, le bloc qui sortira pâlit sur la barre TPM ou RPM de la minute puis s'éteint au fil du compte à rebours. Pendant un lissage, la place du tour suivant se remplit en pâle à droite de la barre TPM. L'infobulle de la rangée donne le temps restant.
- Carte compte : les barres TPM et RPM de la minute montent avec inertie, de la moitié de l'écart à chaque relevé. Elles descendent sans délai.

## [0.20.0] - 2026-09-14

### Ajouté
- Cache disque des embeddings et du rerank dans `cache-relais/`, à côté du `.env` : un corps identique repart sans appel à Albert ni place dans la fenêtre. 5 000 entrées au plus, les plus anciennes effacées. La carte gain compte les appels servis et les jetons épargnés. Remise à zéro : supprimer le dossier.

### Modifié
- `POST /v1/search` passe par le régulateur, sur la fenêtre d'`openweight-embeddings` : Albert facture la question en embeddings. Toujours sans CORS ni navigateur, sans cache. Une erreur d'Albert revient avec son statut sous le message texte du proxy, comme pour les embeddings. Les autres méthodes sur `/v1/search` répondent 405.
- Page d'état : la barre du régulateur devient une ligne "🚦 régulation", avec la barre puis le décompte au bout ; les lignes d'attente n'ont plus de décompte en double. Les barres gardent la même épaisseur quel que soit le zoom et restent grises à zéro. La ligne de base de l'histogramme du quota passe au gris.
- Page d'état : la barre de régulation monte puis se vide en douceur. La montée prend le premier quart de la retenue, 3 s au plus. Elle ne saute plus au maximum.
- Page d'état : le bandeau dit "online" au lieu de "relevé à l'instant", la carte quota s'intitule "fenêtre d'une minute" et son verdict dit "Quota reconstitué".
- Journal et page d'état : une réponse retenue dit quelle fenêtre est pleine, "fenêtre RPM pleine" ou "fenêtre TPM pleine".

### Corrigé
- Un outil sans `description` ni `parameters` n'est plus refusé en 422 par le proxy. VSCode Copilot en envoie pour les fonctions sans argument.

### Documentation
- Feuille de route : une variable pour conserver ou non les statistiques au redémarrage.
- Architecture : `/v1/search` régulé et cache disque des embeddings et du rerank.

## [0.19.0] - 2026-09-13

Le proxy couvre désormais toute l'API Albert et prend en charge tous ses modèles.

### Ajouté
- Carte régulateur : une barre toujours visible part pleine au début d'une retenue (réponse ou requête avant envoi) et se vide jusqu'au relâchement.
- Page d'état : deux onglets, "direct" et "bilan" (`#vue-bilan`), partagent les cartes.
- Relais RAG : `/v1/embeddings` et `/v1/rerank` passent par le régulateur ; `/v1/collections`, `/v1/documents`, `/v1/chunks` et `/v1/search` sont relayés tels quels, sans CORS. Les collections sont partagées par tous les clients du proxy.
- Page d'état : les cumuls survivent au redémarrage dans `etat.json`, à côté du `.env`. La page les date ("depuis le 13 sept."). Remise à zéro : supprimer le fichier, proxy arrêté.

### Modifié
- Page d'état : relevé chaque seconde, suspendu quand l'onglet est caché. Une carte inchangée n'est plus réécrite : son infobulle, sa sélection et ses plis tiennent. Sous la minute, une ancienneté s'affiche "il y a moins d'une minute". La page du journal suit la même cadence.
- Carte régulateur : libellés revus. À l'instant, "requête en attente" et "réponse différée" ; les compteurs passent sous un seul intertitre "depuis le démarrage", avec "reprises après 429" et "temps en retenue". La note dit "coût prédit à +4,8 % du coût réel".
- `/v1/models` liste aussi les modèles d'embeddings et de reclassement, sans préfixe. Le bac à sable `/chat` ne propose que les modèles de conversation.
- La réponse SSE se construit sans `expect`, le dernier du code de production.

### Corrigé
- Un index d'appel d'outil aberrant dans le flux d'Albert est ignoré au lieu de faire allouer sans limite.

### Documentation
- Feuille de route : les conditions d'une version 1.0.0.
- Architecture : reprises, portillon du flux, routes et relais RAG. Sécurité : routes du compte sans CORS, fichier `etat.json`.
- `CODE_REVIEW.md` retiré, périmé.

## [0.18.0] - 2026-09-13

### Ajouté
- Lanceur `clients/deepseek-harness/dsh-albert.mjs` : lit les modèles de conversation sur `/v1/models`, écrit le patch de DeepSeek Harness et lance `dsh`. dsh ne découvre pas les modèles seul. Albert a sa propre route, les modèles DeepSeek restent proposés.
- Route `GET /proxy/attente?model=X` : attentes de quota en cours sur un modèle (`en_cours`, `reste_max_secs`) et attente prévue pour une requête envoyée maintenant (`prevision_secs`). Albert-Board s'en sert pour afficher un décompte. `reste_max_secs` couvre toutes les requêtes du modèle, y compris celles d'autres clients. Le modèle s'écrit avec ou sans le préfixe `anthropic-albert/`, comme sur les routes de conversation. 404 si Albert ne le connaît pas.

### Corrigé
- La fenêtre TPM compte de nouveau le cache : Albert le facture toujours (429 mesurés le 13 septembre 2026).

### Modifié
- La durée et le débit du journal et de la page d'état ne comptent plus l'attente de quota du portillon. Le journal l'affiche à part, en fin de ligne.

### Documentation
- Le manuel compte dix endpoints au lieu de neuf, cite `attente.rs` et ajoute `SPREADER_ENABLED`, `SPREADER_LISSAGE` et `SPREADER_MESSAGE` au tableau des variables. Texte resserré, sans changement de fond.
- Guide de configuration du client DeepSeek Harness (`docs/clients/deepseek-harness.md`). Il demande Node 24 et un patch YAML qui fixe le modèle et ramène `maxTokens` sous la fenêtre d'Albert. Le raisonnement relayé dans `delta.reasoning` n'est pas lu, `dsh` n'attendant que `reasoning_content`.
- Chaque guide de `docs/clients/` précise en tête qu'il ne remplace pas la documentation officielle du client et qu'il peut être obsolète à la lecture.

## [0.17.0] - 2026-09-09

### Ajouté
- Lecture de `usage.prompt_tokens_details.cached_tokens` et retrait de ce nombre de la fenêtre TPM. Etalab a confirmé le 9 septembre 2026 que l'historique est compté en entier aujourd'hui et que le cache du moteur sera retiré du quota quand il sera rapporté. Champ absent, rien ne change. Une ligne de journal signale le premier cache non nul.

- La page d'état dit pourquoi le spreader retient une réponse : lissage ou fenêtre pleine.

- Les archives de release embarquent `docs/notes-techniques.md`. L'avertissement du témoin d'assiette y renvoyait, mais le fichier n'était livré nulle part.

### Corrigé
- Le témoin d'assiette TPM criait à tort après une grosse session. Il compare maintenant une fois que le compte d'Albert a cessé de bouger : mesuré le 9 septembre 2026, la facturation arrive avec trois minutes de retard et met dix minutes à se stabiliser.

- Le message de ce même avertissement dit ce qu'il constate au lieu de renvoyer à un fichier absent des archives.

- Les outils intégrés d'OpenAI sont ignorés sur `/v1/responses` au lieu de faire échouer la requête.

- Les cartes de la page d'état ne s'étirent plus sur la hauteur de leur voisine.

### Documentation
- Le manuel décrit le témoin d'assiette et ce que la mesure du 9 septembre 2026 dit du comptage d'Albert.

- Guides Codex et OpenCode remis à jour, logo du projet ajouté, projets connexes réduits à une phrase chacun.

## [0.16.0] - 2026-09-05

### Ajouté
- Quotas du jour RPD et TPD lus sur le compte et rattachés par le rang, comme les plafonds par minute. Ils ne s'apprenaient que d'un refus, donc la page ne montrait rien avant le premier 429.

- Carte du compte en trois plis : la minute, le jour, les plafonds. Chaque limite porte une rangée de segments et "illimité" quand le compte n'en déclare pas.

- La carte du quota dit quand la fenêtre se desserre, combien de jetons se libèrent et quel modèle a tenu le pic de la courbe.

- Plafonds TPM déduits par modèle, du même rang que les RPM. Le plus bas du compte s'appliquait à tous et `deepseek-v4-flash` tournait à 128 000 au lieu de 246 000. Il ne sert plus que si le rattachement échoue.

- Plafonds RPM déduits du compte, sans rien écrire à la main : chez Albert un modèle est un routeur et le proxy aligne les deux listes à chaque relevé. `ALBERT_RPM` devient une soupape pour corriger une déduction fausse.

- Le bilan dit ce que la régulation a retenu : le nombre de retenues, leur coût et les 429 tombés derrière. Des retenues, pas des refus évités : la page ne sait pas ce qu'Albert aurait répondu sans elles. L'attente d'une retenue ne se compare à celle d'une reprise que si des reprises ont eu lieu.

- La carte du régulateur nomme la cause de chaque retenue : plafond RPM ou TPM avant l'envoi, lissage ou fenêtre pleine après la réponse. Le cumul se détaille lui aussi par plafond. Un total seul ne disait pas lequel des deux freine, alors que les remèdes diffèrent.

- Les plafonds TPM par modèle paraissent sur la page, sous le pli du compte. L'occupation d'une fenêtre se rapporte au plafond de son modèle : rapportée au repli commun, elle affichait `deepseek-v4-flash` à 49 % quand il était à 25 %.

- Le bilan classe ses lignes par certitude de l'échec évité : le certain d'abord, le probable ensuite. Les adaptations au tokenizer Mistral passent en probable, `openweight-large` et `-code` les acceptant.

- L'écoute hors de la boucle locale n'est signalée que si aucun jeton n'est posé : c'est alors la clé Albert qui est servie à qui atteint le port. Avec `PROXY_API_KEY`, la ligne reste informative.

- Le plugin OpenCode porte le jeton du proxy jusqu'à la découverte des modèles, qui échouait sur un proxy protégé.

### Corrigé
- Les identifiants d'appel d'outil que `openweight-medium` et `-small` refusaient passent maintenant. Le proxy ne réécrivait qu'au-delà de neuf caractères, alors qu'Albert valide sur `^[a-zA-Z0-9]{9}$` : un identifiant trop court comme `c1` ou de neuf caractères avec un tiret partait tel quel et prenait un 400.

- Le témoin d'assiette TPM ne compare qu'au repos, après une période de relevé sans requête. Il criait à chaque grosse session, `/v1/me/usage` ayant du retard sur le trafic en cours.

- La carte du compte nomme les modèles par leur nom court. Le relevé d'Albert rendait l'identifiant complet, qui doublait chaque ligne.

- Plus d'avertissement "plus bas plafond du compte" quand la déduction par rang a rattaché les quotas à leurs modèles : il contredisait la ligne juste au-dessus.

- Module Nix home-manager : quatre pièges corrigés, le secret qui partait en clair dans le store, le service qui redémarrait sans fin, OpenCode qui prenait un 401 avec `apiKeyFile` et le module qui cassait à l'import sur un home-manager sans OpenCode. Issues #43 et #44.

### Modifié
- Le relevé du compte est permanent et `TPM_LIMITES` disparaît. La variable restée dans un `.env` est ignorée, avec un avertissement au démarrage.

- Thème clair assombri, gris ardoise au lieu de blanc.

- 48 commits de qualité, sans changement de comportement : fichiers de production et de tests découpés sous 200 lignes, fonctions longues coupées, commentaires JS en blocs, ponctuation ASCII, scripts dotés d'un en-tête et de `set -euo pipefail`.

- `docs/architecture.md` réduit au schéma du trajet d'une requête, seule chose qu'il ait en propre. La carte des modules et le pipeline d'intercepteurs doublonnaient la documentation LaTeX, qui les tient à jour. Le schéma gagne le chemin de retour de l'API Responses, absent jusqu'ici.

## [0.15.0] - 2026-09-02

### Ajouté
- `ALBERT_RPM="modele:valeur,..."` : plafonds de requêtes par minute posés à la main. Ils ne s'apprenaient que d'un refus, donc chaque redémarrage coûtait une rafale de 429 (20 mesurés le 2026-09-01) et un modèle resté silencieux une heure y retombait par péremption. La valeur configurée sert de repli : un refus l'emporte tant qu'il est frais, puis on revient à elle. La page d'état montre celle qui décide, avec sa provenance.

- Paquet Nix et module home-manager (`flake.nix`, `nix/`) : `nix run` ou `nix build` pour le binaire, `programs.llm-proxy` pour la configuration, `services.llm-proxy` pour un service systemd utilisateur qui lit les clés par `LoadCredential`, plus une intégration facultative à `programs.opencode`. Voir `docs/nix.md` et `nix/README.md`.

## [0.14.0] - 2026-09-02

### Ajouté
- Route `POST /v1/audio/transcriptions` : le formulaire multipart part chez Albert tel quel, avec la clé du proxy. Un client de dictée n'a plus de clé Albert à gérer. Ni régulateur ni reprise, Albert rangeant la transcription dans un routeur à part sans plafond de jetons. Corps plafonné à 25 Mo.

- `/v1/models` porte le type Albert de chaque modèle dans `model_type` (`text-generation`, `image-text-to-text`, `automatic-speech-recognition`), `type` restant au mot Anthropic que lit Claude Code. Sans lui, un client qui choisit son modèle par sa nature n'en trouvait aucun : c'est ce qui cassait l'OCR d'albert-atelier à travers le proxy.

- Les modèles de transcription apparaissent sur `/v1/models`, sous leur id nu, ce qui les laisse hors du sélecteur `/model` de Claude Code. Ils restent absents de `/api/v1/models`.

- Reprise sans fin sur les 502 et 503 d'Albert. La requête repart après 6, 12, 24 puis 48 secondes, ensuite toutes les `RETRY_PANNE_INTERVALLE_SECS` (défaut 60), jusqu'à ce qu'Albert réponde ou que le client raccroche. Le 504 en est exclu : le modèle a pu traiter la requête, la renvoyer la ferait facturer deux fois. `RETRY_ENABLED=false` coupe cette reprise avec le reste.

- Pastille `down` ou `online` sur chaque modèle de la page d'état, selon ce que le proxy a constaté en l'appelant. Un modèle jamais appelé n'en porte aucune : le proxy ne sonde pas Albert et "inconnu" n'est pas "sain". Une panne du frontal ajoute une ligne pour tout Albert. Sans cela, la reprise absorbant les erreurs, une panne ne se voyait plus nulle part entre deux requêtes.

### Modifié
- La part de lissage se calcule sur le budget restant de la fenêtre et non sur le plafond entier. Viser le rythme d'une fenêtre vide laissait la dette de la rafale se solder par une dernière pause, celle-là même que le lissage doit éviter.

- Carte du régulateur au repos : "aucune retenue" à la place de "libre, rien en attente".

## [0.13.0] - 2026-08-29

### Ajouté
- Le spreader étale la cadence au-dessus d'un taux d'occupation de la fenêtre, réglé par `SPREADER_LISSAGE`, défaut 25 %. Un agent en rafale remplissait la fenêtre en dix secondes, puis subissait la pause d'un bloc. Sur un agent qui lit des fichiers, la pause la plus longue tombe de 54 à 19 secondes, sans refus dans les deux cas. `SPREADER_LISSAGE=0` rend la conduite d'avant.

- La carte config de la page d'état montre le seuil de lissage ou "coupé" quand il vaut zéro.

### Modifié
- `releases.sh` compile lui-même le binaire ARM64 sur le Raspberry Pi, sur le commit ciblé, avant de poser le tag. Il refusait jusque-là un binaire déposé à la main venant d'un autre commit, sans savoir le fabriquer.

## [0.12.0] - 2026-08-29

### Ajouté
- Régulateur de débit (`src/sluicer/`) : la requête déduit sa place du plafond et attend la réouverture de la fenêtre d'une minute au lieu d'essuyer un 429. Premier des deux angles morts annoncés à la 0.10.0. Mesuré sur une même conversation : 8 refus en 0.11.0, aucun en 0.12.0.

- Le spreader retient la fin d'une réponse le temps que la fenêtre ait la place pour la requête suivante de la même conversation, connexion tenue par des pings. L'attente a lieu de toute façon, autant la prendre sur une connexion ouverte. Interrupteur `SPREADER_ENABLED`, défaut true.

- Le spreader peut annoncer sa retenue au client par une ligne de texte, au-delà de 15 secondes. Expérimental, désactivé par défaut, interrupteur `SPREADER_MESSAGE` : la ligne entre dans la transcription du client, donc dans le contexte qu'il renverra.

- La page d'état montre ce que le régulateur fait : ce qui est retenu à l'instant, les compteurs d'attente, les plafonds avec leur origine datée, l'écart de la dernière prédiction. Le journal en direct colore ces lignes et se filtre sur elles.

- La carte `retry` compte les attentes devant une fenêtre pleine et leur temps cumulé. Les 429 évités ne se lisaient nulle part.

- `services/autostart_windows.md`, pendant Windows de `service_linux.md`.

### Modifié
- Le coût d'une requête est prédit depuis le compte réel du tour précédent de la même conversation, plus la réponse d'Albert et ce que l'agent a ajouté. La division de la taille du corps par quatre ne sert plus que de repli : juste sur du texte, elle se trompe d'un facteur 2,7 sur du base64.

- Carte config de la page d'état : ligne "accès par jeton" (exigé / aucun), qui dit si `PROXY_API_KEY` est posée. Renommée depuis "jeton d'accès".

### Corrigé
- Une requête refusée par un 429 reste comptée dans la fenêtre d'une minute. Albert compte les jetons à l'admission : le refus a coûté son volume.

- La reprise après un 429 attend la réouverture de la fenêtre quand celle-ci dure plus longtemps que son backoff. Doubler à l'aveugle renvoyait la requête vers un refus certain.

- Toute attente calculée sur la fenêtre est relâchée trois secondes plus tard. Albert compte à l'admission là où le proxy date sa fenêtre au départ.

- Le plafond de jetons cité par un refus s'applique, à la hausse comme à la baisse et sans `TPM_LIMITES=auto`. Un total accepté au-dessus du plafond connu le relève.

- Le plafond de requêtes par minute est appris de chaque refus vu et non du seul abandon. Sur 70 requêtes en rafale, les 429 tombent de 33 à 12.

- L'attente devant une fenêtre pleine va jusqu'à 65 secondes au lieu de 20, jetons comme requêtes. La fenêtre glissante fait 60 secondes : à 20, le seuil coupait l'attente là où elle sert.

- `llm-proxy --version` affiche la version et rend la main. Le binaire ignorait ses arguments et sur un poste où il tournait déjà la seconde instance échouait à prendre le port. `--help` rappelle que le réglage passe par le `.env`, un argument inconnu rend le code 2.

- Sous Windows, le lanceur termine une instance restée en place avant de démarrer. `Stop-ScheduledTask` ne tue que `wscript` : le proxy lui survivait et gardait le port 8080, si bien qu'un `.env` modifié n'était jamais rechargé.

- Les réponses aux questions des scripts d'installation sont débarrassées de leurs espaces. Une saisie `o ` tombait dans la branche de refus. Le refus rend maintenant le code 2.

- Les scripts de démarrage automatique installent le binaire posé à côté d'eux ou celui dont on leur donne le chemin en argument. Ils s'utilisent donc depuis une archive de release extraite.

## [0.11.0] - 2026-08-27

### Ajouté
- Fenêtre de contexte apprise du trafic. Le proxy retient le plus grand `usage.prompt_tokens` accepté par modèle et un refus fixe la fenêtre à la plus petite valeur entre ce plancher et celle que le refus cite. Un refus que la sortie demandée explique ne change rien : un modèle honnête refuse aussi quand l'entrée plus le `max_tokens` dépassent sa fenêtre. `openweight-code` était annoncé à 262 144 jetons pour 126 098 servis : l'alerte à 85 % ne partait jamais.

- Documentation du proxy sortant, pour les postes derrière un réseau filtré. Aucun code : reqwest lit `HTTPS_PROXY` et `NO_PROXY` dans l'environnement, où le `.env` les pose. La variable vaut pour les quatre connexions sortantes, traversée d'un vrai proxy CONNECT vérifiée le 2026-09-02, en réponse directe comme en flux. Proxy injoignable, l'appel échoue sans repli en direct.

- `PROXY_API_KEY` : jeton partagé exigé sur les routes de l'API, présenté en `Authorization: Bearer` ou en `x-api-key`. Absent, rien ne change. Un refus répond 401 sans dire si le jeton manquait ou était faux. Comble le tout ou rien entre la boucle locale et `PROXY_HOST=0.0.0.0`, qui servait la clé Albert à qui atteignait le port. Les pairs de la boucle locale passent sans jeton.

- Carte `empreinte` sur la page d'état : énergie et gaz à effet de serre du trafic servi. Albert joint ces chiffres à chaque réponse dans `usage.carbon`, le proxy les désérialisait sans les lire. Ils sont cumulés tels quels et affichés avec le nombre d'appels qu'ils couvrent, tous n'en portant pas.

- Part du proxy dans la consommation de la clé, sous la carte du quota. Le plafond porte sur la clé entière : une extension ou l'interface web d'Albert peuvent saturer un quota que la page montre au repos. Un appel par minute à `GET /v1/me/usage`, cent enregistrements au plus ; au-delà, la ligne dit que la part n'est pas calculable plutôt que d'avancer un chiffre faux.

- En-tête `User-Agent` sur les appels à Albert, de la forme `claude-cli/2.0.1 llm-proxy/0.10.0` : le client d'origine puis le proxy. Rien n'était envoyé jusqu'ici, Albert voyait des appels sans savoir de quel outil ils venaient ni qu'un proxy s'interposait. La valeur venant du client, elle est réduite à son premier jeton, tronquée à 60 caractères et filtrée aux seuls ASCII imprimables : un retour chariot y aurait ajouté un en-tête de son cru. Client inconnu, le proxy s'annonce seul.

### Corrigé
- En flux, les jetons d'entrée retiennent le plus grand compte vu et non le dernier. Une passerelle qui clôt le flux par un usage à zéro rendait la fenêtre TPM et l'occupation du contexte aveugles. Le cas est signalé sur une autre instance d'Albert, pas sur la passerelle publique, où le comportement ne change pas.

- Le commentaire de `GET /v1/me/usage` annonçait une pagination par `page`. Albert ignore ce paramètre, seul `offset` décale les résultats.

## [0.10.0] - 2026-08-25

### Ajouté
- Routes `GET /v1/me/info` et `GET /v1/me/usage`, relayées vers Albert avec la clé du proxy. Un client pointé sur le proxy perdait l'accès aux limites et à la consommation de son compte, n'ayant qu'une seule paire clé plus URL à configurer. Le corps repart sans filtrage : ces routes portent le CORS permissif des autres routes d'API, donc toute page ouverte dans le navigateur peut lire l'adresse électronique, les quotas et les coûts du compte. Écart assumé, les routes de conversation étant déjà sans authentification.

- Champ `aliases` sur `/v1/models`, portant l'alias nu du modèle puis son identifiant amont chez Albert, `type` restant à `model` pour la découverte de Claude Code. Sans l'alias nu, l'extension Albert Correcteur pointée sur le proxy affichait une liste vide ; sans l'identifiant amont, elle ne pouvait pas rapprocher les événements de `/v1/me/usage`, qui portent `qwen3-coder-30b-A3b-instruct` et non `openweight-code`, du modèle choisi.

- Guide de configuration du client jcode (`docs/clients/jcode.md`). Le provider se déclare par un fichier `.env`, jcode lit alors la liste des modèles et leurs fenêtres de contexte sur `/v1/models`. Les profils nommés de son CLI ne découvrent rien, ils obligent à déclarer chaque modèle à la main.

- Histogramme du quota sur la page d'état : le modèle le plus chargé sur la dernière demi-heure, un point toutes les 30 secondes. Le chiffre instantané ne disait pas si le plafond est frôlé depuis dix minutes ou sur une pointe. L'historique est tenu par le navigateur et non par le proxy, qui ne garde qu'un instantané.

- Fichier `.env` chargé au démarrage, affiché dans l'en-tête de la carte config de la page d'état. Celui du service et celui du dépôt ne sont pas toujours le même et rien ne disait lequel était lu.

- Place réservée dans la fenêtre de jetons par minute, dès l'envoi et sur une estimation, rendue au retour d'Albert. Deux requêtes concurrentes voyaient jusqu'ici la même place libre et partaient ensemble. La réservation est rendue sur tous les chemins de sortie, réponse, erreur réseau ou abandon du client et s'écoule d'elle-même après une minute si un chemin l'oubliait.

- Plafond de requêtes par minute appris du refus d'Albert, par modèle. Le compte déclare ses `rpm` par routeur, à 50, 100 ou 2000 sans dire lequel sert quel modèle ; le refus, lui, cite le chiffre et désigne le modèle. Même source et même raisonnement que la fenêtre de contexte apprise depuis la 0.9.0. Il faut un premier 429 pour apprendre : ce contrôle évite les suivants, pas le premier.

### Modifié
- La page d'état distingue un quota du jour épuisé, qui tient jusqu'au reset UTC, d'un filet de sécurité de trente secondes. Les deux affichaient la même ligne, à la durée près, charge au lecteur de trancher.

- Liste des clients du bac à sable remplacée par un lien vers `docs/clients/` et un vers le PDF. Elle nommait six clients sur dix et demandait une reprise à chaque guide ajouté. Le README et la documentation PDF gardent la liste nominative, tenue à jour avec jcode.

### Supprimé
- `docs/configuration.md`. Son tableau des variables était recopié mot pour mot dans la documentation PDF et ses sections thématiques disaient ce que `.env.example` et `docs/securite.md` disent déjà. Trois copies à tenir à jour, plus qu'une.

### Corrigé
- Trois redondances d'affichage sur la page d'état. "messages transmis pour 100 reçus" suivi de "100 %" écrivait "pour cent" deux fois. "résilience 429" affichait "36 sur 36 essuyé(s)" quand aucun refus n'était rendu au client, le dénominateur ne pouvant alors qu'égaler la valeur. Et les anciennetés donnaient leurs secondes au-delà de la minute, où elles ne changent aucune lecture et font clignoter la ligne à chaque relevé ; les décomptes de cooldown les gardent.

- Champ `model` retiré du corps de `/v1/messages/count_tokens`, désérialisé puis jamais lu. La route accepte désormais une requête sans lui, l'estimation comptant des caractères sans regarder le modèle.

- L'histogramme du quota survit à la navigation entre les trois pages locales et au rechargement de l'onglet : il était jusqu'ici perdu au moindre passage sur le journal. Les relevés sont rangés dans le stockage du navigateur et abandonnés après une demi-heure sans mesure.
- Favicon des trois pages locales, déclarée en `data:` dans leur en-tête, reprise à l'identique de la page de présentation. Sans elle, le navigateur demandait `/favicon.ico` de lui-même et récoltait un 404 dans la console. Rien n'est ajouté aux endpoints, l'exécutable restant autonome.
- Version de Rust requise : la documentation annonçait 1.70, les dépendances imposent 1.85. `rust-version` est déclaré dans `Cargo.toml`, cargo refuse maintenant avec un message clair au lieu d'échouer à la compilation. Signalé par un utilisateur sur Ubuntu 22.04.

## [0.9.0] - 2026-08-21

### Ajouté
- `TPM_LIMITES=auto` : le proxy relève le plafond de jetons d'entrée par minute sur le compte (`GET /v1/me/info`) au démarrage puis toutes les six heures. Il mesurait déjà sa consommation sur une minute glissante sans s'en servir ; il la compare maintenant au plafond et fait attendre la requête, 20 secondes au plus, plutôt que de la laisser essuyer un 429. Variable absente, rien ne change. Le compte rend ses limites par routeur sans nommer les modèles : le relevé ne s'applique que s'il ne donne qu'une valeur, sinon le proxy le signale et n'applique aucun plafond. Deux angles morts : la requête à venir n'est pas comptée, sa taille n'étant connue qu'après tokenisation et deux requêtes concurrentes voient la place libre en même temps.

- Jauges de quota calées sur ce plafond : la page d'état rapportait sa consommation à une constante de 246 000 jetons écrite dans son script. Sans plafond connu, elle n'affiche plus de pourcentage ni de marge, seulement ce qui est mesuré.

- `ANTHROPIC_MODELES_PREFIXE` : le préfixe `anthropic-albert/` sur les identifiants de `/v1/models` et `/api/v1/models` devient désactivable. Il n'existe que pour Claude Code, qui n'accepte que les identifiants commençant par `claude` ou `anthropic` ; ailleurs, c'est du bruit. Défaut : `true`, le comportement actuel. Les deux formes restent acceptées en entrée, avant comme après bascule. La ligne de démarrage de `GET /v1/models` dit lequel des deux états est actif.

- Guide de configuration du client Pi (`docs/clients/pi.md`). Le provider se déclare par une extension qui lit la liste des modèles sur le proxy.

- Carte `config` sur la page d'état : relais du flux, préfixe des identifiants de modèles, reprise 429, passthrough, repli par défaut et sa politique de raisonnement, délai maximal d'un appel. Six lignes, celles qui changent le comportement visible. Aucune clé n'y figure et `/status` n'en sert aucune, la route étant locale mais une capture d'écran voyageant.

### Modifié
- Carte `models` de la page d'état : les modèles qu'Albert déclare mais que le proxy ne sert pas (embeddings, reclassement) restent listés, atténués et marqués "hors conversation". Rien ne disait jusqu'ici pourquoi ils n'apparaissent pas dans `/v1/models`.
- Lanceur Claude Code : le compactage automatique se déclenche à 90 % de la fenêtre du modèle et non à son bord. L'opération consomme elle-même du contexte et Albert refuse au premier jeton de trop.
- Les aides exécutables des clients sont réunies sous `clients/` : `clients/claude-code/` pour les lanceurs, `clients/opencode/` pour le greffon de découverte des modèles. `docs/clients/` garde les guides. Un dossier se lit, l'autre se copie.
- Définition du projet reprise de l'équipe Albert : assurer la compatibilité entre les harnais agentiques et l'API Albert là où elle n'est pas native. Elle couvre les quatre fonctions du proxy, quand l'ancien sous-titre en nommait deux. Reportée dans le README, la documentation PDF et la page de présentation.
- La raison du préfixe est documentée dans `.env.example`, `docs/configuration.md` et la documentation PDF. Albert, lui, sert ses modèles sous des noms nus.
- Tableau des variables d'environnement trié par ordre alphabétique, dans `docs/configuration.md` et dans la documentation PDF.
- Découpage du code : tous les fichiers passent sous 200 lignes. Le client Albert, le script de la page d'état, les conversions SSE et les traductions deviennent des modules. Aucun changement de comportement.
- Passe de ton sur la documentation et la page d'état : les écarts de format sont attribués au modèle, pas à Albert.

### Corrigé
- Liste de modèles de repli : quatre alias codés en dur, servis dès qu'un appel à Albert échouait et périmés sans bruit. Le repli passe désormais par la table des fenêtres, qui garde les modèles du dernier chargement réussi. Table vide, rien n'est annoncé.
- `GET /v1/models` : le modèle et sa fenêtre étaient lus séparément, la fenêtre pouvait donc venir de l'entrée suivante. Les deux sont maintenant lues dans la même entrée.

## [0.8.1] - 2026-08-19

### Ajouté
- Bouton *màj* dans le bandeau : il demande à Codeberg si une version plus récente est publiée et affiche un lien vers sa page de publication le cas échéant. L'appel part au clic puis après confirmation, jamais au démarrage ni sur minuterie : le bouton annonce d'abord que la forge verra l'adresse IP de la machine et la question revient à chaque vérification. Il est anonyme, sans jeton ni identifiant et la comparaison se fait dans le proxy. C'est une quatrième destination sortante, documentée dans la fiche de sécurité. Le proxy ne se met pas à jour lui-même.
- Page `/log` : les dernières lignes du journal, en direct dans le navigateur, servies par `GET /journal`. Le proxy en garde 300 en mémoire, coupées à 1000 caractères ; la page demande la suite toutes les deux secondes et ajoute au lieu de se réécrire. Le niveau est figé à `info` quel que soit `RUST_LOG` : au-delà, le proxy journalise les corps de requête et de réponse, qui n'ont pas à partir sur une route HTTP. Utile là où le journal du service n'est pas consultable, la tâche planifiée Windows n'écrivant sa sortie nulle part.
- Bandeau de navigation commun aux trois pages locales, avec la page ouverte marquée : `status`, `bac à sable`, `log`.

### Modifié
- Le bac à sable ne propose plus les modèles d'OCR : ils transcrivent une image et, sur du texte seul, recopient la question au lieu d'y répondre. Ils restent exposés sur `/v1/models`, où un client qui envoie une image peut les viser.
- Le bandeau des pages locales a la même géométrie sur les trois : gouttière d'ascenseur réservée, largeur de la fenêtre partout, seule la colonne de lecture du bac à sable garde ses 60 rem. Passer d'une page à l'autre ne fait plus sauter le cadre.
- Les deux commandes du bac à sable, envoyer et vider, passent au bout de la zone de saisie, empilées, en flèche puis en corbeille. Le sélecteur de modèle reste seul dans l'en-tête. Vider rend la page à son état d'arrivée, message d'exemple compris : une nouvelle vérification se lance d'une seule touche.
- L'en-tête de la carte `models` annonce le nombre de modèles connus.
- Carte `models` de la page d'état : chaque modèle déplie ses autres noms au lieu de les cacher dans une infobulle, qui se dérobait au moindre déplacement du curseur et ne laissait rien copier.
- Le rafraîchissement de la page d'état ne referme plus ce qui a été déplié : ni le pli d'un modèle ni celui de fin de liste.
- `RETRY_ENABLED` vaut `true` par défaut. Les 429 d'Albert sont désormais encaissés par le proxy sans réglage, le client ne les voit qu'une fois les réessais épuisés. `RETRY_ENABLED=false` rétablit l'ancien comportement.

## [0.8.0] - 2026-08-18

### Ajouté
- Endpoint `/v1/responses`, l'API Responses d'OpenAI, traduite vers et depuis `chat/completions` de part et d'autre du cœur commun. Les deux modes sont servis, flux et réponse d'un bloc, appels d'outils compris. Ajouté pour DBeaver, dont le moteur "openai" ne parle plus que ce protocole depuis sa version 26 et répondait jusque-là `HTTP 404` sur chaque question.
- Guide client pour DBeaver dans `docs/clients/dbeaver.md`, dont le modèle à saisir sans le préfixe `anthropic-albert/`. Le configurateur de DBeaver ne garde que les modèles dont il déduit du nom qu'ils savent converser et son heuristique n'accepte que les identifiants commençant par `gpt-` ou par `o` : préfixés, les six modèles du proxy disparaissent de la liste déroulante.
- Bouton de bascule clair/sombre sur la page d'état et sur le bac à sable. Le choix est mémorisé et vaut pour les deux pages ; sans choix, elles suivent le système.
- Carte `bilan` : ce qu'un branchement direct sur Albert aurait coûté sur le trafic écoulé. Quatre lignes pour quatre raisons distinctes, dont une seule s'éteindra si le harnais d'Albert s'améliore. À zéro partout, la carte écrit que le direct aurait fait aussi bien.
- Corrections ventilées par client, en face de ses appels : un agent à zéro sur des centaines d'appels n'a rien eu à faire réparer. La carte des clients perd en échange ses latences, qui recopiaient celles de la carte des modèles : ce sont les mêmes appels et la lenteur vient du modèle, pas de l'agent.
- Débit de sortie par modèle, en jetons par seconde, noté `j/s` sur la ligne. 🐢 quand il tombe sous la moitié de l'ordinaire du modèle, 〰️ quand la moyenne tient mais que l'appel le plus lent débite trois fois moins. La carte nomme le modèle et rappelle que l'attente vient d'Albert. Seuil propre à chaque modèle, jamais absolu. Les appels d'outils, sans jetons de sortie, sont exclus du calcul.
- `scripts-test/test_page_etat.js` vérifie hors navigateur les deux endroits où la page juge au lieu de compter : le verdict du bilan et le signalement d'un modèle lent.

### Modifié
- La page d'état tient en six cartes au lieu de neuf en régime normal. `models` se replie, sa table ne bougeant pas de la session. `translate` et `retry` quittent la grille tant qu'aucune traduction ni aucun 429 n'a eu lieu : leur apparition devient elle-même un signal.
- Les deux palettes de la page d'état tiennent dans une seule déclaration, par `light-dark()`. Les contrôles de formulaire et les ascenseurs suivent le thème.
- La carte `pipeline` n'affirme plus qu'un échange aurait échoué sans correction. L'échec n'est certain que pour les corrections qu'Albert sanctionne d'un 400 ; les autres seraient reparties vers le client, gênantes seulement s'il appelle des outils.

### Corrigé
- Un modèle sous un jeton par seconde affichait "0 j/s", la division étant entière, comme s'il ne répondait plus. Il affiche "moins de 1 j/s".
- Les noms de modèles tombaient à "openweight-co...", où plus rien ne les distingue. Le plancher du libellé passe à 11 em, les lignes rendent la place que prenaient l'unité "appels", déjà dans le titre de la carte et un pic de contexte à 0 %.
- Le commentaire de `corrections_total` annonçait un nombre de réponses corrigées, là où le compteur additionne les interventions, plusieurs par requête le cas échéant.

## [0.7.0] - 2026-08-06

### Ajouté
- Relais du flux au fil de l'eau : le texte et le raisonnement d'Albert partent dès leur arrivée, les appels d'outils attendent la clôture, le pipeline de correction ayant besoin de la réponse complète. Un portillon retient les octets qui pourraient ouvrir un appel d'outil écrit en XML. `STREAM_ENABLED=false` rétablit l'ancien chemin.
- `PROXY_NOM` titre la page d'état et son onglet, de quoi distinguer deux proxys ouverts côte à côte.
- Carte `clients` sur la page d'état : les mêmes appels que la carte des modèles, rangés par client, reconnu à son `User-Agent` (`Charm-Crush/v0.88.0`, `claude-cli/...`). Sans elle, deux agents visant le même modèle sont indiscernables et la saturation du quota par minute ne se rattache à personne.
- Endpoint `GET /api/v1/models`, la même liste dans la forme native de LM Studio : fenêtre de contexte et capacité vision par modèle. Crush ne lit pas ces champs sur `/v1/models`, sa découverte openai-compat n'y décodant que `id`, `object`, `created` et `owned_by` ; ses modèles arrivaient donc avec une fenêtre nulle, ce qui désactive sa compaction automatique en silence.
- Guide client pour Crush dans `docs/clients/crush.md`.

### Modifié
- Repli par défaut porté de `openweight-large` à `openweight-medium`.
- La carte du quota affiche une ligne par modèle actif au lieu du seul plus gourmand. Deux modèles sollicités ensemble n'en montraient qu'un, alors que le quota d'Albert se compte par modèle.
- La carte des modèles s'intitule "appels aboutis" et ses lignes comptent des appels, pas des requêtes. Un appel n'est enregistré que si Albert a renvoyé un `usage` ; les 429 sont comptés ailleurs et l'ancien libellé laissait croire au total des tentatives.

### Corrigé
- La table des fenêtres de contexte se remplissait une seule fois, au démarrage. Un proxy lancé pendant qu'Albert était indisponible restait sans fenêtres jusqu'au redémarrage manuel. Une reprise en tâche de fond réessaie toutes les 60 secondes et s'arrête au premier succès.
- Les outils serveur d'Anthropic arrivent sans `input_schema` : la requête entière tombait en 400. Ils sont maintenant écartés un par un. `WebSearch` n'est plus exposé du tout, Albert ne pouvant pas l'exécuter.
- Les appels étaient comptés sous le nom de modèle demandé par le client : `deepseek-v4-flash` et `openweight-code-2` faisaient deux lignes pour un seul modèle. Ils sont maintenant rangés sous le nom stable, résolu par la table des fenêtres de contexte.

### Divers
- Documentation PDF : paliers de repli et politique de raisonnement, absents depuis la 0.6.0 ; schéma de flux complété par les pages locales ; légendes et tableau des variables corrigés. Le README s'allège de ce que le PDF traite mieux.

## [0.6.1] - 2026-08-03

### Ajouté
- Bac à sable sur `/chat`, servi par le même `STATUS_ENABLED=true` que la page d'état. Il liste les modèles exposés, envoie le message à `/v1/chat/completions` et affiche la réponse sortie du pipeline de correction. Vérifier une installation ne demande donc plus d'écrire un JSON à la main et la clé Albert reste côté proxy. Mêmes protections que la page d'état : interface locale seulement, hors du CORS permissif.

### Modifié
- La bannière de démarrage annonce la page d'état et le bac à sable avec leur URL complète, aux côtés des quatre endpoints d'API. Leur activation était signalée sans adresse. L'URL affichée est celle du bouclage, la seule que ces deux routes acceptent, même quand `PROXY_HOST` ouvre l'écoute sur le réseau.

## [0.6.0] - 2026-08-03

### Ajouté
- Repli par palier de modèle Claude : `ALBERT_FALLBACK_HAIKU`, `_SONNET`, `_OPUS` et `_FABLE`. Claude Code envoie ses tâches de fond (titres, résumés, compactage) en Haiku ; les router vers un petit modèle évite de payer le modèle de la conversation pour ça. Un palier non renseigné reprend `ALBERT_FALLBACK_MODEL`, donc rien ne change sans configuration.
- Politique de raisonnement `REASONING_POLICY`, déclinable par palier : `defaut` n'envoie rien, `client` suit la demande de Claude Code, `actif` et `coupe` tranchent à sa place. Le réglage est par palier parce que `openweight-medium` et `openweight-small` refusent `chat_template_kwargs` par un 400.
- Le raisonnement renvoyé par Albert est relayé au client, ce qui restait à faire depuis la 0.5.0. Bloc `thinking` sur `/v1/messages`, champ tel quel sur `/v1/chat/completions`, flux SSE compris.
- Page d'état optionnelle (`STATUS_ENABLED=true`) sur `/` et `/status`. Elle ouvre sur la part du quota par minute déjà consommée, la seule question qui se pose en session. Réservée à l'interface locale et tenue hors du CORS permissif ; en lecture seule.
- La page compte aussi les corrections par type, les refus 429 par type de limite, les erreurs renvoyées au client, les requêtes par endpoint, les latences p50/p95 et le pic d'occupation du contexte.
- Fidélité de la traduction Anthropic vers OpenAI : ce que le proxy renonce à transmettre faute d'équivalent (`stop_sequences`, blocs non modélisés, raisonnement des tours précédents, images inexploitables) était jusqu'ici muet. S'y ajoutent la distribution des `stop_reason` et l'expansion du nombre de messages.
- Notes de version rédigées à la main dans `docs/notes-de-version/<TAG>.md`, que `releases.sh` préfère à la section du CHANGELOG. Les deux textes n'ont pas le même lecteur et les recopier l'un dans l'autre donnait des notes interminables.

### Corrigé
- Les erreurs de `/v1/messages` étaient toutes aplaties en 502 `api_error`. Un 429 de quota arrivait donc chez Claude Code sans son statut, sans son `Retry-After` ni son motif et le client relançait aussitôt. Le statut du backend est maintenant relayé, avec le nom d'erreur Anthropic correspondant.
- En-tête `x-should-retry: false` quand le proxy a épuisé ses propres tentatives, pour que le client ne relance pas une seconde boucle de reprise par-dessus la sienne.
- `releases.sh` vérifie la concordance des trois numéros de version (`Cargo.toml`, `Cargo.lock`, documentation LaTeX) avant de compiler. Un oubli publiait une version dont le PDF annonçait la précédente.

## [0.5.0] - 2026-07-30

### Ajouté
- Délai des appels à Albert réglable par `ALBERT_TIMEOUT_SECS`, porté de 120 à 300 secondes par défaut. Le temps de lecture du contexte croît beaucoup plus vite que sa taille et l'ancienne borne coupait les conversations longues. Au-delà de 300 secondes, Claude Code a de toute façon abandonné de son côté.
- Durée de l'appel et jetons de sortie ajoutés à la ligne de journal d'usage du contexte. Le proxy interrogeant Albert sans streaming, cette durée est aussi celle que le client passe sans rien voir arriver.
- Les champs de requête que le proxy ne connaît pas sont transmis à Albert tels quels (`top_p`, `stop`, `chat_template_kwargs`...) au lieu d'être perdus à la réémission. Seul `stream_options` est écarté, sans objet une fois le flux coupé.
- Fenêtre de contexte exposée par `GET /v1/models`, sous le champ `max_context_length` d'Albert. Un client qui découvre les modèles par cet endpoint peut désormais gérer le remplissage du contexte.
- Plugin de découverte des modèles pour OpenCode, `opencode/albert-modeles.js`. OpenCode n'interroge pas `/v1/models` : les modèles absents de `opencode.json` restaient invisibles alors que le proxy les servait.

### Modifié
- Le plugin OpenCode fusionne champ par champ au lieu de remplacer l'entrée entière. Déclarer le seul `reasoning: true` à la main faisait perdre la fenêtre de contexte apportée par la découverte.
- Icône du message remontée avant le contexte de spans, au contact du niveau. Sa place dépendait jusqu'ici de la longueur du préfixe, alors que c'est elle qui fait reconnaître une ligne dans un journal qui défile.
- Préfixe des lignes de journal console allégé, de 133 à 61 caractères. Les spans conservent tous leurs attributs : l'export OTLP est inchangé.

### Corrigé
- Cooldown des quotas longs armé par modèle et non plus sur tout le backend. Albert applique ses quotas par routeur : un 429 journalier sur le modèle de repli bloquait aussi, pendant des heures, les requêtes vers un modèle sans limite journalière.

### Divers
- Refonte de la documentation LaTeX, réorganisée en treize sections : utiliser le proxy, le comprendre, y contribuer. Chaque sujet ne vit plus qu'à un endroit. Trois erreurs de fond en sont sorties, dont un tableau des modèles qui en comptait quatre au lieu de six.
- Documentation Markdown alignée sur le même travail : affirmations devenues fausses dans le README, exemple d'intercepteur qui ne compilait plus, arborescences périmées.
- Découpage des fichiers Rust trop longs, aucun ne dépassant plus les 200 lignes de code que se fixe le projet. Aucun changement de comportement.
- Revue des en-têtes de module : huit fichiers n'en avaient aucun, quatre étaient devenus faux. Les cinq avertissements de `cargo doc` disparaissent au passage.
- Carte des modules de `docs/architecture.md` remise en concordance avec l'arborescence et mêmes corrections de chemin dans la documentation LaTeX.
- Les 246 000 jetons par minute sont la valeur de `DeepSeek-V4-Flash` tous rôles, pas une caractéristique de compte : précisé dans `docs/clients/claude-code.md`, avec le régime particulier de ce modèle.
- Correction d'une affirmation fausse sur le streaming dans `docs/notes-techniques.md` : Claude Code coupe chaque tentative vers 300 secondes et réémet, non 600. La conclusion pratique ne change pas, le backoff restant largement en deçà.
- Documentation LaTeX mise en concordance avec le code de la 0.4.1 : le pipeline compte trois intercepteurs et non deux et la normalisation de `tools` / `tool_choice` y manquait.
- Deux pièges de consommation documentés pour Claude Code : le classifieur du mode "auto", environ 25 000 jetons d'entrée par commande et le catalogue d'outils, environ 87 % du corps de la requête.

## [0.4.1] - 2026-07-29

### Ajouté
- Démarrage automatique sous Windows : `services/autostart_windows.cmd` et `services/autostart_windows.ps1`.
- Réparation des arguments JSON des tool calls, par le nouvel intercepteur `ToolCallArgsRepair`. Les tool calls natifs d'Albert traversaient le pipeline sans que leur champ `arguments` soit examiné : un JSON tronqué arrivait tel quel chez le client, qui ne pouvait qu'abandonner l'appel. Des arguments irréparables sont transmis intacts plutôt que remplacés par un objet vide, que le client exécuterait pour de bon.

### Corrigé
- Requêtes rejetées en 400 par Albert sur le couple `tools` / `tool_choice`. Un tableau `tools` vide, que Claude Code envoie sur ses requêtes auxiliaires, faisait refuser la requête entière ; symétriquement, un `tool_choice` sans `tools` était refusé aussi. Les deux champs sont mis en conformité avant l'envoi.
- Appels d'outils jamais émis lorsque le client omet `tool_choice` : quatre des cinq modèles d'Albert répondent alors par du texte à la place de l'appel et l'agent commente au lieu d'agir. Le proxy explicite la valeur `"auto"`, que la spécification OpenAI donne déjà pour défaut en présence d'outils.
- Corps d'erreur amont illisibles dans les journaux, Albert réinjectant la requête entière dans ses erreurs de validation. L'aperçu est tronqué à 400 caractères, le corps complet restant disponible en `RUST_LOG=trace`.
- Fenêtre de jetons par minute mal couverte par le backoff des 429 : les trois marches cumulaient 42 secondes pour une fenêtre de 60. Une quatrième marche porte le cumul à 90 secondes.
- Reprise du chargement des fenêtres de contexte. Préchargées une seule fois au démarrage, elles restaient absentes jusqu'au redémarrage si Albert était injoignable à cet instant. Un rechargement est retenté en tâche de fond, sans retarder le client.

### Divers
- Revue de conformité de toute la documentation. Trois corrections de fond : la documentation LaTeX annonçait la version 0.3.4 et une licence CC BY-SA 4.0 au lieu de la Licence Ouverte 2.0 et `docs/configuration.md` ne décrivait que sept des quatorze variables reconnues.
- Rangement de la racine du dépôt en sous-dossiers thématiques (`docs/`, `scripts-test/`, `services/`). `test_service.sh` devient `services/service_linux.sh`.
- Clarification des descriptions et révision du schéma d'architecture (README, `docs/architecture.md`, documentation LaTeX et PDF).
- Précision de l'URL par défaut du proxy dans le README et la documentation PDF.
- Reformatage `cargo fmt` de l'ensemble du code, qui avait dérivé sur quatorze fichiers. Aucun changement de comportement.
- Contrôles qualité ajoutés à `releases.sh` avant les compilations : `cargo fmt --check`, `cargo clippy -D warnings` et `cargo test`. Codeberg n'exposant pas d'Actions pour ce dépôt, le script de release est le seul endroit où les imposer.
- Accentuation française rétablie dans `releases.sh`, seul fichier du dépôt encore désaccentué.
- Contrôle de provenance du binaire ARM64 dans `releases.sh` : c'est le seul artefact que le script ne compile pas lui-même et rien ne distinguait un binaire à jour d'un binaire oublié d'une release précédente. Le SHA gravé dans sa bannière est comparé à celui du commit ciblé.

## [0.4.0] - 2026-07-23

### Ajouté
- Couche CORS permissive (`CorsLayer` de tower-http) sur le routeur : les applications web servies depuis une autre origine (par exemple le widget OpenBoard Albert-Board en `file://`) peuvent appeler le proxy en secours. L'API Albert n'émet aucun en-tête CORS, le proxy local devient donc une passerelle utilisable directement depuis un navigateur. L'authentification reste portée par la clé du `.env`, sans credentials côté navigateur.
- Délai de grâce à l'arrêt (10 s) avec sortie forcée, en complément de l'extinction propre SIGINT/SIGTERM : une connexion en streaming qui ne se ferme pas ne bloque plus l'arrêt jusqu'au `SIGKILL` de systemd.
- Timeout de lecture du corps des requêtes entrantes (60 s, protection contre les clients "slow loris"), sans limiter la durée des réponses en streaming.

### Corrigé
- Propagation du vrai statut HTTP au client : un 429 ou un 5xx d'Albert (ou du passthrough Anthropic) n'est plus aplati en 500 générique, le client peut donc appliquer son backoff.
- Relais de l'en-tête `Retry-After` sur ces erreurs (chemin Albert et passthrough), ainsi que des en-têtes `anthropic-ratelimit-*` et `x-request-id` en passthrough.
- Propagation du flag `is_error` des `tool_result` Anthropic : un résultat d'outil en échec est préfixé `[ERREUR OUTIL]` avant l'envoi à Albert, qui ignorait auparavant l'échec.
- Les outils dont le nom contient un tiret (kebab-case) au format `[TOOL_CALLS]nom{...}` ne sont plus silencieusement ignorés : le tiret est autorisé, conformément à la spécification OpenAI.
- Plus de chunk SSE vide (message perdu) quand le contenu d'une réponse est au format `Parts` sans tool_calls.
- Avertissement journalisé quand la réponse d'Albert ne contient pas de bloc `usage` (tokens comptés à 0), au lieu d'un décompte silencieusement faux.
- Normalisation des URL Albert (`joindre_url`) : une `ALBERT_API_URL` terminée par un slash ne produit plus une URL à double slash rejetée en 404.
- `build.rs` surveille `.git/logs/HEAD` : la bannière de version (`GIT_SHA`) n'est plus obsolète après un commit sur une branche existante.

### Divers
- Timeout de la requête Albert extrait en constante nommée (`ALBERT_TIMEOUT_SECS`, 120 s).
- Suppression du second chargement de `.env` dans `Config::from_env` : le fichier `.env` est désormais chargé une seule fois, par l'exécutable `main`.
- `test_service.sh` source `~/.cargo/env` s'il existe : le script fonctionne désormais en exécution non interactive (SSH, cron), où `cargo` n'est pas dans le `PATH`.
- Conformité typographique (ponctuation ASCII) et accentuation française des commentaires et des messages de log ; francisation des identifiants restants dans `streaming.rs`. Aucun changement de comportement.
- Découpage des gros fichiers en sous-modules (parseur XML `xml_tool_call`, intercepteur `tool_call_fixer`, backend `albert_client`, module `translate` réparti par sens de traduction) pour améliorer la lisibilité et la maintenabilité. Aucun changement de comportement.
- Consolidation des scripts de release en un seul `releases.sh`.
- Désynchronisation connue entre la représentation en base de Codeberg et l'état git réel du dépôt `jbousquie/llm-proxy` (bannière "The database representation of this repository is out of synchronization" persistante malgré plusieurs poussées). L'administrateur Gusted a proposé une resynchronisation côté Codeberg, à confirmer par un nouveau push pour vérifier si le problème sous-jacent (peut-être lié à des coupures SSH intermittentes observées lors de poussées) se reproduit. Suivi côté Codeberg : [Codeberg/Community#2892](https://codeberg.org/Codeberg/Community/issues/2892#issuecomment-19842928).

## [0.3.4] - 2026-07-19

### Corrigé
- Détection et correction d'un nouveau format de tool call mal formé, observé avec `openweight-medium` (Mistral-Small-3.2-24B) : le jeton littéral `[TOOL_CALLS]` suivi directement du nom de fonction puis d'un objet JSON d'arguments (`[TOOL_CALLS]terminal{"command": "date"}`), distinct du format XML `<tool_call><function=...>` déjà corrigé. Sans cette correction, le message brut non exécuté était livré tel quel au client (observé via Hermes Agent en self-chat WhatsApp).

### Ajouté
- Binaire Linux ARM64 optionnel dans `releases.sh`, à compiler nativement (le cross-compile via `cross`/Docker produit une glibc trop récente pour Raspberry Pi OS/Debian stable) puis à déposer dans `dist-arm64/llm-proxy` avant de lancer le script.

## [0.3.3] - 2026-07-17

### Ajouté
- Export des traces vers un collecteur OpenTelemetry (OTLP), opt-in via `OTLP_ENABLED` : chaque requête HTTP devient une trace (span d'opération + span fils `albert_send`, attributs aux conventions sémantiques OpenTelemetry) où se rattachent le pourcentage de contexte, les corrections de tool calls et les retries 429. L'export reste au niveau `info` indépendamment de `RUST_LOG`, une URL de collecteur malformée n'empêche pas le démarrage.
- Extinction propre sur SIGINT/SIGTERM : le serveur termine les requêtes en cours puis vide le tampon d'export OTLP avant de quitter.
- `claude-albert.sh` transmet désormais les arguments passés sur la ligne de commande à `claude`.
- Documentation générale du proxy au format LaTeX/PDF (`docs/documentation.pdf`) : points d'entrée, fonctionnement, architecture, clients CLI.
- Guide de contribution (`CONTRIBUTING.md`).
- Guide de configuration pour le client Hermes Agent (`docs/clients/hermes-agent.md`).
- Journalisation du pourcentage de contexte utilisé à chaque requête, pour repérer les échanges qui approchent la fenêtre de contexte d'Albert. (#23)

### Modifié
- Les lignes de log émises pendant une requête portent désormais un préfixe de span (`http{...}:`) qui distingue les requêtes concurrentes, que l'export OTLP soit actif ou non.
- Icônes 🔧 et ✅ ajoutées aux logs de correction de tool call, pour repérer d'un coup d'œil les requêtes assainies. (#19)

### Corrigé
- Les messages système insérés par Claude Code au milieu d'une conversation (`<system-reminder>`) sont désormais fusionnés dans le message voisin avant l'envoi à Albert, qui rejetait la requête (400) quand le rôle `system` apparaissait ailleurs qu'en tête.
- L'endpoint `/v1/chat/completions` retire désormais le préfixe d'alias `anthropic-albert/` avant d'appeler Albert, comme le fait déjà `/v1/messages`. Un client OpenAI qui réutilise l'id renvoyé par `/v1/models` (Hermes Agent, par exemple) échouait auparavant avec une erreur 404 "Model not found".

### Documentation
- Explication, dans le README, du fait que `contextWindow` doit suivre la valeur d'Albert. (#22)
- Guide OpenCode : comment les `instructions` et les `permissions` limitent les questions posées à l'utilisateur. (#20)
- Ajout d'un `CHANGELOG.md`, désormais utilisé comme source des notes de release. (#21)
- Correction du décompte des endpoints exposés (quatre au lieu de deux) dans le README et `docs/architecture.md` : ajout de `/v1/messages/count_tokens` et `/v1/models`.

## [0.3.1] - 2026-07-08

### Corrigé
- Erreur 400 "Unexpected role 'user' after role 'tool'" d'Albert quand un message `user` suit directement un résultat d'outil : le proxy insère un tour assistant minimal à cette frontière. Débloque les clients en mode agent (OpenCode, Claude Code via `/v1/messages`) après un tour d'outil. (#17)

### Documentation
- README réorganisé en page d'accueil + dossier `docs/` (guides par client, architecture, notes techniques). (#16)
- Correction de la liste des modèles Claude Code. (#15)

## [0.3.0] - 2026-07-06

Version majeure : support de Claude Code, résilience 429, durcissement de la correction des tool calls.

### Ajouté
- Support de Claude Code via un endpoint Anthropic `/v1/messages`, traduit vers/depuis le format OpenAI, avec lanceurs Linux et Windows. (#12)
- Résilience face aux 429 d'Albert, opt-in via `RETRY_ENABLED` (backoff adaptatif, distinction RPM/RPD/TPD). (#1)
- `ToolCallSanitizerInterceptor` : filtre les tool_calls natifs d'Albert au `function.name` corrompu. (#4)
- Bannière de version au démarrage (version + SHA git + date de build). (#7)

### Corrigé
- Parser de tool_call XML : ne se déclenche plus à tort sur des balises citées dans la prose markdown. (#3)
- Respect de `RUST_LOG` via EnvFilter et chargement de dotenv avant l'initialisation des logs. (#2, #9)
- Journalisation de la chaîne d'erreur complète. (#10)
- Découpage UTF-8 sûr dans les aperçus d'erreur. (#5)

### Divers
- Licence Ouverte 2.0 (Etalab). (#11)
- Filtre moins restrictif et build Nix (contribution externe). (#8)

[Non publié]: https://codeberg.org/jbousquie/llm-proxy/compare/v0.13.0...master
[0.13.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.13.0
[0.12.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.12.0
[0.11.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.11.0
[0.10.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.10.0
[0.9.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.9.0
[0.8.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.8.1
[0.8.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.8.0
[0.7.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.7.0
[0.6.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.6.1
[0.6.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.6.0
[0.5.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.5.0
[0.4.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.4.1
[0.4.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.4.0
[0.3.4]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.4
[0.3.3]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.3
[0.3.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.1
[0.3.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.0
