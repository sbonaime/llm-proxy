# Hermes Agent

Hermes Agent parle le format OpenAI (`/v1/chat/completions`), même si son fichier de config accepte un champ `type: "anthropic"` sur un provider `custom` : ce champ n'est pas utilisé pour choisir le protocole. Hermes détecte le mode d'appel à partir de l'URL du provider, et comme le proxy n'a pas `anthropic` dans son hôte, il retombe sur `chat_completions`. Configurez donc ce client comme un client OpenAI classique.

Déclarez les [modèles Albert disponibles](../../README.md#modèles-disponibles) qui vous servent, sous leurs alias courts, pour pouvoir basculer entre eux. L'exemple ci-dessous en déclare quatre ; la liste complète et les fenêtres de contexte sont dans le README, ce client ne sachant pas les découvrir seul.

Dans le fichier `~/.hermes/config.yaml` :
```yaml
model:
  main: "openweight-large"
  default: "openweight-small"
  provider: custom

providers:
  custom:
    base_url: "http://127.0.0.1:8080/v1"
    api_key: "none"  # ignoré par le proxy, mais une valeur doit être présente
    models:
      - "openweight-large"
      - "openweight-medium"
      - "openweight-small"
      - "openweight-code"
```

Le champ `models` est nécessaire : sans lui, Hermes affiche le provider avec `(0)` modèle dans le sélecteur.

Puis choisissez le modèle voulu avec `hermes model`, ou changez directement `model.main` ou `model.default` dans le fichier.

> [!NOTE]
> Le sélecteur `/v1/models` du proxy expose les modèles sous la forme aliasée `anthropic-albert/<alias>` (pensée pour la découverte Claude Code). Hermes n'utilise pas cette découverte automatique pour un provider `custom` : c'est pourquoi les alias courts (`openweight-*`, sans préfixe) sont déclarés directement dans `models` ci-dessus. Le proxy accepte les deux formes (avec ou sans préfixe) sur `/v1/chat/completions`.
