# Claude Code

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Claude Code parle le format Anthropic (`/v1/messages`), pas le format
OpenAI. Le proxy traduit ces requêtes vers Albert, sans réglage supplémentaire.

Version en place au 8 novembre 2026 : 2.1.319.

Pour brancher Claude Code sur le proxy, exporter ces variables
d'environnement :

```bash
# URL du proxy local (pas d'Anthropic distant)
export ANTHROPIC_BASE_URL="http://127.0.0.1:8080"

# Jeton ignoré par le proxy, mais Claude Code exige une valeur.
# Si le proxy porte PROXY_API_KEY, mettre ce jeton ici.
export ANTHROPIC_AUTH_TOKEN="peu-importe"

# Modèles Albert à utiliser
export ANTHROPIC_MODEL="openweight-large"
export ANTHROPIC_SMALL_FAST_MODEL="openweight-small"

# Fenêtre de openweight-large : sans elle, Claude Code suppose 200 000 jetons.
# Compactage à 90 % de la fenêtre.
export CLAUDE_CODE_MAX_CONTEXT_TOKENS=131072
export CLAUDE_CODE_AUTO_COMPACT_WINDOW=117964

# Moins d'appels vers Anthropic (voir "Trafic vers Anthropic")
export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1

# Lancer Claude Code
claude
```

## Lanceurs prêts à l'emploi

> [!TIP]
> Les lanceurs du dépôt ouvrent `Claude Code CLI` branché sur le proxy et
> les modèles Albert API. Ils supposent que llm-proxy tourne déjà sur
> `127.0.0.1:8080`. La variable `LLM_PROXY_URL` change cette adresse
> (`LLM_PROXY_URL=http://127.0.0.1:8082`).
> - **Linux / macOS** : `./clients/claude-code/claude-albert.sh`
> - **Windows** : double-clic sur `clients\claude-code\claude-albert.cmd` ou
>   `clients\claude-code\claude-albert.ps1`
>
> Le lanceur pose les variables `ANTHROPIC_*`, active la découverte des
> modèles, démarre sur `openweight-large`, puis ouvre Claude Code en mode
> `manual` (voir "Le mode de permission auto").
>
> Ce modèle est écrit en dur : Claude Code lit la fenêtre de contexte au
> lancement et `/v1/models` ne désigne aucun modèle par défaut.
>
> Pour changer ensuite de modèle, taper `/model` dans Claude Code. La fenêtre
> reste celle d'`openweight-large`. `/model` enregistre aussi ce choix dans
> `~/.claude/settings.json` : un `claude` lancé sans le lanceur le reprend
> et demande alors un modèle Albert à Anthropic.

### Les modèles Albert dans `/model`

Le `.env` du proxy doit poser `ANTHROPIC_MODELES_PREFIXE=true`, sinon le
sélecteur reste vide : Claude Code ignore les identifiants qui ne commencent
pas par `claude` ou `anthropic`.

Le sélecteur `/model` liste les modèles de conversation d'Albert sous leur
alias court quand ils en ont un (`openweight-large`, `openweight-medium`,
`openweight-small`, `openweight-code`, `openweight-ocr`) et sous leur
nom le plus court sinon, étiquetés "From gateway".

La route `GET /v1/models` du proxy interroge Albert et expose chaque modèle
sous la forme `anthropic-albert/<nom>` ; le proxy retire ce préfixe avant
d'appeler Albert. La liste suit donc les modèles disponibles sur le compte.

Le lanceur exporte `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`, requis
côté client (Claude Code >= 2.1.129).

Le proxy sert les modèles de transcription audio (`openweight-audio`) sans
ce préfixe, exprès : ils n'apparaissent donc pas dans `/model`, où ils ne
serviraient à rien.

## Configuration manuelle

Pour ne pas exporter ces variables à chaque session, les placer dans le bloc
`env` du `settings.json` d'un profil à part, par exemple
`~/.claude-albert/settings.json`, puis lancer
`CLAUDE_CONFIG_DIR=~/.claude-albert claude`.

> [!WARNING]
> Pas dans `~/.claude/settings.json` si vous utilisez aussi Claude Code avec
> les modèles d'Anthropic. Le bloc `env` l'emporte sur les variables du shell
> (mesuré en 2.1.319) : toute session partirait vers le proxy, lanceurs
> compris. Rien ne le contourne au lancement.

