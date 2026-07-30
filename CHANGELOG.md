# Journal des modifications

Toutes les modifications notables de ce projet sont documentées dans ce fichier.

Le format s'inspire de [Keep a Changelog](https://keepachangelog.com/fr/1.0.0/),
et ce projet suit le [versionnage sémantique](https://semver.org/lang/fr/).

## [Non publié]

### Ajouté
- Délai des appels à Albert réglable par `ALBERT_TIMEOUT_SECS`, et porté de 120 à 300 secondes par défaut. Le temps mis par Albert à lire un contexte croît beaucoup plus vite que sa taille : mesuré le 30 juillet 2026, un prompt inédit de 12 400 jetons coûte 6 secondes, un de 28 100 jetons en coûte 71, et le même renvoyé aussitôt 0,4 seconde grâce au cache de préfixe. Une conversation devenue longue dépassait donc l'ancienne borne et se voyait coupée par le proxy, avec une erreur de timeout que rien n'expliquait côté client. Le plafond de 300 secondes n'est pas arbitraire : Claude Code abandonne chaque tentative aux alentours de cette durée et réémet sa requête, si bien qu'attendre davantage ferait patienter le proxy sur une réponse dont plus personne ne veut, en laissant une seconde requête reconsommer le quota. Une valeur illisible, négative ou nulle est ignorée avec un avertissement plutôt que d'être appliquée : zéro ne désactive pas le délai chez `reqwest`, il le rend immédiat. Le délai retenu est journalisé au démarrage.
- Durée de l'appel à Albert et jetons de sortie ajoutés à la ligne de journal d'usage du contexte, qui devient par exemple `📊 Contexte openweight-code-2 : 10489 / 393216 tokens (2%) -- réponse en 56.2 s pour 912 jeton(s), 16 jeton(s)/s`. Le proxy interrogeant Albert sans streaming, cette durée est aussi celle que le client passe sans rien voir arriver : une session OpenCode a montré quatre attentes de 18 à 56 secondes sans le moindre 429, et il fallait soustraire des horodatages du journal pour établir qu'elles venaient d'Albert et non du proxy. Le débit n'est affiché qu'au-delà d'une seconde d'appel, en dessous il mesurerait surtout la latence réseau, et il est omis quand la réponse ne contient aucun jeton de sortie. Une réponse sans bloc `usage` conserve au moins sa durée. Le cas des appels d'outils est traité à part : Albert y renvoie `completion_tokens: 0`, vérifié sur un appel dont les arguments étaient complets, si bien qu'un affichage littéral laisserait croire à une réponse vide et donc à un défaut du proxy. La ligne nomme alors la cause au lieu de donner un compte faux, ce qui compte d'autant plus qu'en session agentique la plupart des tours sont des appels d'outils.
- Passe-plat des champs de requête inconnus vers Albert, par un fourre-tout `serde(flatten)` sur `ChatCompletionRequest`. Le proxy ne déclare que les champs sur lesquels il agit et perdait tous les autres à la réémission, alors que ce sont les leviers habituels de pilotage d'un modèle : `top_p`, `stop`, `seed`, ou les extensions propres à un moteur. Le cas concret est le `chat_template_kwargs` par lequel la configuration OpenCode publiée par l'équipe Albert active le raisonnement de DeepSeek-V4-Flash : la même question donne désormais "2+2 = 4." en sept jetons avec l'option, contre "4" en un seul sans elle, preuve que le champ atteint le modèle. Le proxy recopie sans interpréter et laisse Albert valider. Une exception, `stream_options`, est écartée : elle n'a de sens qu'avec un flux, que le proxy vient de couper juste avant. Le raisonnement renvoyé dans un champ de réponse propre au modèle n'est pas relayé pour autant, la réponse restant reconstruite à partir des seuls champs connus.
- Fenêtre de contexte exposée par `GET /v1/models`, sous le champ `max_context_length` d'Albert, relayé tel quel. Le proxy la connaissait déjà, il l'utilise pour journaliser le pourcentage de contexte consommé, mais ne la transmettait pas. Un client qui découvre les modèles par cet endpoint ne pouvait donc pas gérer le remplissage du contexte. Claude Code, qui ignore les champs qu'il ne connaît pas, n'est pas affecté ; le champ est omis plutôt que nul quand Albert ne déclare pas de fenêtre, pour distinguer une valeur inconnue d'une valeur nulle.
- Plugin de découverte des modèles pour OpenCode, `opencode/albert-modeles.js`. OpenCode n'interroge pas `/v1/models` pour un provider `openai-compatible` : il n'affiche dans `/model` que les modèles inscrits dans `opencode.json`, si bien que `openweight-code-2` et `openweight-ocr` restaient invisibles alors que le proxy les servait. Le plugin lit l'endpoint au démarrage et complète la liste des modèles du provider, fenêtre de contexte comprise, en retirant le préfixe `anthropic-albert/` que les clients OpenAI ne doivent pas renvoyer à Albert. Les modèles déclarés à la main gardent la priorité, et un proxy arrêté fait abandonner la découverte au bout de deux secondes plutôt que de retarder le démarrage.

### Modifié
- Fusion champ par champ dans le plugin de découverte OpenCode, là où une entrée écrite à la main remplaçait le modèle découvert en entier. Déclarer le seul `reasoning: true`, drapeau qui commande le réglage d'effort côté client, faisait donc perdre la fenêtre de contexte apportée par la découverte. La page OpenCode gagne au passage trois précisions vérifiées le 30 juillet 2026 : ce drapeau doit être déclaré à la main puisqu'Albert n'annonce aucune capacité de ce genre, `openweight-code-2` et `openweight-large` acceptent l'option de raisonnement quand `openweight-medium` et `openweight-small` la refusent par un 400 `chat_template is not supported for Mistral tokenizers`, et la clé `contextWindow` que la page recommandait autrefois n'existe pas dans le schéma d'OpenCode, si bien qu'une entrée qui la porte se retrouve avec une fenêtre nulle.
- Icône du message remontée avant le contexte de spans, au contact du niveau : `INFO 📚 http{GET /v1/models}: /v1/models: 6 modèle(s) exposé(s)` là où le formatteur par défaut la repoussait derrière le préfixe. C'est elle qui permet de reconnaître la nature d'une ligne dans un journal qui défile, et sa place dépendait jusqu'ici de la longueur du préfixe. Le formatteur par défaut n'offrant aucun réglage d'ordre, la couche console reçoit un `FormatEvent` complet (`src/telemetry/format_console.rs`) qui reproduit le reste à l'identique, horodatage atténué, niveau sur cinq colonnes et coloré, noms de spans en gras. L'icône est détachée du message par un critère sans table de plages : un caractère qui n'est ni ASCII ni alphanumérique, ce qui prend les pictogrammes composés comme le sélecteur de variante d'un `⚠️` sans amputer un message commençant par une majuscule accentuée.
- Préfixe des lignes de journal console allégé, par un formatteur de champs propre à cette couche (`src/telemetry/champs_console.rs`, `telemetry.rs` devenant un module répertoire pour l'accueillir). Les spans portent des attributs nommés selon les conventions sémantiques OpenTelemetry, que les tableaux de bord HTTP reconnaissent sans configuration, et le formatteur par défaut les imprimait tous : le préfixe atteignait 133 caractères avant le moindre message, dont trois fois la même information puisque `otel.name` vaut déjà méthode plus chemin. La couche console n'affiche désormais que la valeur des champs qui aident à relier une ligne à sa requête, nom de l'opération et modèle Albert, soit `http{POST /v1/chat/completions}:albert_send{openweight-code-2}:` en 61 caractères. Les spans conservent tous leurs attributs, l'export OTLP est donc inchangé. Le tri suit un critère unique et non une liste à maintenir : un nom pointé est un attribut normalisé, destiné à l'export, alors qu'un champ écrit à la main dans le code est un identifiant Rust, donc sans point, et reste affiché sous la forme `nom=valeur`. Les caractères de contrôle sont échappés comme le fait le visiteur par défaut, un corps d'erreur venu d'Albert ne pouvant ainsi pas injecter de séquence ANSI dans le terminal.

### Corrigé
- Cooldown des quotas longs armé par modèle et non plus sur tout le backend, dans `src/backend/retry/throttle.rs`. Un 429 journalier (RPD ou TPD) plaçait jusqu'alors le backend Albert entier en cooldown jusqu'au minuit UTC suivant, et le refus local frappait ensuite indistinctement tous les modèles. Or Albert applique ses quotas par routeur, et l'annonce du 27 juillet 2026 qui supprime les limites journalières du seul `DeepSeek-V4-Flash` rend la divergence des régimes courante. Sur une configuration où le classifieur du mode "auto" de Claude Code consomme `ALBERT_FALLBACK_MODEL`, l'épuisement du quota journalier de ce repli pouvait ainsi refuser pendant des heures des requêtes vers un modèle dépourvu de toute limite journalière. La fenêtre des 429 récents, qui décale le backoff initial, et le compteur d'abandons consécutifs suivent la même indexation : ils ne reflètent plus que l'état du modèle visé. Les clés de la table venant du champ `model` des requêtes clientes, les entrées devenues inertes sont purgées à chaque écriture. Les six informations décrivant un 429 sont par ailleurs regroupées dans une structure `Refus429`, la signature de `handle_429_decision` atteignant sans cela huit paramètres.

### Divers
- Revue des en-têtes de module de tous les fichiers Rust. Huit n'en avaient aucun, faute d'une passe de documentation sur l'existant : les en-têtes du projet sont tous arrivés avec le commit qui créait leur module, si bien que les plus anciens (`backend/mod.rs`, `config.rs`, `interceptors/mod.rs` et `traits.rs`, `models/mod.rs`, `openai.rs` et `tests.rs`, `utils/mod.rs`) n'ont jamais été décrits. Quatre en-têtes existants étaient devenus faux ou imprécis : `anthropic_client.rs` situait encore le relais vers le client dans `main.rs` alors qu'il vit dans `http/anthropic.rs` depuis l'extraction de la couche HTTP, `retry/mod.rs` présentait le cooldown comme global, `classify.rs` comptait quatre tentatives là où il s'agit de quatre réessais après l'appel initial, et `http/models.rs` réservait l'endpoint à Claude Code. Deux défauts de forme sont corrigés au passage : une ligne de plus de cent caractères et un bloc de code non typé dans `streaming.rs`, que rustdoc aurait pris pour du Rust. Les cinq avertissements de `cargo doc` disparaissent également, des balises XML citées hors bloc de code étant lues comme du HTML.
- Carte des modules de `docs/architecture.md` remise en concordance avec l'arborescence. Trois entrées désignaient des fichiers devenus des répertoires (`albert_client`, `xml_tool_call`, `tool_call_fixer`), trois modules manquaient (`json_repair`, `tool_call_args_repair`, `telemetry/`), et le schéma parlait encore d'un cooldown long plutôt que par modèle. La même correction de chemin est appliquée dans la documentation LaTeX, qui citait `src/utils/xml_tool_call.rs` en deux endroits. Le PDF a été recompilé.
- Situation des 246 000 jetons par minute dans `docs/clients/claude-code.md`. Le chiffre y était présenté comme la caractéristique d'un compte, alors que le plafond dépend du modèle visé autant que du rôle : c'est la valeur tous rôles de `DeepSeek-V4-Flash` depuis le 27 juillet 2026, désormais accompagnée des liens vers la grille officielle. Le régime particulier de ce modèle est décrit dans une note, limites journalières supprimées et expérimentation jusqu'au 1er octobre 2026. Le paragraphe sur le déplacement d'`ALBERT_FALLBACK_MODEL` est par ailleurs complété : il n'examinait que le cas du repli pointé sur le modèle de la conversation, sans dire que le pointer sur un modèle inutilisé ne sert pas davantage, le classifieur épuisant alors le quota de ce dernier.
- Correction d'une affirmation fausse dans `docs/notes-techniques.md`, publiée telle quelle en 0.4.1 : la section sur le streaming SSE annonçait que seul le timeout global de requête du client s'appliquait pendant l'attente du proxy, soit 600 secondes pour Claude Code. La mesure donne en réalité une coupure de chaque tentative aux alentours de 300 secondes, suivie d'une réémission de la requête. Le seuil ne correspond à aucune des constantes lisibles dans le client et reste inexpliqué ; la conclusion pratique, elle, ne change pas, les 132 secondes que peut cumuler le backoff restant largement en deçà. Deux précautions sont ajoutées : une fenêtre d'observation trop courte conclut à tort qu'aucune réémission n'a lieu, et allonger le backoff jusqu'à approcher les 300 secondes ferait réémettre le client pendant que le proxy attend encore, reconsommant le quota que le backoff cherche à laisser se reconstituer.
- Mise en concordance de la documentation LaTeX avec le code publié en 0.4.1. Deux passages étaient devenus faux : la section sur le pipeline annonçait deux intercepteurs alors qu'il en compte trois depuis l'ajout de `ToolCallArgsRepair`, extrait de code inclus, et la carte des modules citait `src/backend/albert_client.rs` alors que ce module est un répertoire depuis plusieurs versions. La normalisation du couple `tools` / `tool_choice`, correctif principal de la 0.4.1, n'y figurait pas davantage : elle prend sa place dans la liste des adaptations de requête et parmi les refus d'Albert présentés en introduction. Le PDF a été recompilé.
- Documentation de deux pièges de consommation propres à Claude Code, dans `docs/clients/claude-code.md`. Le mode de permission "auto" soumet chaque commande à un classifieur de sûreté qui interroge `claude-sonnet-5`, requête que le repli du proxy envoie à `ALBERT_FALLBACK_MODEL` avec le contexte complet : de l'ordre de 25 000 jetons d'entrée par commande, de quoi saturer un quota de 246 000 jetons par minute en cinq à douze commandes, le symptôme visible étant un message d'indisponibilité qui ne mentionne ni Albert ni le proxy. Le second piège est le catalogue d'outils, transmis entier à chaque tour et représentant environ 87 % du corps de la requête. La liste des modèles exposés dans `/model` y est par ailleurs complétée par `openweight-code-2`.

## [0.4.1] - 2026-07-29

### Ajouté
- Démarrage automatique sous Windows : `services/autostart_windows.cmd` et `services/autostart_windows.ps1`.
- Réparation des arguments JSON des tool calls, par le nouvel intercepteur `ToolCallArgsRepair`. Les `tool_calls` reconstruits par le proxy portaient des arguments qu'il avait lui-même sérialisés, donc toujours valides, mais ceux qu'Albert renvoie nativement traversaient le pipeline sans que leur champ `arguments` soit jamais examiné : un JSON tronqué ou portant une virgule surnuméraire arrivait tel quel chez le client, qui ne pouvait qu'abandonner l'appel d'outil. Le balayage suit l'état des chaînes littérales, de sorte qu'une accolade ou une virgule écrite dans une valeur ne soit jamais prise pour un caractère de structure, et la pile des ouvrants garantit que les fermetures se font dans le bon ordre. Des arguments irréparables sont transmis intacts plutôt que remplacés par un objet vide : ce dernier donnerait un appel d'outil syntaxiquement correct mais dépourvu de ses paramètres, que le client exécuterait pour de bon.

### Corrigé
- Requêtes rejetées en 400 par Albert sur le couple `tools` / `tool_choice`. Un tableau `tools` vide, que Claude Code envoie sur ses requêtes auxiliaires comme la génération du titre de session, faisait refuser la requête entière ("`tools` must not be an empty array") ; symétriquement, un `tool_choice` transmis sans `tools` provoquait "When using `tool_choice`, `tools` must be set". Les deux champs sont désormais mis en conformité avant l'envoi.
- Appels d'outils jamais émis lorsque le client omet `tool_choice`. Une liste d'outils non vide transmise sans ce champ laisse quatre des cinq modèles de conversation d'Albert répondre par du texte à la place de l'appel, même sur une consigne impérative triviale à outil unique : `openweight-code-2` s'arrête après une phrase d'annonce, les autres rédigent une longue réponse. Vu de Claude Code, l'agent commente au lieu d'agir. Le proxy explicite donc la valeur `"auto"`, que la spécification OpenAI donne déjà pour défaut en présence d'outils : l'appel redevient possible sans être forcé, et la requête du client n'est pas altérée sur le fond.
- Corps d'erreur amont illisibles dans les journaux. Albert réinjecte la requête entière dans ses erreurs de validation, si bien qu'une seule ligne pesait plusieurs kilo-octets et noyait le motif du refus. L'aperçu est tronqué à 400 caractères, le corps complet restant disponible en `RUST_LOG=trace`.
- Fenêtre de jetons par minute d'Albert mal couverte par le backoff des 429. Elle se réinitialise sur 60 secondes alors que les trois marches cumulaient 42 secondes sur le chemin sans décalage : une session saturée épuisait ses réessais avant la réouverture du quota et abandonnait à quelques secondes du but. Une quatrième marche porte le cumul à 90 secondes, et `MAX_RETRIES` suit le tableau, faute de quoi elle resterait inatteignable.
- Reprise du chargement des fenêtres de contexte. Préchargées une seule fois au démarrage, elles restaient définitivement absentes si Albert était injoignable à cet instant : les logs d'usage perdaient leur pourcentage jusqu'au redémarrage du proxy, sans que rien ne le signale. Un rechargement est désormais retenté en tâche de fond dès qu'une réponse arrive avec une fenêtre inconnue, sans retarder le client puisque cette information ne sert qu'aux logs. Les reprises sont espacées d'au moins 60 s tant qu'Albert ne répond pas, et une table déjà chargée n'est jamais rechargée : un modèle qui n'y figure pas (audio, sans `max_context_length`) en est réellement absent.

### Divers
- Revue de conformité de toute la documentation. Trois corrections de fond : la documentation LaTeX annonçait la version 0.3.4 et une licence CC BY-SA 4.0 au lieu de la Licence Ouverte 2.0, et `docs/configuration.md` ne décrivait que sept des quatorze variables d'environnement reconnues (les cinq variables de passthrough Anthropic, `ALBERT_FALLBACK_MODEL` et `RUST_LOG` manquaient). Le reste porte sur des références périmées (`test_service.sh`, cases de suivi non cochées dans `docs/PLAN.md` et `docs/ROADMAP.md`), une clé JSON mal nommée dans le guide QwenCode, l'accentuation (dont "Jérôme" et les commentaires du source LaTeX visibles dans le PDF), une apostrophe typographique dans le README et l'uniformisation du vocabulaire technique sur celui de la documentation LaTeX. Le PDF a été recompilé.
- Rangement de la racine du dépôt en sous-dossiers thématiques (`docs/`, `scripts-test/`, `services/`). `test_service.sh` devient `services/service_linux.sh` : la commande de mise à jour d'un service installé change en conséquence.
- Clarification des descriptions et révision du schéma d'architecture (README, `docs/architecture.md`, documentation LaTeX et PDF).
- Précision de l'URL par défaut du proxy dans le README et la documentation PDF.
- Reformatage `cargo fmt` de l'ensemble du code. Le dépôt avait dérivé sur quatorze fichiers : retours à la ligne, indentation des appels imbriqués, regroupement des imports. Aucun changement de comportement, `cargo fmt` ne touchant qu'à la présentation.
- Contrôles qualité ajoutés à `releases.sh`, avant les compilations : `cargo fmt --check`, `cargo clippy -D warnings` et `cargo test`. Ils s'exécutent dans le worktree placé sur le commit ciblé, donc sur ce qui est réellement publié et non sur d'éventuelles modifications locales. Codeberg n'exposant pas d'Actions pour ce dépôt, le script de release est le seul endroit où ces vérifications peuvent être imposées, et un échec interrompt désormais la publication.
- Accentuation française rétablie dans les commentaires et les messages de `releases.sh`, seul fichier du dépôt encore désaccentué. Les noms de variables restent en ASCII, comme il se doit. Aucun changement de comportement.
- Contrôle de provenance du binaire ARM64 dans `releases.sh`. C'est le seul artefact que le script ne compile pas lui-même : il vient d'une autre machine et se dépose à la main. Le contrôle d'architecture existant ne distinguait donc pas un binaire à jour d'un binaire oublié d'une release précédente, qui aurait été publié sous un numéro de version qui n'est pas le sien. Le SHA gravé dans sa bannière est désormais comparé à celui du commit ciblé, et la publication s'interrompt en cas d'écart. Ce contrôle interrompait en réalité toute publication, y compris avec un binaire valide : `grep -m1` ferme le tube dès le premier résultat, `strings` reçoit SIGPIPE et sort en 141, code dont le pipeline hérite sous `set -o pipefail` et qui fait abandonner `set -e` sans afficher de message. Corrigé lors de son premier tir réel.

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
- Respect de `RUST_LOG` via EnvFilter, et chargement de dotenv avant l'initialisation des logs. (#2, #9)
- Journalisation de la chaîne d'erreur complète. (#10)
- Découpage UTF-8 sûr dans les aperçus d'erreur. (#5)

### Divers
- Licence Ouverte 2.0 (Etalab). (#11)
- Filtre moins restrictif et build Nix (contribution externe). (#8)

[Non publié]: https://codeberg.org/jbousquie/llm-proxy/compare/v0.4.0...master
[0.4.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.4.0
[0.3.4]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.4
[0.3.3]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.3
[0.3.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.1
[0.3.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.0
