# LLM Proxy

_Passerelle pour l'API Albert : correction des tool calls et traduction de protocoles_

llm-proxy est un proxy local HTTP modulaire écrit en Rust par Jérôme Bousquié [ut-capitole] et Olivier Booklage [ac-bordeaux] pour l'API Albert (Étalab). Il corrige les tool calls, répare les requêtes et traduit le format Anthropic pour le branchement d'applications CLI sur les modèles Albert.

> [!NOTE]
> Documentation complète est disponible au téléchargement : [docs/documentation.pdf](docs/documentation.pdf)

Le proxy expose quatre endpoints.

| endpoint  | fonction  |
|---------|---------|
| `/v1/chat/completions` | **OpenAI**, pour les clients CLI compatibles OpenAI (Vibe, OpenCode, QwenCode...) |
| `/v1/messages` | **Anthropic**, pour Claude Code (traduit automatiquement vers/depuis le format OpenAI) |
| `/v1/messages/count_tokens` | **Anthropic**, estimation du nombre de tokens d'une requête |
| `/v1/models` | **Découverte** des modèles Albert API disponibles |

Pour les deux premiers, la correction des tool calls mal formés d'Albert s'applique de la même façon.

## Fonctionnement

Le coeur du proxy et sa correction des tool calls est identique pour le protocole `OpenAI` et le protocole `Anthropic`. Cependant, l'endpoint de traduction `/v1/messages` convertit la requête Anthropic vers le format OpenAI puis inversement pour la réponse.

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
    cli["Client CLI OpenAI<br/>(Vibe/OpenCode/QwenCode/Hermes)"]
    claude["Client CLI Claude Code<br/>(format Anthropic)"]

    cli -- "&nbsp;POST /v1/chat/completions&nbsp;" --> coeur
    claude -- "&nbsp;POST /v1/messages&nbsp;" --> trad

    subgraph proxy["LLM PROXY"]
        trad["Traducteur<br/>Anthropic &lt;-&gt; OpenAI"]
        coeur["Coeur OpenAI<br/>Correction des tool calls"]
        trad --> coeur
    end

    coeur -- "&nbsp;POST /v1/chat/completions&nbsp;" --> albert["Albert API (Étalab)<br/>modèles openweight"]

    albert -. "&nbsp;réponse&nbsp;" .-> coeur
    coeur -. "&nbsp;réponse OpenAI&nbsp;" .-> cli
    coeur -. "&nbsp;réponse traduite&nbsp;" .-> trad
    trad -. "&nbsp;réponse Anthropic&nbsp;" .-> claude
```

## Le problème initial

L'API Albert d'Étalab (modèle `openweight-code`) se veut compatible OpenAI mais peut parfois renvoyer des tool calls dans un format XML non standard au lieu du JSON attendu :

**Réponse Albert (incorrecte) :**
```json
{
  "choices": [{
    "message": {
      "role": "assistant",
      "content": "<tool_call>\n<function=write_file>\n<parameter=filename>\ntoto.txt\n</parameter>\n<parameter=content>\ntoto\n</parameter>\n</function>\n</tool_call>",
      "tool_calls": []
    },
    "finish_reason": "stop"
  }]
}
```

**Format OpenAI attendu :**
```json
{
  "choices": [{
    "message": {
      "role": "assistant",
      "content": null,
      "tool_calls": [{
        "id": "call_xxx",
        "type": "function",
        "function": {
          "name": "write_file",
          "arguments": "{\"filename\":\"toto.txt\",\"content\":\"toto\"}"
        }
      }]
    },
    "finish_reason": "tool_calls"
  }]
}
```

Ce proxy corrige automatiquement ce problème, rendant les outils Albert compatibles avec la plupart des CLI OpenAI (compatibilité API /chat/completions).

## Le second problème : des requêtes refusées

Albert valide aussi les requêtes plus strictement que la spec OpenAI. Exemple : un message `user` qui suit directement un résultat d'outil (`role: "tool"`) est refusé, alors que les clients en mode agent produisent naturellement cette séquence dès que l'utilisateur envoie une nouvelle instruction après un tour d'outil :

```
400 Bad Request: Unexpected role 'user' after role 'tool'
```

Même chose pour les IDs de tool calls trop longs ou un champ `tool_calls` vide. Le proxy adapte donc chaque requête avant de la transmettre à Albert.

## Solution

Architecture modulaire en 3 couches :
1. **Serveur HTTP Axum** : Reçoit les requêtes des clients CLI
2. **Pipeline d'intercepteurs** : Transforme les réponses (pattern trait-based)
3. **Backends** (client HTTP `reqwest`) : Communiquent avec l'API Albert (par défaut) et, en passthrough, avec l'API Anthropic

Le proxy détecte le XML, le parse, génère des IDs uniques et reconstruit une structure JSON conforme. En général les clients demandent une réponse streamée (SSE), mais le proxy force `stream: false` pour obtenir une réponse complète du LLM, afin de modifier la réponse, avant de la convertir à nouveau en SSE : l'échange est streamé comme attendu entre le client et le proxy, mais en un seul chunk entre le proxy et LLM.

Dans l'autre sens, le proxy corrige le second problème en adaptant les requêtes : IDs de tool calls raccourcis, suppression des `tool_calls` vides, insertion d'un tour assistant entre un résultat d'outil et un message `user`. Détails dans les [notes techniques](docs/notes-techniques.md).

Enfin, les erreurs d'Albert (429 de rate-limit, 5xx) sont relayées au client avec leur vrai statut HTTP et l'en-tête `Retry-After`, plutôt qu'aplaties en 500 : le client peut ainsi appliquer son propre backoff.

## Démarrage rapide

### Télécharger un binaire

Binaires Linux, Windows et ARM64 sur la page des [releases](https://codeberg.org/jbousquie/llm-proxy/releases)

### Compiler depuis les sources

Prérequis : Rust 1.70+ (`rustup` recommandé) et une clé API Albert (Étalab).

```bash
git clone <votre-repo>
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

