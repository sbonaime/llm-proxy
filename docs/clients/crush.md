# Crush

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

[Crush](https://github.com/charmbracelet/crush) parle OpenAI natif : il vise
`/v1/chat/completions`, sans passer par la traduction Anthropic.

Version en place au 27 août 2026 : v0.91.2.

## Déclarer le provider, en découverte automatique

Dans `~/.config/crush/crushrc` :

```bash
provider add albert \
    --name "Albert (llm-proxy)" \
    --type lmstudio \
    --base-url "http://127.0.0.1:8080/v1" \
    --api-key "none"

model small albert/openweight-small
```

Aucun modèle à déclarer : Crush lit la liste sur `/v1/models` et va chercher
les fenêtres de contexte et la capacité vision sur `/api/v1/models`, une
route que le proxy sert dans la forme native de LM Studio pour ce client.
Les modèles s'y choisissent sous leur alias : `albert/openweight-code`, pas
`albert/deepseek-v4-flash`.

Le type `lmstudio` ne pilote que la découverte : pour les appels, Crush traite
ces providers comme de l'openai-compat.

Les identifiants sont ceux que sert `/v1/models`, nus par défaut. Sur un proxy
réglé pour Claude Code, avec `ANTHROPIC_MODELES_PREFIXE=true`, ils portent le
préfixe `anthropic-albert/` : le proxy le retire à la réception, les deux
formes fonctionnent donc.

La clé reste factice, le proxy détient la vraie, mais une valeur doit être
présente. Si le proxy porte `PROXY_API_KEY`, mettez ce jeton.

`crush.json` fonctionne aussi mais Crush le déprécie au profit de `crushrc`.

## Déclarer les modèles à la main

```bash
provider add albert --name "Albert (llm-proxy)" --type openai-compat \
    --base-url "http://127.0.0.1:8080/v1" --api-key "none"

model add albert/openweight-code --name "Albert Code" \
    --context-window 108000 --default-max-tokens 32768

model add albert/openweight-small --name "Albert Small" \
    --context-window 262144 --default-max-tokens 8192

model large albert/openweight-code
model small albert/openweight-small
```

Les fenêtres viennent de la [documentation générale](../documentation.pdf) ou de
`curl -sS http://127.0.0.1:8080/v1/models`. Toute erreur ou tout oubli se paie,
voir la section suivante.

Albert déclare 131 072 jetons pour `openweight-code` (relevé le 4 décembre
2026) et compte la sortie demandée dans cette fenêtre. Le proxy ramène
`max_tokens` à 16 384 : il reste environ 114 700 jetons pour le contexte, d'où
108 000 avec une marge.

## Déclarer la fenêtre de contexte, sans quoi Crush ne compacte plus

Crush découvre les modèles d'un provider `openai-compat` en lisant
`/v1/models`, mais n'y décode que `id`, `object`, `created` et `owned_by` : il
ignore le `max_context_length` que le proxy relaie. Le modèle arrive donc avec
une fenêtre nulle et Crush en tire cette conséquence :

```go
// internal/agent/agent.go
// If context window is unknown (0), skip auto-summarize
// to avoid immediately truncating custom/local models.
if cw == 0 { return false }
```

Sans compactage automatique, la session grossit jusqu'au refus d'Albert.
C'est la raison d'être de `/api/v1/models` : la découverte simple, en
`--type openai-compat --discover-models true`, liste bien les modèles mais les
laisse tous à zéro. Le type `lmstudio` va chercher la fenêtre et la
déclaration manuelle la fixe : seule la découverte simple est à éviter.

## Déclarer aussi le modèle small

Sans `model small`, Crush réutilise le gros modèle pour les titres de session et
les résumés, ces appels qu'on ne voit jamais passer. Sur un provider
personnalisé comme celui-ci, il n'a pas de valeur par défaut à appliquer.

## Les images passent, sur les bons modèles

Depuis septembre 2026, Albert déclare tous ses modèles `text-generation` :
son type ne dit plus lesquels lisent une image. Le proxy les reconnaît par
leur nom et `/api/v1/models` le dit dans `capabilities.vision` :
`openweight-medium`, `openweight-small` et `openweight-ocr` (4 décembre
2026, la liste bouge). Sur ceux-là, l'outil `view` de Crush joint l'image et le
modèle la décrit : `openweight-medium`, alors Mistral-Small, a décrit
correctement une capture de 42 Ko.

En découverte automatique, rien à faire : Crush reprend ce drapeau modèle par
modèle. Cette route ne
sert que les modèles de conversation, donc Crush ne voit pas les modèles de
transcription audio.

En déclaration manuelle, ajoutez `--supports-images true` sur ces modèles-là
seulement. Sur les autres, `view` refuse avant même de lire le fichier et vous
rend une erreur claire ; le déclarer à tort enverrait l'image en base64 jusqu'à
Albert, qui la refuserait.

## Alléger le prompt système

Crush envoie environ 7 900 jetons d'entrée avant même votre question : son
prompt de 21 Ko, les descriptions d'outils et celles de tous les skills
chargés. Écarter les skills sans rapport avec du code ramène ce plancher à
5 613 jetons, soit 29 % de moins sur chaque appel, donc autant de temps de
lecture en moins côté Albert. Exemples :

```bash
option disable-skill audit-web
option disable-skill evaluation-mathematiques
```

Un nom par ligne : `option disable-skill a b c` n'en désactive que le premier,
les suivants sont ignorés sans avertissement.

Crush lit les skills de `~/.claude/skills` et `.claude/skills` en plus des
siens : il charge donc ceux de Claude Code sans conversion. Il refuse en
revanche un nom qui sort des lettres ASCII, des chiffres et des tirets : un
skill nommé `redacteur-français` n'est jamais chargé, seulement signalé dans le
journal ("name must be alphanumeric with hyphens", Crush v0.96.1).

## Mode non interactif

`crush run "..."` ne connaît pas `--yolo`, qui n'existe que sur la commande
racine. Pour une exécution scriptée, autorisez les outils dans un `crushrc` de
projet :

```bash
permissions allow view ls write edit
```

## Vérifier

```bash
crush run -q -m albert/openweight-small "dis OK"
```

L'identifiant reprend la forme de la découverte automatique, préfixée ou non ;
`crush models` donne la forme exacte. Avec un identifiant absent de cette
liste, Crush s'arrête sur un `large model "..." not found` sans appeler le
proxy.

La page d'état du proxy nomme ensuite ce client `Charm-Crush/<version>` dans sa
carte `clients`.
