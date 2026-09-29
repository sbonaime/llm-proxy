# Goose

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

[Goose](https://github.com/aaif-goose/goose) parle OpenAI via
`/v1/chat/completions`, avec son fournisseur `OpenAI`.

Version en place au 29 septembre 2026 : 1.52.0.

## Configurer le fournisseur

`goose configure`, puis *Configure Providers* et *OpenAI* :

| Question | Réponse |
|---|---|
| `OPENAI_API_KEY` | n'importe quelle valeur, ou le jeton `PROXY_API_KEY` s'il est posé |
| *Would you like to configure advanced settings?* | oui |
| `OPENAI_BASE_URL` | `http://127.0.0.1:8080` |
| les autres champs | vides |
| modèle | `openweight-code` |

Goose annonce la clé comme optionnelle mais bloque sans elle.

`OPENAI_BASE_URL` marche avec ou sans `/v1`. Une fois posé, Goose ignore
`OPENAI_HOST` et `OPENAI_BASE_PATH`.

Résultat dans `~/.config/goose/config.yaml` :
```yaml
OPENAI_BASE_URL: http://127.0.0.1:8080
active_provider: openai
providers:
  openai:
    model: openweight-code
```

## Changer de modèle

Pour une session :
```bash
goose session --model deepseek-v4-flash-0731
```

Pour toutes les sessions : `model` sous `providers.openai`.

## À savoir

- Chaque tour envoie deux requêtes : la conversation et une courte d'environ
  450 jetons. Les deux comptent dans le plafond de requêtes par minute.
- Les appels d'outils passent : lecture de fichiers, `find`, `grep`, `wc`.
