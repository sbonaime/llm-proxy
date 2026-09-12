# Codex CLI

> [!WARNING]
> **Codex CLI ne fonctionne pas avec le proxy**, mais peut être ajouté si des utilisateurs le demandent (lourd). Testé avec codex-cli 0.153.4 le 5 septembre 2026.

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

## La configuration

Dans `~/.codex/config.toml` :

```toml
model = "openweight-large"
model_provider = "llm-proxy"

[model_providers.llm-proxy]
name = "llm-proxy"
base_url = "http://127.0.0.1:8080/v1"
wire_api = "responses"
requires_openai_auth = false
```

`wire_api = "responses"` est la seule valeur possible. `wire_api = "chat"` a
été supprimé en 0.92.0 et Codex refuse maintenant de démarrer avec, sans même
tenter l'appel. Passer par `/chat/completions` n'est donc pas une porte de
sortie.

`requires_openai_auth = false` évite l'écran de connexion, le proxy portant
déjà la clé Albert.

## Premier obstacle, levé : les outils intégrés

Chaque requête part avec neuf outils, dont deux qui ne sont pas des fonctions :

```
0 function   exec_command
1 function   write_stdin
2 function   request_user_input
3 function   view_image
4 namespace  multi_agent_v1
5 function   get_goal
6 function   create_goal
7 function   update_goal
8 web_search (pas de nom)
```

`web_search` est exécuté chez OpenAI et se déclare par son seul `type`, sans
nom. Le proxy exigeait un `name` sur chaque outil et rejetait donc le corps
entier, avec `HTTP 422 : tools[8]: missing field name`.

Aucune clé de configuration ne permet de le retirer côté client : en 0.153.4,
`tools.web_search=false`, `tools.web_search_request=false` et
`features.web_search_request=false` laissent l'outil dans la charge utile,
tandis que `web_search=false` est une clé inconnue qui empêche Codex de
démarrer.

Le proxy écarte maintenant ces outils, comme il le fait déjà pour les outils
serveur d'Anthropic. La requête atteint Albert, qui répond.

## Second obstacle : le flux incomplet

Codex envoie `stream: true` et attend le cycle de vie complet d'un item. Le
proxy n'émet que trois types d'événement :

```
response.created            1
response.output_text.delta  84
response.completed          1
```

Il manque `response.output_item.added`, qui ouvre l'item de message avant les
deltas de texte. Codex refuse donc le texte reçu :

```
ERROR codex_core::util: OutputTextDelta without active item
```

L'appel aboutit, les jetons sont bien consommés côté Albert, mais rien ne
s'affiche. DBeaver se contente du jeu minimal, Codex non.

À servir pour aller plus loin : `response.output_item.added`,
`response.content_part.added`, `response.output_text.done`,
`response.content_part.done` et `response.output_item.done` sur les messages,
ce dernier n'étant aujourd'hui émis que sur les appels d'outils
(`src/flux/responses/mod.rs:100`).

Le piège est dans l'ordre des index. `items_sortie` place les `function_call`
avant le message, pour DBeaver qui ne lit que le premier élément. En flux, le
message s'ouvre à l'index 0 avant qu'on connaisse les appels d'outils : les
index du flux et ceux de `response.completed` divergeraient. Trancher demande
un DBeaver sous la main.

## Reproduire

```bash
codex exec --skip-git-repo-check "Réponds uniquement par le mot OK."
```

Pour lire les événements que le proxy émet :

```bash
curl -s -N -X POST http://127.0.0.1:8080/v1/responses \
    -H 'Content-Type: application/json' \
    -d '{"model":"openweight-small","input":"Dis OK.","stream":true}' \
    | grep "^event:" | sort | uniq -c
```

Pour lire le corps que Codex émet, le pointer vers un serveur qui le consigne :

```bash
codex exec --skip-git-repo-check \
    -c 'model_providers.llm-proxy.base_url="http://127.0.0.1:8099/v1"' "ok"
```
