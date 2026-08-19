# LLM Proxy

_Passerelle pour l'API Albert : correction des tool calls et traduction de protocoles_

llm-proxy est un proxy local HTTP modulaire écrit en Rust par Jérôme Bousquié [ut-capitole] et Olivier Booklage [ac-bordeaux] pour l'API Albert (Etalab). Il corrige les tool calls, répare les requêtes et traduit le format Anthropic pour le branchement d'applications et les agents CLI sur les modèles Albert.

> [!NOTE]
> Page de présentation du projet : <https://jbousquie.codeberg.page/llm-proxy/>
>
> La documentation complète est disponible au téléchargement : [docs/documentation.pdf](docs/documentation.pdf)

Le proxy expose six endpoints (points d'entrée), par défaut sur http://127.0.0.1:8080 :

| endpoint  | fonction  |
|---------|---------|
| `/v1/chat/completions` | **OpenAI**, pour les clients CLI compatibles OpenAI (Vibe, OpenCode, QwenCode...) |
| `/v1/responses` | **OpenAI**, API Responses, pour les clients qui ne parlent que ce protocole (DBeaver 26 et suivants) |
| `/v1/messages` | **Anthropic**, pour Claude Code (traduit automatiquement vers/depuis le format OpenAI) |
| `/v1/messages/count_tokens` | **Anthropic**, estimation du nombre de tokens d'une requête |
| `/v1/models` | **Découverte** des modèles Albert API disponibles |
| `/api/v1/models` | **Découverte**, forme native de LM Studio : fenêtres de contexte et capacité vision, pour les clients qui ne les lisent pas sur `/v1/models` (Crush) |

Pour les trois premiers, la correction des tool calls mal formés d'Albert s'applique de la même façon.

Trois endpoints **facultatifs** s'y ajoutent, servis si la variable `STATUS_ENABLED=true` :

| endpoint  | fonction  |
|---------|---------|
| `/` | **Page d'état** en HTML, rafraîchie toutes les cinq secondes ([aperçu](#page-détat)) |
| `/status` | **État du proxy** en JSON, ce que la page lit |
| `/chat` | **Bac à sable**, pour envoyer un message au proxy depuis le navigateur |

## Fonctionnement

Le cœur du proxy et sa correction des tool calls sont identiques pour le protocole `OpenAI` et le protocole `Anthropic`. Cependant, l'endpoint de traduction `/v1/messages` convertit la requête Anthropic vers le format OpenAI puis inversement pour la réponse.

```mermaid
%%{init: {"theme": "forest", "themeVariables": {
  "primaryColor": "#ffffff",
  "primaryTextColor": "#1a1a2e",
  "primaryBorderColor": "#0400f5",
  "lineColor": "#e07bdf",
  "textColor": "#1a1a2e",
  "clusterBkg": "#e1e1e1",
  "clusterBorder": "#5b5b5b",
  "edgeLabelBackground": "#ffffff",
  "fontSize": "14px"
}}}%%
flowchart TD
    cli["Client OpenAI<br/>Vibe, OpenCode, QwenCode, Hermes..."]
    web["Client Web OpenAI<br/>(CORS)"]
    claude["Client Anthropic<br/>Claude Code"]
    trad["Traducteur<br/>Anthropic &lt;-&gt; OpenAI"]
    coeur["Correcteur<br/>OpenAI API &lt;-&gt; Albert API"]
    pages["Supervision<br/>/status, /log, /chat"]

    subgraph proxy["LLM PROXY"]
        trad <--> coeur
    end

    subgraph clients["Clients"]
    cli <--> coeur
    web <--> coeur
    claude <--> trad
    end

    coeur <--> albert["Albert API (Etalab)<br/>modèles openweight"]
    coeur <-.-> pages
```

## Ce que le proxy corrige

**Des tool calls mal formés.** Albert renvoie parfois ses appels d'outils en XML ou en texte brut dans le champ `content`, au lieu du tableau `tool_calls` attendu. Le client les ignore alors purement et simplement : l'outil n'est jamais exécuté. Le proxy détecte ces formats, les parse et reconstruit une structure JSON conforme.

**Des requêtes refusées.** Albert valide plus strictement que la spécification OpenAI : un message `user` qui suit un résultat d'outil, des identifiants de tool call trop longs, un tableau `tools` vide. Autant de 400 sur des séquences que les clients agentiques produisent naturellement. Le proxy adapte chaque requête avant de la transmettre.

**Des erreurs aplaties.** Les 429 et les 5xx d'Albert sont relayés avec leur vrai statut HTTP et leur en-tête `Retry-After`, pour que le client applique son propre backoff. Le proxy les encaisse aussi lui-même, par défaut, et ne les relaie qu'une fois ses réessais épuisés (`RETRY_ENABLED=false` pour les remonter aussitôt).

Les réponses partent au fil de l'eau : texte et raisonnement en direct, appels d'outils retenus jusqu'à la fin, le pipeline de correction ayant besoin de la réponse complète.

Le détail de chaque correction, avec les formats reconnus et les cas mesurés, est dans la [documentation générale](docs/documentation.pdf) et les [notes techniques](docs/notes-techniques.md).

## Page d'état

Activée par `STATUS_ENABLED=true`, elle reprend la forme du journal du proxy, en version agrégée, et se rafraîchit toutes les cinq secondes. `PROXY_NOM` la titre, de quoi distinguer deux proxys ouverts côte à côte.

![Page d'état du proxy : huit cartes montrant la saturation du quota par minute, les appels aboutis par modèle puis par client, les corrections appliquées, la fidélité de la traduction, les refus 429, les requêtes par endpoint et les fenêtres de contexte connues](docs/images/page-etat.png)

Le même drapeau sert deux autres pages : un bac à sable sur `/chat`, le moyen le plus court de vérifier une installation depuis le navigateur, et le journal en direct sur `/log`, pour lire les dernières lignes du proxy là où le journal du service n'est pas consultable. Un bandeau commun aux trois pages passe de l'une à l'autre. Ces routes n'acceptent que l'interface locale. Voir [la configuration](docs/configuration.md#page-détat).

## Démarrage rapide

### Télécharger une archive

Archives Linux, Windows et ARM64 sur la page des [releases](https://codeberg.org/jbousquie/llm-proxy/releases). Chacune contient l'exécutable et la documentation PDF de la version.

### Compiler depuis les sources

Prérequis : Rust 1.70+ (`rustup` recommandé) et une clé API Albert (Etalab).

```bash
git clone https://codeberg.org/jbousquie/llm-proxy.git
cd llm-proxy
cargo build --release
```

### Configurer et lancer

Créez un fichier `.env` dans le répertoire du binaire (un `.env.example` est fourni) :

```bash
ALBERT_API_KEY=votre_clé_api_ici
```

Puis lancez le proxy (il écoute par défaut sur `http://127.0.0.1:8080`) :

```bash
llm-proxy        # binaire téléchargé
# ou, depuis les sources :
cargo run --release
```

### Tester

Configurez votre client CLI pour viser le proxy local (voir [Clients CLI](#clients-cli)), puis demandez par exemple à `openweight-code` :

> Écris le mot "toto" dans un fichier toto.txt à créer dans ce répertoire avec les tools

Le CLI devrait traiter correctement le tool call émis par le LLM. Voir aussi les [tests curl et unitaires](docs/tests.md).

## Clients CLI

Une page par client, avec sa configuration et ses pièges :

- [Claude Code](docs/clients/claude-code.md)
- [Codex CLI](docs/clients/codex.md)
- [Crush](docs/clients/crush.md)
- [DBeaver](docs/clients/dbeaver.md)
- [Hermes Agent](docs/clients/hermes-agent.md)
- [Mistral Vibe CLI](docs/clients/mistral-vibe.md)
- [OpenCode CLI](docs/clients/opencode.md)
- [QwenCode CLI](docs/clients/qwencode.md)

Les clients compatibles OpenAI déclarent eux-mêmes les modèles qu'ils exposent, et n'en verront qu'un seul par défaut. `curl -sS http://127.0.0.1:8080/v1/models` donne la liste à jour, alias courts et fenêtres de contexte comprises. Attention à déclarer côté client la même fenêtre que celle annoncée par Albert : trop grande, le client ne compacte pas l'historique à temps et Albert refuse la requête.

## Documentation

- [Documentation générale](docs/documentation.pdf) (PDF) : endpoints, fonctionnement, configuration, architecture, clients. Source LaTeX : `docs/documentation.tex`.
- [Fiche de sécurité](docs/securite.md) : surface d'attaque, modèle de menaces, RGPD.
- Le dépôt porte aussi des documents plus détaillés, que le PDF recense dans sa dernière section : configuration, notes techniques, tests, guides par client.

## Contribution

Les contributions sont les bienvenues. Voir [CONTRIBUTING.md](CONTRIBUTING.md) pour le workflow, la compilation, les tests et les conventions. Le projet suit une approche incrémentale testée à chaque étape ; `docs/PLAN.md` détaille l'architecture et les décisions techniques.

## Auteurs

- Jérôme Bousquié (ut-capitole)
- Olivier Booklage (ac-bordeaux)

## Licence

Ce projet est publié sous la **Licence Ouverte 2.0** (Etalab).

Le texte complet figure dans le fichier [LICENSE.md](LICENSE.md). La licence est également consultable sur le site d'Etalab : https://www.etalab.gouv.fr/licence-ouverte-open-licence/.

## Remerciements

- L'équipe du Socle interministériel d'intelligence artificielle générative (SIIAG) pour l'accès aux modèles open-weight et les échanges ayant permis de créer le programme (Rami El-Mnebhi, Tibo Pendino)
- La communauté Rust pour les excellentes librairies (Axum, Tokio, Reqwest)
- Pierre Gambarotto [CNRS] pour sa participation au développement
