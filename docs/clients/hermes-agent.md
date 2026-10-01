# Hermes Agent

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Hermes Agent parle le format OpenAI (`/v1/chat/completions`). Son fichier de configuration accepte un champ `type: "anthropic"` sur un provider `custom`, mais Hermes ne s'en sert pas pour choisir le protocole : il le déduit de l'URL du provider et retombe sur `chat_completions`, faute de `anthropic` dans l'hôte du proxy. Configurez donc ce client comme un client OpenAI classique.

Version en place au 27 septembre 2026 : v0.21.5.

Le gateway (Discord, serveur d'API...) suit `model.default` et non `model.main` : mettez-y le modèle voulu.

## Découverte automatique des modèles

Hermes interroge `/v1/models` d'une API compatible OpenAI à deux conditions : le provider porte un nom à vous plutôt que la clé réservée `custom` et aucune liste `models` écrite à la main ne prend le pas sur la découverte.

Dans le fichier `~/.hermes/config.yaml` :
```yaml
model:
  main: "openweight-large"
  default: "openweight-large"
  provider: llm-proxy
  # Répétés ici et pas seulement sous providers : la découverte lit
  # l'adresse dans cette section.
  base_url: "http://127.0.0.1:8080/v1"
  api_key: "none"  # ignoré par le proxy, mais une valeur doit être présente

providers:
  llm-proxy:
    base_url: "http://127.0.0.1:8080/v1"
    api_key: "none"
```

Le sélecteur `hermes model` montre alors une ligne `custom:llm-proxy` avec tous les modèles qu'Albert expose au moment de l'appel, `openweight-ocr` et `deepseek-v4-flash` compris. `openweight-audio` y figure aussi, servi sans préfixe : c'est un modèle de transcription, le choisir pour converser ne donne rien.

Les identifiants arrivent sous la forme que sert `/v1/models`, nue par défaut. Sur un proxy réglé pour Claude Code, avec `ANTHROPIC_MODELES_PREFIXE=true`, ils portent le préfixe `anthropic-albert/`. Le proxy retire ce préfixe à la réception, donc `model.main` et `model.default` acceptent les deux formes.

Pour figer la liste au lieu de la découvrir, ajoutez un champ `models` sous le provider ou `discover_models: false`.

## Liste déclarée à la main

Pour ne montrer que certains modèles, déclarez-les sous leurs alias courts. La liste complète et les fenêtres de contexte sont dans la [documentation générale](../documentation.pdf).

```yaml
model:
  main: "openweight-large"
  default: "openweight-large"
  provider: custom

providers:
  custom:
    base_url: "http://127.0.0.1:8080/v1"
    api_key: "none"
    models:
      - "openweight-large"
      - "openweight-medium"
      - "openweight-small"
      - "openweight-code"
```

Sous la clé réservée `custom`, le champ `models` est nécessaire : sans lui, `hermes model` affiche le provider avec `(0)` modèle. Le sélecteur en cours de conversation, lui, retombe sur la découverte quand la liste est vide, à condition que `model.base_url` soit renseigné.

Puis choisissez le modèle voulu avec `hermes model` ou changez directement `model.main` ou `model.default` dans le fichier.
