# Journal des modifications

Toutes les modifications notables de ce projet sont documentées dans ce fichier.

Le format s'inspire de [Keep a Changelog](https://keepachangelog.com/fr/1.0.0/),
et ce projet suit le [versionnage sémantique](https://semver.org/lang/fr/).

## [Non publié]

### Divers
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
- Icônes 🔧 et ✅ ajoutées aux logs de correction de tool call, pour repérer d'un coup d'oeil les requêtes assainies. (#19)

### Corrigé
- Les messages système insérés par Claude Code au milieu d'une conversation (`<system-reminder>`) sont désormais fusionnés dans le message voisin avant l'envoi à Albert, qui rejetait la requête (400) quand le rôle `system` apparaissait ailleurs qu'en tête.
- Le endpoint `/v1/chat/completions` retire désormais le préfixe d'alias `anthropic-albert/` avant d'appeler Albert, comme le fait déjà `/v1/messages`. Un client OpenAI qui réutilise l'id renvoyé par `/v1/models` (Hermes Agent, par exemple) échouait auparavant avec une erreur 404 "Model not found".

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

[Non publié]: https://codeberg.org/jbousquie/llm-proxy/compare/v0.3.3...master
[0.3.3]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.3
[0.3.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.1
[0.3.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.0
