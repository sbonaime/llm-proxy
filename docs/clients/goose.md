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
| `OPENAI_API_KEY` | n'importe quelle valeur ou le jeton `PROXY_API_KEY` s'il est posé |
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
goose session --model openweight-large
```

Pour toutes les sessions : `model` sous `providers.openai`.

## Faire confirmer les écritures

Par défaut Goose agit sans demander. Avec `openweight-code`, alors
Qwen3-Coder, c'était risqué : le modèle appelait un outil `read` que Goose
n'a pas, recevait `Tool 'read' was not advertised` et pouvait alors récrire
le fichier avec `write` au lieu de le lire. Vu le 9 octobre 2026 : un
`README.md` remplacé par un texte inventé. Pas encore testé avec DeepSeek.

Pour que Goose demande avant d'écrire, dans `~/.config/goose/config.yaml` :

```yaml
GOOSE_MODE: approve
```

Mesuré avec `approve` et `smart_approve` : `write` attend une confirmation. La
variable d'environnement `GOOSE_MODE` fait de même pour une session. Sous ces
modes, `goose run` s'arrête sur le premier outil à confirmer, faute de
terminal pour répondre.

## À savoir

- Chaque tour envoie deux requêtes : la conversation et une courte d'environ
  450 jetons. Les deux comptent dans le plafond de requêtes par minute.
- Les appels d'outils passent : lecture de fichiers, `find`, `grep`, `wc`.
