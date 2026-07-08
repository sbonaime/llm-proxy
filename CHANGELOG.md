# Journal des modifications

Toutes les modifications notables de ce projet sont documentées dans ce fichier.

Le format s'inspire de [Keep a Changelog](https://keepachangelog.com/fr/1.0.0/),
et ce projet suit le [versionnage sémantique](https://semver.org/lang/fr/).

## [Non publié]

## [0.3.1] - 2026-07-08

### Corrigé
- Erreur 400 « Unexpected role 'user' after role 'tool' » d'Albert quand un message `user` suit directement un résultat d'outil : le proxy insère un tour assistant minimal à cette frontière. Débloque les clients en mode agent (OpenCode, Claude Code via `/v1/messages`) après un tour d'outil. (#17)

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

[Non publié]: https://codeberg.org/jbousquie/llm-proxy/compare/v0.3.1...master
[0.3.1]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.1
[0.3.0]: https://codeberg.org/jbousquie/llm-proxy/releases/tag/v0.3.0