```json
{
  "env": {
    "ANTHROPIC_BASE_URL": "http://127.0.0.1:8080",
    "ANTHROPIC_AUTH_TOKEN": "peu-importe",
    "ANTHROPIC_MODEL": "openweight-large",
    "ANTHROPIC_SMALL_FAST_MODEL": "openweight-small",
    "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "131072",
    "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "117964",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"
  }
}
```

> [!NOTE]
> Claude Code est optimisé pour les modèles Claude. Les modèles open-weight
> d'Albert gèrent les appels d'outils et le proxy les fiabilise, mais
> l'enchaînement d'outils peut rester moins robuste qu'avec un modèle Claude.

Claude Code affiche toujours ses modèles Claude natifs (Fable, Opus, Sonnet,
Haiku...) dans son sélecteur `/model`, en plus des modèles Albert
découverts. Sans passthrough, choisir l'un de ces modèles Claude ne bloque
pas la session : le proxy redirige la requête vers le modèle Albert de repli
(`ALBERT_FALLBACK_MODEL`, défaut `openweight-large`) et le journalise.

Ce repli se règle aussi palier par palier, avec `ALBERT_FALLBACK_HAIKU`,
`ALBERT_FALLBACK_SONNET`, `ALBERT_FALLBACK_OPUS` et `ALBERT_FALLBACK_FABLE`.
Claude Code envoie en Haiku les titres de conversation, les résumés et le
compactage de l'historique : router ce palier vers `openweight-small` évite
de payer un modèle lourd pour ces tâches. Voir `.env.example`.

## Trafic vers Anthropic

Branché sur le proxy, Claude Code contacte encore d'autres serveurs. Sur une
session interactive de 45 s (2.1.319, mesuré le 8 novembre 2026) : huit
connexions vers `api.anthropic.com`, trois vers `downloads.claude.ai` et une
vers `raw.githubusercontent.com`.

`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` en supprime presque tout. Il
reste une connexion vers `downloads.claude.ai` et, au premier lancement, le
clonage depuis GitHub du catalogue de greffons officiel. Les exemples
ci-dessus et les lanceurs du dépôt posent la variable.

Des utilisateurs d'Ollama ont signalé des blocages au démarrage dus à ces
appels. Ils ne se sont pas reproduits ici : avec ou sans la variable, Claude
Code a répondu derrière un faux proxy qui laissait chaque connexion sans
réponse. Un vrai poste coupé d'Anthropic reste à essayer.

## Passthrough Anthropic (routeur par modèle)

Par défaut, `/v1/messages` traduit tout vers Albert. Avec le passthrough
activé, le proxy devient un **routeur par nom de modèle** :

- un modèle qui commence par `claude` est **relayé tel quel** vers l'API
  Anthropic réelle (aucune traduction, réponse streamée de bout en bout) ;
- les autres modèles (`openweight-*`) continuent de passer par Albert.

Claude Code vise alors une seule adresse et bascule entre modèles Albert et
modèles Claude avec `/model`. `ANTHROPIC_BASE_URL` peut aussi passer en
configuration globale sans perdre l'accès aux vrais modèles Claude.

Activation dans le `.env` du proxy :

```dotenv
PASSTHROUGH_ENABLED=true
ANTHROPIC_API_KEY=votre_cle_anthropic_obligatoire
# Optionnel (valeurs par défaut) :
ANTHROPIC_API_URL=https://api.anthropic.com
PASSTHROUGH_MODEL_PREFIX=claude
ANTHROPIC_VERSION=2023-06-01
```

Le proxy porte alors deux clés (Albert et Anthropic) : les garder dans un
`.env` local à accès restreint (`chmod 600`). Sans `ANTHROPIC_API_KEY`, le
passthrough reste désactivé et tout passe par Albert.

Sous passthrough, `/v1/messages/count_tokens` renvoie toujours l'estimation
locale, approximative pour un modèle Claude, sans interroger l'API Anthropic.

## Consommation de jetons : deux pièges à connaître

