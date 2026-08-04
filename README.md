# LLM Proxy

_Passerelle pour l'API Albert : correction des tool calls et traduction de protocoles_

llm-proxy est un proxy local HTTP modulaire écrit en Rust par Jérôme Bousquié [ut-capitole] et Olivier Booklage [ac-bordeaux] pour l'API Albert (Etalab). Il corrige les tool calls, répare les requêtes et traduit le format Anthropic pour le branchement d'applications CLI sur les modèles Albert.

> [!NOTE]
> Page de présentation du projet : <https://jbousquie.codeberg.page/llm-proxy/>
>
> La documentation complète est disponible au téléchargement : [docs/documentation.pdf](docs/documentation.pdf)

Le proxy expose quatre endpoints (points d'entrée), par défaut sur http://127.0.0.1:8080 :

| endpoint  | fonction  |
|---------|---------|
| `/v1/chat/completions` | **OpenAI**, pour les clients CLI compatibles OpenAI (Vibe, OpenCode, QwenCode...) |
| `/v1/messages` | **Anthropic**, pour Claude Code (traduit automatiquement vers/depuis le format OpenAI) |
| `/v1/messages/count_tokens` | **Anthropic**, estimation du nombre de tokens d'une requête |
| `/v1/models` | **Découverte** des modèles Albert API disponibles |

Pour les deux premiers, la correction des tool calls mal formés d'Albert s'applique de la même façon.

Trois endpoints **facultatifs** s'y ajoutent, servis seulement si `STATUS_ENABLED=true` :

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
    cli["Client CLI OpenAI<br/>Vibe, OpenCode, QwenCode, Hermes..."]
    web["Client Web OpenAI<br/>(CORS)"]
    claude["Client Claude Code<br/>format Anthropic"]
    trad["Traducteur<br/>Anthropic &lt;-&gt; OpenAI"]
    coeur["Correcteur<br/>OpenAI API &lt;-&gt; Albert API"]
    pages["Pages locales<br/>/status, /chat"]

    subgraph proxy["LLM PROXY"]
        trad <--> coeur
    end

    subgraph clients["Clients"]
    cli <--> coeur
    web <--> coeur
    claude <--> trad
    end

    coeur <--> albert["Albert API (Etalab)<br/>modèles open-weight"]
    coeur --> pages
```

## Le problème initial

L'API Albert d'Etalab (modèle `openweight-code`) peut parfois renvoyer des tool calls dans un format XML non standard au lieu du JSON attendu :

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

Albert valide aussi les requêtes plus strictement que la spécification OpenAI. Exemple : un message `user` qui suit directement un résultat d'outil (`role: "tool"`) est refusé, alors que les clients en mode agent produisent naturellement cette séquence dès que l'utilisateur envoie une nouvelle instruction après un tour d'outil :

```
400 Bad Request: Unexpected role 'user' after role 'tool'
```

Même chose pour les identifiants de tool calls trop longs ou un champ `tool_calls` vide. Le proxy adapte donc chaque requête avant de la transmettre à Albert.

## Solution

Architecture modulaire en trois couches :
1. **Serveur HTTP Axum** : Reçoit les requêtes des clients CLI
2. **Pipeline d'intercepteurs** : Transforme les réponses (patron à base de traits)
3. **Backends** (client HTTP `reqwest`) : Communiquent avec l'API Albert (par défaut) et, en passthrough, avec l'API Anthropic

Le proxy détecte le XML, le parse, génère des identifiants uniques et reconstruit une structure JSON conforme. Les clients demandent en général une réponse streamée (SSE), et le proxy la relaie au fil de l'eau : texte et raisonnement partent en direct, les appels d'outils sont retenus jusqu'à la fin, le pipeline de correction ayant besoin de la réponse complète. `STREAM_ENABLED=false` rétablit l'ancien chemin, réponse entière puis conversion en SSE.

Dans l'autre sens, le proxy corrige le second problème en adaptant les requêtes : identifiants de tool calls raccourcis, suppression des `tool_calls` vides, insertion d'un tour assistant entre un résultat d'outil et un message `user`. Détails dans les [notes techniques](docs/notes-techniques.md).

Enfin, les erreurs d'Albert (429 de rate-limit, 5xx) sont relayées au client avec leur vrai statut HTTP et l'en-tête `Retry-After`, plutôt qu'aplaties en 500 : le client peut ainsi appliquer son propre backoff. Quand le proxy a épuisé ses propres tentatives, il ajoute `x-should-retry: false` pour que le client ne relance pas une seconde boucle de reprise par-dessus la sienne.

### Page d'état

Le proxy peut servir une page d'état locale, activée par `STATUS_ENABLED=true` dans le `.env`. Elle reprend la forme de son journal, en version agrégée, et se rafraîchit toutes les cinq secondes.

![Page d'état du proxy : sept cartes montrant la saturation du quota par minute, la consommation par modèle, les corrections appliquées, la fidélité de la traduction, les refus 429, les requêtes par endpoint et les fenêtres de contexte connues](docs/images/page-etat.png)

Deux protections : ces routes n'acceptent que l'interface locale, et elles sont tenues à l'écart du CORS permissif du proxy, sans quoi une page ouverte dans votre navigateur pourrait les lire. La page est en lecture seule. Voir [la configuration](docs/configuration.md#page-détat).

### Bac à sable

Le même drapeau sert une page de conversation sur `/chat`. Elle liste les modèles que le proxy expose, envoie votre message à `/v1/chat/completions` et affiche la réponse telle qu'elle sort du pipeline de correction. C'est le moyen le plus court de vérifier une installation : rien à écrire en JSON, aucune clé à manipuler dans le navigateur puisque le proxy détient la sienne.

## Démarrage rapide

### Télécharger une archive

Archives Linux, Windows et ARM64 sur la page des [releases](https://codeberg.org/jbousquie/llm-proxy/releases). Chacune contient l'exécutable et la documentation PDF de la version.

### Compiler depuis les sources

Prérequis : Rust 1.70+ (`rustup` recommandé) et une clé API Albert (Etalab).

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

Les clients compatibles OpenAI (Vibe, OpenCode, QwenCode...) déclarent eux-mêmes les modèles qu'ils exposent : par défaut, ils n'en verront qu'un seul. Pour pouvoir basculer avec la commande `/model`, déclarez les modèles de conversation sous leurs alias courts. Les fenêtres ci-dessous sont celles qu'Albert annonce, relevées le 30 juillet 2026 :

| Alias | Modèle Albert | Usage | Fenêtre de contexte |
|---|---|---|---|
| `openweight-large` | gpt-oss-120b | raisonnement | 131072 |
| `openweight-medium` | Mistral-Small-3.2-24B | généraliste, multimodal | 128000 |
| `openweight-small` | Ministral-3-8B | léger et rapide | 262144 |
| `openweight-code` | Qwen3-Coder-30B | code | 262144 |
| `openweight-code-2` | DeepSeek-V4-Flash | code, raisonnement | 393216 |
| `openweight-ocr` | LightOnOCR-2-1B | OCR multimodal | 16384 |

Cette liste bouge : Albert ajoute et retire des modèles, et `openweight-code-2` reste en expérimentation jusqu'au 1er octobre 2026. Plutôt que de la recopier, deux clients la découvrent d'eux-mêmes par `GET /v1/models` : Claude Code nativement (voir sa page), et OpenCode avec le plugin `opencode/albert-modeles.js` fourni ici. Pour Vibe et QwenCode, la déclaration reste manuelle.

**Important** : la fenêtre de contexte déclarée côté client, dont le nom de clé varie d'un client à l'autre, doit correspondre à celle du modèle chez Albert. S'il est déclaré trop grand, le client ne compacte pas l'historique à temps et Albert rejette la requête avec un 400 ("the model's context length is only N tokens"). Les valeurs du tableau correspondent au champ `max_context_length` d'Albert ; le `/v1/models` du proxy le relaie, donc `curl -sS http://127.0.0.1:8080/v1/models` suffit à les revérifier. Pour interroger Albert directement (remplacez les variables par vos valeurs) :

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

- Jérôme Bousquié (ut-capitole)
- Olivier Booklage (ac-bordeaux)

## Licence

Ce projet est publié sous la **Licence Ouverte 2.0** (Etalab).

Le texte complet figure dans le fichier [LICENSE.md](LICENSE.md). La licence est également consultable sur le site d'Etalab : https://www.etalab.gouv.fr/licence-ouverte-open-licence/.

## Remerciements

- L'équipe du Socle interministériel d'intelligence artificielle générative (SIIAG) pour l'accès aux modèles open-weight et les échanges ayant permis de créer le programme (Rami El-Mnebhi, Tibo Pendino)
- La communauté Rust pour les excellentes librairies (Axum, Tokio, Reqwest)
- Pierre Gambarotto [CNRS] pour sa participation au développement
