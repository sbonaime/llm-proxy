# jcode

[jcode](https://jcode.sh) parle OpenAI natif : il vise `/v1/chat/completions`,
sans passer par la traduction Anthropic. Testé en v0.80.0.

## Déclarer le provider, en découverte automatique

Dans `~/.config/jcode/openai-compatible.env` :

```bash
JCODE_OPENAI_COMPAT_API_BASE=http://127.0.0.1:8080/v1
OPENAI_COMPAT_API_KEY=none
JCODE_OPENAI_COMPAT_DEFAULT_MODEL=anthropic-albert/openweight-code
```

Le fichier contient une clé, mettez-le en `chmod 600`.

Puis dans `~/.jcode/config.toml` :

```toml
[provider]
default_provider = "openai-compatible"
default_model = "anthropic-albert/openweight-code"
```

Aucun modèle à déclarer : jcode lit la liste sur `/v1/models` et y récupère
aussi les fenêtres de contexte. Il décode le `max_context_length` que le proxy
relaie, contrairement à Crush. Le résultat est mis en cache dans
`~/.jcode/cache/openai-compatible_models.json`.

Les identifiants portent le préfixe `anthropic-albert/` que sert `/v1/models`
pour le sélecteur de Claude Code. Le proxy le retire à la réception, ils
fonctionnent donc tels quels.

La clé reste factice, le proxy détient la vraie. Si le proxy porte
`PROXY_API_KEY`, mettre ce jeton. Une valeur doit néanmoins être
présente : `jcode provider add --no-api-key` produit un profil que
`provider-doctor` refuse ensuite avec un "no API key found".

## Le préfixe JCODE_ sur la variable de base URL

`OPENAI_COMPAT_API_BASE` existe dans le binaire mais n'est pas lue. jcode part
alors sur `https://api.openai.com/v1` et vous rend un 401 d'OpenAI, en citant
votre clé factice. La variable qui fonctionne est
`JCODE_OPENAI_COMPAT_API_BASE`.

## Ne pas passer par un profil nommé

`jcode provider add mon-proxy --base-url ...` crée un bloc
`[providers.mon-proxy]` dans `config.toml`. Ce chemin fonctionne pour les
appels, mais il est statique : la liste des modèles vient uniquement des blocs
`[[providers.mon-proxy.models]]` écrits à la main, avec leur `context_window`.
Le proxy n'est jamais interrogé, même sans aucun modèle déclaré.

Le provider générique `openai-compatible` est le seul à découvrir.

## Renseigner le modèle par défaut dans le fichier .env

Sans `JCODE_OPENAI_COMPAT_DEFAULT_MODEL`, jcode retombe sur
`anthropic/claude-sonnet-4`, un défaut codé en dur et l'ajoute en tête de la
liste des modèles. Ce modèle n'existe pas sur le proxy, le sélectionner échoue.

Le `default_model` de `config.toml` ne suffit pas : il ne s'applique que
lorsque le provider est résolu automatiquement, pas sur un
`-p openai-compatible` explicite.

## Deux surprises dans la liste des modèles

`openweight-ocr` est bien découvert et présent dans le cache, mais absent de la
liste affichée. Ses 16 384 jetons de contexte passent probablement sous un
seuil minimal. Non vérifié.

`openweight-audio` est dans le même cas et pour la même raison probable : il
n'annonce aucune fenêtre de contexte. C'est un modèle de transcription, son
absence de la liste ne gêne pas.

`jcode model list` sans `-p` liste les modèles Claude, alors que `jcode run`
sans `-p` passe bien par le proxy. Utilisez `jcode -p openai-compatible model
list`.

## auth-test ne sait pas tester ce provider

`jcode auth-test` et `jcode provider-doctor` interrogent un endpoint qui n'est
pas le vôtre et rendent un 401. Vérifié en pointant un profil sur un port
fermé : même erreur, la requête ne part pas à l'adresse déclarée. Ignorez ces
deux commandes ici et testez avec un vrai appel.

## Vérifier

```bash
jcode provider current
jcode run "dis OK"
```

`provider current` doit afficher `OpenAI-compatible` et le modèle attendu.

La page d'état du proxy nomme ensuite ce client `jcode/0.1.0` dans sa carte
`clients`, à côté des autres agents. Zéro correction relevée sur les appels
observés.