Les quotas d'Albert comptent les jetons d'entrée par minute et une session
Claude Code en consomme beaucoup plus que la difficulté des questions ne le
laisse croire. Le plafond dépend du modèle visé et du rôle du compte : il
vaut 246 000 jetons par minute pour tous les rôles sur `openweight-code`.
Les autres se lisent sur la [page des tarifs et
limites](https://ia.numerique.gouv.fr/outils-ia/albert-api/tarifs-et-limites/)
et dans la [documentation des
quotas](https://guides.ia.numerique.gouv.fr/albert-api/compte-and-usage/quotas).

> [!NOTE]
> Depuis le 27 juillet 2026, `openweight-code` (DeepSeek-V4-Flash) n'a plus
> de limite de requêtes ni de jetons par jour : seule la limite par minute
> subsiste. Le motif tient à l'usage agentique, qui renvoie le contexte à
> chaque tour, alors que les prompts et les appels d'outils servis depuis le
> cache étaient malgré tout décomptés des quotas. Le modèle reste en
> expérimentation jusqu'au 1er décembre 2026 : ses quotas peuvent encore
> évoluer. Les autres modèles gardent leurs limites journalières. Le proxy
> tient compte de cette divergence : son cooldown de quota long ne vise que
> le modèle qui a reçu le 429, sans quoi un repli à bout de quota journalier
> bloquerait aussi les requêtes vers un modèle qui n'en a plus.

### Le mode de permission "auto"

Le mode "auto" est le mode par défaut de Claude Code 2.1.319. Il fait
vérifier les commandes à risque par un classifieur. `ls` s'en passe, comme
`touch` et `rm` dans le dossier de travail. Mesuré le 8 novembre 2026 :

- avec `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, posée par les exemples
  et les lanceurs, la vérification ne passe pas : elle tourne sur les
  serveurs d'Anthropic. Claude Code arrête le tour et fait approuver chaque
  commande à risque. Si les réglages portent des règles de refus du mode
  auto, il refuse ces actions sans rien demander, lancement d'un skill
  compris ;
- sans la variable, une fenêtre bloque d'abord la session jusqu'à Entrée : le
  proxy n'est pas compatible avec la nouvelle facturation du classifieur.
  Celui-ci interroge ensuite `claude-sonnet-5`, que le proxy replie sur
  `ALBERT_FALLBACK_MODEL` : six requêtes d'environ 30 900 jetons d'entrée
  pour une seule commande `curl`.

À bout de quota, le classifieur reçoit un 429. En 2.1.247, Claude Code
affichait alors un message qui ne mentionne ni Albert ni le proxy :

```
claude-sonnet-5 is temporarily unavailable, so auto mode cannot determine
the safety of Bash right now.
```

Quitter le mode "auto" règle le problème : le classifieur disparaît et avec
lui tout ce trafic. Pour en sortir : Maj+Tab dans la session,
`--permission-mode manual` ou `acceptEdits` au lancement, ou
`"permissions": {"defaultMode": "manual"}` dans `settings.json`. Déplacer
`ALBERT_FALLBACK_MODEL` ne sert à rien, car
Albert applique ses quotas par routeur. Le pointer sur le modèle qui sert la
conversation transporte la saturation vers cet échange, jusque-là épargné.
Le pointer sur un modèle inutilisé par ailleurs ne change rien non plus : le
classifieur épuise le quota de ce modèle au lieu de celui du repli habituel
et le même message d'indisponibilité revient.

Le repli par palier confine cette saturation sans la réduire : comme le
classifieur interroge `claude-sonnet-5`, `ALBERT_FALLBACK_SONNET` l'isole sur
un modèle à lui, sans déplacer celui qui sert la conversation.

### Le poids du catalogue d'outils

Claude Code transmet la définition de tous ses outils à chaque tour. Sur une
session ordinaire, ces définitions font environ 87 % du corps de la requête,
dont une bonne part vient des serveurs MCP connectés. Débrancher ceux dont
la session en cours n'a pas besoin allège chaque échange, y compris chaque
question du classifieur de sûreté si le mode "auto" reste actif.

Le proxy journalise le coût d'entrée réel de chaque requête :

```
📊 Contexte openweight-large : 25260 / 131072 tokens (19%) · réponse en 3.1 s pour 210 jeton(s), 68 jeton(s)/s
```
