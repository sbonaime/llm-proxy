# jcode

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

[jcode](https://jcode.sh) parle OpenAI natif : il vise `/v1/chat/completions`,
sans passer par la traduction Anthropic. Testé en v0.80.0.

## Configurer

Dans `~/.config/jcode/openai-compatible.env`, en `chmod 600` puisqu'il contient
une clé :

```bash
JCODE_OPENAI_COMPAT_API_BASE=http://127.0.0.1:8080/v1
OPENAI_COMPAT_API_KEY=none
JCODE_OPENAI_COMPAT_DEFAULT_MODEL=openweight-code
```

Puis dans `~/.jcode/config.toml` :

```toml
[provider]
default_provider = "openai-compatible"
default_model = "openweight-code"
```

Aucun modèle à déclarer : jcode lit la liste sur `/v1/models` et décode le
`max_context_length` que le proxy relaie, contrairement à Crush. Le résultat
est mis en cache dans `~/.jcode/cache/openai-compatible_models.json`. Les
identifiants sont nus par défaut. Avec `ANTHROPIC_MODELES_PREFIXE=true`, ils
portent le préfixe `anthropic-albert/` que le proxy retire à la réception :
les deux formes fonctionnent.

La clé reste factice, le proxy détient la vraie. Si le proxy porte
`PROXY_API_KEY`, mettre ce jeton.

## Vérifier

```bash
jcode run "dis OK"
```

La page d'état du proxy nomme ensuite ce client `jcode/0.1.0` dans sa carte
`clients`, à côté des autres agents. Zéro correction relevée sur les appels
observés.

## Remarques

### Le préfixe JCODE_ sur la variable de base URL

`OPENAI_COMPAT_API_BASE` existe dans le binaire mais n'est pas lue. jcode part
alors sur `https://api.openai.com/v1` et vous rend un 401 d'OpenAI, en citant
votre clé factice. La variable qui fonctionne est
`JCODE_OPENAI_COMPAT_API_BASE`.

### Ne pas passer par un profil nommé

`jcode provider add mon-proxy --base-url ...` crée un bloc
`[providers.mon-proxy]` dans `config.toml`. Ce chemin fonctionne pour les
appels, mais il est statique : la liste des modèles vient uniquement des blocs
`[[providers.mon-proxy.models]]` écrits à la main, avec leur `context_window`.
Le proxy n'est jamais interrogé, même sans aucun modèle déclaré. Le provider
générique `openai-compatible` est le seul à découvrir.

`--no-api-key` produit de plus un profil que `provider-doctor` refuse ensuite
avec un "no API key found".

### Le modèle par défaut se renseigne dans le fichier .env

Sans `JCODE_OPENAI_COMPAT_DEFAULT_MODEL`, jcode retombe sur
`anthropic/claude-sonnet-4`, un défaut codé en dur qu'il ajoute en tête de la
liste des modèles. Ce modèle n'existe pas sur le proxy, le sélectionner échoue.

Le `default_model` de `config.toml` ne suffit pas : il ne s'applique que
lorsque le provider est résolu automatiquement, pas sur un
`-p openai-compatible` explicite.

### Deux modèles absents de la liste affichée

`openweight-ocr` est bien découvert et présent dans le cache, mais absent de la
liste affichée. Ses 16 384 jetons de contexte passent probablement sous un
seuil minimal. Non vérifié.

`openweight-audio` est dans le même cas et pour la même raison probable : il
n'annonce aucune fenêtre de contexte. C'est un modèle de transcription, son
absence de la liste ne gêne pas.

### Lister les modèles demande -p

`jcode model list` sans `-p` liste les modèles Claude, alors que `jcode run`
sans `-p` passe bien par le proxy. Utilisez `jcode -p openai-compatible model
list`.

### Les commandes de diagnostic ne connaissent pas ce provider

`jcode auth-test` et `jcode provider-doctor` interrogent un endpoint qui n'est
pas le vôtre et rendent un 401. Vérifié en pointant un profil sur un port
fermé : même erreur, la requête ne part pas à l'adresse déclarée.

`jcode provider current` ne voit pas le provider configuré par le fichier
`.env` : il affiche autre chose que `OpenAI-compatible` et propose d'ajouter un
profil déjà déclaré. Ces trois commandes ne disent rien de l'installation, que
seul un vrai appel valide.
