# Hermes Agent

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Hermes Agent parle le format OpenAI (`/v1/chat/completions`), même si son fichier de config accepte un champ `type: "anthropic"` sur un provider `custom` : ce champ n'est pas utilisé pour choisir le protocole. Hermes détecte le mode d'appel à partir de l'URL du provider et comme le proxy n'a pas `anthropic` dans son hôte, il retombe sur `chat_completions`. Configurez donc ce client comme un client OpenAI classique.

Version en place au 27 septembre 2026 : v0.21.5.

Le gateway (Discord, serveur d'API...) suit `model.default` et non `model.main` : mettez-y le modèle voulu.

## Découverte automatique des modèles

Hermes sait interroger `/v1/models` d'un endpoint compatible OpenAI, à deux conditions : que le provider porte un nom à vous plutôt que la clé réservée `custom` et qu'aucune liste `models` ne le contredise. La liste écrite à la main prime toujours sur la découverte.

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

Le sélecteur `hermes model` montre alors une ligne `custom:llm-proxy` avec tous les modèles qu'Albert expose au moment de l'appel, `openweight-ocr` et `deepseek-v4-flash` compris, sans rien avoir à déclarer. `openweight-audio` y figure aussi, servi sans préfixe : c'est un modèle de transcription, le choisir pour converser ne donne rien.

Les identifiants arrivent sous la forme que sert `/v1/models`, nue par défaut. Sur un proxy réglé pour Claude Code, avec `ANTHROPIC_MODELES_PREFIXE=true`, ils portent le préfixe `anthropic-albert/`. Le proxy retire ce préfixe à la réception, donc `model.main` et `model.default` acceptent les deux formes.

Pour figer la liste au lieu de la découvrir, ajoutez un champ `models` sous le provider ou `discover_models: false`.

## Liste déclarée à la main

Si vous préférez ne montrer que certains modèles, déclarez-les sous leurs alias courts. La liste complète et les fenêtres de contexte sont dans la [documentation générale](../documentation.pdf).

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