Configuration des CLI :

- [Claude Code](docs/clients/claude-code.md)
- [Codex CLI](docs/clients/codex.md)
- [Hermes Agent](docs/clients/hermes-agent.md)
- [Mistral Vibe CLI](docs/clients/mistral-vibe.md)
- [OpenCode CLI](docs/clients/opencode.md)
- [QwenCode CLI](docs/clients/qwencode.md)

### Modèles disponibles

Les clients compatibles OpenAI (Vibe, OpenCode, QwenCode...) déclarent eux-mêmes les modèles qu'ils exposent : par défaut, ils n'en verront qu'un seul. Pour pouvoir basculer entre les modèles Albert avec la commande `/model`, déclarez les **quatre modèles de conversation** sous leurs alias courts :

| Alias | Modèle Albert | Usage | `contextWindow` |
|---|---|---|---|
| `openweight-large` | gpt-oss-120b | raisonnement | 131072 |
| `openweight-medium` | Mistral-Small-3.2-24B | généraliste, multimodal | 128000 |
| `openweight-small` | Ministral-3-8B | léger et rapide | 262144 |
| `openweight-code` | Qwen3-Coder-30B | code | 262144 |

L'exemple OpenCode déclare les quatre ; adaptez de la même façon pour Vibe et QwenCode. Claude Code, lui, découvre ces modèles automatiquement (voir sa page).

**Important** : le `contextWindow` déclaré côté client doit correspondre à la fenêtre de contexte réelle du modèle chez Albert. S'il est déclaré trop grand, le client ne compacte pas l'historique à temps et Albert rejette la requête avec un 400 ("the model's context length is only N tokens"). Les valeurs du tableau correspondent au champ `max_context_length` d'Albert ; pour les revérifier (les modèles peuvent évoluer), interrogez directement l'endpoint `/models` de l'API Albert (le `/v1/models` du proxy n'expose pas ce champ ; remplacez les variables par vos valeurs) :

```bash
curl -sS "$ALBERT_API_URL/models" -H "Authorization: Bearer $ALBERT_API_KEY" \
  | python3 -c "import json,sys; [print(f'{(e.get(\"aliases\") or [e[\"id\"]])[0]:22} {e.get(\"max_context_length\")}') for e in json.load(sys.stdin)['data']]"
```

## Documentation

- [Documentation générale](docs/documentation.pdf) (PDF) : vue d'ensemble complète du proxy (endpoints, fonctionnement, architecture, clients). Source LaTeX : `docs/documentation.tex`.
- [Configuration du proxy](docs/configuration.md) : variables du fichier `.env` (host, port, retry...).
- [Tests](docs/tests.md) : tests curl, tests unitaires et d'intégration end-to-end.
- [Architecture](docs/architecture.md) : schéma des couches, composants clés et modularité du pipeline.
- [Notes techniques](docs/notes-techniques.md) : streaming SSE, correction de l'ordre des rôles, formats de tool calls XML supportés, exemples d'appel des endpoints, limitations connues.

## Contribution

Les contributions sont les bienvenues. Voir [CONTRIBUTING.md](CONTRIBUTING.md) pour le workflow, la compilation, les tests et les conventions. Le projet suit une approche incrémentale testée à chaque étape ; `docs/PLAN.md` détaille l'architecture et les décisions techniques.

## Auteurs

- Jérome Bousquié (ut-capitole)
- Olivier Booklage (ac-bordeaux)
 
## Licence

Ce projet est publié sous la **Licence Ouverte 2.0** (Etalab).

Le texte complet figure dans le fichier [LICENSE.md](LICENSE.md). La licence est également consultable sur le site d'Etalab : https://www.etalab.gouv.fr/licence-ouverte-open-licence/.

## Remerciements

- L'équipe du Socle interministériel d'Intelligence Artificielle Générative (SIIAG) pour l'accès aux modèles open-weight et les échanges ayant permis de créer le programme (Rami El-Mnebhi, Tibo Pendino)
- La communauté Rust pour les excellentes librairies (Axum, Tokio, Reqwest)
- Pierre Gambarotto [Cnrs] pour sa participation au développement
