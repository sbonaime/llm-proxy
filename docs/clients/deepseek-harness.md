# DeepSeek Harness

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) (`dsh`)
parle OpenAI natif et vise `/v1/chat/completions`. Testé le 13 septembre 2026
en mode `headless` et dans l'interface web, avec `dsh` 0.1.5-rc.1 qui installe
l'adaptateur `dsh-llm-deepseek` en 0.1.5-rc.2 : réponse simple et boucle
d'outils (écriture de fichier, bash) passent.

## Prérequis : Node 24

Le paquet annonce `node >=20`, à tort. En 23.1, `dsh` sort sans rien afficher
(code 0), faute de `import.meta.main`. Démarré en contournant ce test, il
plante sur `zlib.createZstdCompress` et `module.stripTypeScriptTypes`.

```bash
nvm install 24 && nvm use 24
```

## Lancer avec le lanceur du dépôt

`dsh` ne lit pas `/v1/models` : il ne propose que les modèles déclarés. Le
lanceur [clients/deepseek-harness/](../../clients/deepseek-harness/) les lit à
chaque démarrage et écrit le patch lui-même :

```bash
node clients/deepseek-harness/dsh-albert.mjs          # interface web
node clients/deepseek-harness/dsh-albert.mjs --profile headless "tâche"
```

Les modèles Albert arrivent sur une route `Albert (llm-proxy)` à part, servie
par l'adaptateur `dsh-llm-pi-ai`. La route DeepSeek garde ses modèles, qui
demandent une vraie clé `DEEPSEEK_API_KEY`. Le lanceur écarte les modèles hors
conversation et ceux dont la fenêtre fait moins de 32 768 jetons :
`openweight-ocr` refuse d'ailleurs les appels d'outils (400).

## Configurer à la main

`~/.dsh/albert.yml`, à compléter d'une entrée par modèle voulu :

```yaml
- id: agent-default-model
  config:
    provider: deepseek-official
    model: deepseek-v4-flash
- id: llm-deepseek
  config:
    baseURL: http://127.0.0.1:8080/v1
    maxTokens: 32000
    defaultContextWindow: 131072
    models:
      - id: deepseek-v4-flash
        contextWindow: 131072
```

Ce fichier se passe à chaque lancement par `--patch`. Le chemin se lit depuis
le dossier courant : un chemin relatif absent arrête `dsh` en `ENOENT`. Pour
se passer de `--patch`, copier le contenu de `albert.yml` dans
`~/.dsh/cordis.patch.yml`, qui vaut pour tous les profils, `headless` comme
`web`. Pour un seul profil, le mettre à la place du `[]` de
`~/.dsh/profiles/<profil>/cordis.patch.yml`, que `dsh` crée au premier
lancement du profil.

`DEEPSEEK_API_KEY` est obligatoire, même factice. Si le proxy porte
`PROXY_API_KEY`, mettre ce jeton.

## Vérifier

```bash
DEEPSEEK_API_KEY=none npx @deepseek-ai/dsh --profile headless \
    --patch ~/.dsh/albert.yml "Réponds uniquement par le mot OK."
```

Interface web, sur http://127.0.0.1:3080 :
`npx @deepseek-ai/dsh web --patch ~/.dsh/albert.yml`.

## Remarques

### Modèle par défaut absent chez Albert

Sans patch, `dsh` demande `deepseek-flash` : `404 Model not found`.

### Plafond de sortie trop haut

`maxTokens` vaut 256 000 par défaut, au-delà des 131 072 jetons de
`deepseek-v4-flash`. Le proxy le ramène à `MAX_TOKENS_PLAFOND` (16 384 par
défaut), sans quoi Albert répondrait 400. Déclarer `contextWindow` dans
`models` ne le réduit pas, seul `maxTokens` le fait.

### Raisonnement ignoré

Le flux relayé porte `delta.reasoning`, mais `dsh` ne lit que
`delta.reasoning_content`. Le raisonnement ne s'affiche pas et ne repart pas au
tour suivant, ce qu'Albert n'exige pas.
