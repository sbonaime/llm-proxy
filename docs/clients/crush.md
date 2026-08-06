# Crush

[Crush](https://github.com/charmbracelet/crush) parle OpenAI natif : il vise
`/v1/chat/completions`, sans passer par la traduction Anthropic.

## Déclarer le provider, en découverte automatique

Dans `~/.config/crush/crushrc` :

```bash
provider add albert \
    --name "Albert (llm-proxy)" \
    --type lmstudio \
    --base-url "http://127.0.0.1:8080/v1" \
    --api-key "none"

model small albert/anthropic-albert/openweight-small
```

Aucun modèle à déclarer : Crush lit la liste sur `/v1/models` et va chercher
les fenêtres de contexte et la capacité vision sur `/api/v1/models`, une route
que le proxy sert dans la forme native de LM Studio pour ce client.

Le type `lmstudio` ne change rien au protocole, Crush traite ces providers
comme de l'openai-compat pour les appels. Il ne pilote que la découverte.

Les identifiants portent le préfixe `anthropic-albert/` que sert `/v1/models`
pour le sélecteur de Claude Code. Le proxy le retire à la réception, ils
fonctionnent donc tels quels.

La clé reste factice, le proxy détient la vraie. Une valeur doit néanmoins être
présente.

`crush.json` fonctionne aussi mais Crush le déprécie au profit de `crushrc`.

## Ou déclarer les modèles à la main

```bash
provider add albert --name "Albert (llm-proxy)" --type openai-compat \
    --base-url "http://127.0.0.1:8080/v1" --api-key "none"

model add albert/openweight-code-2 --name "Albert Code 2" \
    --context-window 393216 --default-max-tokens 32768

model add albert/openweight-small --name "Albert Small" \
    --context-window 262144 --default-max-tokens 8192

model large albert/openweight-code-2
model small albert/openweight-small
```

Les fenêtres viennent du [README](../../README.md#modèles-disponibles) ou de
`curl -sS http://127.0.0.1:8080/v1/models`. Toute erreur ou tout oubli se paie,
voir la section suivante.

## Déclarer la fenêtre de contexte, sans quoi Crush ne compacte plus

C'est le piège de ce client, et il est silencieux. Crush découvre les modèles
d'un provider `openai-compat` en lisant `/v1/models`, mais n'y décode que
`id`, `object`, `created` et `owned_by` : le `max_context_length` que le proxy
relaie est ignoré. Le modèle arrive donc avec une fenêtre nulle, et Crush en
tire cette conséquence :

```go
// internal/agent/agent.go
// If context window is unknown (0), skip auto-summarize
// to avoid immediately truncating custom/local models.
if cw == 0 { return false }
```

Compaction automatique désactivée : la session grossit jusqu'au refus d'Albert.
C'est la raison d'être de `/api/v1/models` : la découverte simple, en
`--type openai-compat --discover-models true`, liste bien les modèles mais les
laisse tous à zéro. Le type `lmstudio` va chercher la fenêtre, la déclaration
manuelle la fixe, la découverte simple est le seul mode à éviter.

## Déclarer aussi le modèle small

Sans `model small`, Crush réutilise le gros modèle pour les titres de session et
les résumés, ces appels qu'on ne voit jamais passer. Sur un provider
personnalisé comme celui-ci, il n'a pas de valeur par défaut à appliquer.

## Les images passent, sur les bons modèles

Albert déclare trois modèles en `image-text-to-text` : `openweight-medium`,
`openweight-small` et `openweight-ocr`. Sur ceux-là, l'outil `view` de Crush
joint vraiment l'image et le modèle la décrit. Mesuré sur une capture de 42 Ko
décrite correctement par `openweight-medium`.

En découverte automatique, rien à faire : `/api/v1/models` porte le drapeau
`capabilities.vision` et Crush le reprend modèle par modèle.

En déclaration manuelle, ajoutez `--supports-images true` sur ces modèles-là
seulement. Sur les autres, `view` refuse avant même de lire le fichier et vous
rend une erreur claire ; le déclarer à tort enverrait l'image en base64 jusqu'à
Albert pour un refus au bout du voyage.

## Alléger le prompt système

Crush envoie environ 7900 jetons d'entrée avant même votre question : son prompt
de 21 Ko, les descriptions d'outils, et celles de tous les skills chargés.
Écarter les skills sans rapport avec du code ramène ce plancher à 5613 jetons,
soit 29 % de moins sur chaque appel, donc autant de temps de lecture en moins
côté Albert. Exemples :

```bash
option disable-skill audit-web
option disable-skill evaluation-mathematiques
```

Un nom par ligne : `option disable-skill a b c` n'en désactive que le premier,
les suivants sont ignorés sans avertissement.

Crush lit les skills de `~/.claude/skills` et `.claude/skills` en plus des
siens, donc ceux de Claude Code sont chargés sans conversion. Il refuse en
revanche les noms non alphanumériques : un skill nommé `redacteur-français`
n'est jamais chargé, seulement signalé dans les logs.

## Mode non interactif

`crush run "..."` ne connaît pas `--yolo`, qui n'existe que sur la commande
racine. Pour un run scripté, autorisez les outils dans un `crushrc` de projet :

```bash
permissions allow view ls write edit
```

## Cesser d'être interrogé à chaque fichier

Trois portées, du plus large au plus prudent :

- `/yolo` tapé dans la session bascule le mode séance tenante, sans relancer ni
  modifier de fichier. C'est la voie courte quand la validation à chaque écriture
  devient pesante en cours de travail ;
- `crush --yolo` fait de même au lancement, pour toute la session ;
- `permissions allow view ls grep write edit` dans le `crushrc` du projet autorise
  la lecture et l'écriture de fichiers en laissant `bash` sous contrôle. C'est la
  ligne de partage utile : un fichier mal modifié se rattrape par git, une
  commande shell pas toujours.

Un `crushrc` de projet n'est lu que si Crush est lancé depuis la racine de ce
projet. Lancé d'ailleurs, il ignore ce fichier, et ses recherches de fichiers
partent du répertoire courant, qui peut être bien plus vaste que prévu.

## Vérifier

```bash
crush run -q -m albert/openweight-code-2 "dis OK"
```

La page d'état du proxy nomme ensuite ce client `Charm-Crush/<version>` dans sa
carte `clients`, à côté des autres agents.
