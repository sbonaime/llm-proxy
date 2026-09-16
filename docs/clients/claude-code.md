# Claude Code

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Claude Code parle le format Anthropic (`/v1/messages`), pas le format
OpenAI. Le proxy le prend en charge via son endpoint `/v1/messages`, qui
traduit automatiquement vers Albert : aucune configuration de traduction
supplémentaire n'est nécessaire.

Version en place au 27 août 2026 : 2.1.247.

Il suffit de pointer Claude Code vers le proxy avec quelques variables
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

# Lancer Claude Code
claude
```

## Lanceurs prêts à l'emploi

> [!TIP]
> Les lanceurs proposés dans le dépôt ouvrent `Claude Code CLI` directement
> branché sur le proxy et les modèles Albert API. Ils supposent que
> llm-proxy tourne déjà sur `127.0.0.1:8080`.
> - **Linux / macOS** : `./clients/claude-code/claude-albert.sh`
> - **Windows** : double-clic sur `clients\claude-code\claude-albert.cmd` ou
>   `clients\claude-code\claude-albert.ps1`
>
> Le lanceur pose les variables `ANTHROPIC_*`, active la découverte des
> modèles, choisit comme modèle de départ le premier proposé par le proxy,
> puis ouvre Claude Code.
>
> Le choix du modèle se fait ensuite dans Claude Code avec la commande
> `/model`.

### Les modèles Albert dans `/model`

Le `.env` du proxy doit poser `ANTHROPIC_MODELES_PREFIXE=true`, sinon le
sélecteur reste vide : Claude Code ignore les identifiants qui ne commencent
pas par `claude` ou `anthropic`.

Le sélecteur `/model` liste les modèles de conversation d'Albert sous leur
alias court quand ils en ont un (`openweight-large`, `openweight-medium`,
`openweight-small`, `openweight-code`, `openweight-ocr`) et sous leur
identifiant Albert sinon (`deepseek-v4-flash`), étiquetés "From gateway".

Cela repose sur la route `GET /v1/models` du proxy, qui interroge Albert,
lit l'alias `openweight-*` de chaque modèle ou retient son identifiant à
défaut, puis l'expose sous la forme `anthropic-albert/<nom>` (Claude Code
ignore les modèles dont l'identifiant ne commence pas par `claude` ou
`anthropic`) ; le proxy retire ce préfixe avant d'appeler Albert. La liste
est donc dynamique : elle suit les modèles réellement disponibles sur le
compte.

Le lanceur exporte `CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1`, requis
côté client (Claude Code >= 2.1.129).

Les modèles de transcription audio (`openweight-audio`) sont servis sans ce
préfixe, exprès : ils n'apparaissent donc pas dans `/model`, où ils ne
serviraient à rien.

## Configuration manuelle

Ces variables peuvent aussi être placées dans le bloc `env` du fichier
`~/.claude/settings.json` pour ne pas avoir à les exporter à chaque session
:

```json
{
  "env": {
    "ANTHROPIC_BASE_URL": "http://127.0.0.1:8080",
    "ANTHROPIC_AUTH_TOKEN": "peu-importe",
    "ANTHROPIC_MODEL": "openweight-large",
    "ANTHROPIC_SMALL_FAST_MODEL": "openweight-small"
  }
}
```

> [!NOTE]
> Claude Code est optimisé pour les modèles Claude. Les modèles open-weight
> d'Albert gèrent les tool calls, c'est justement ce que ce proxy fiabilise,
> mais l'enchaînement d'outils peut rester moins robuste qu'avec un modèle
> Claude.

Claude Code affiche toujours ses modèles Claude natifs (Fable, Opus, Sonnet,
Haiku...) dans son sélecteur `/model`, en plus des modèles Albert
découverts. Sans passthrough, choisir l'un de ces modèles Claude ne bloque
pas la session : le proxy redirige la requête vers le modèle Albert de repli
(`ALBERT_FALLBACK_MODEL`, défaut `openweight-medium`) et le journalise.

Ce repli se règle aussi palier par palier, avec `ALBERT_FALLBACK_HAIKU`,
`ALBERT_FALLBACK_SONNET`, `ALBERT_FALLBACK_OPUS` et `ALBERT_FALLBACK_FABLE`.
L'intérêt tient à ce que Claude Code envoie en Haiku : les titres de
conversation, les résumés et le compactage de l'historique. Router ce palier
vers `openweight-small` évite de payer un modèle lourd pour ces tâches. Voir
`.env.example`.

## Passthrough Anthropic (routeur par modèle)

Par défaut, `/v1/messages` traduit tout vers Albert. En activant le
passthrough, le proxy devient un **routeur par nom de modèle** :

- un modèle qui commence par `claude` est **relayé tel quel** vers l'API
  Anthropic réelle (aucune traduction, réponse streamée de bout en bout) ;
- les autres modèles (`openweight-*`) continuent de passer par Albert.

Intérêt : Claude Code vise un seul endpoint et bascule entre modèles Albert
et modèles Claude avec la commande `/model`. Cela rend aussi possible de
mettre `ANTHROPIC_BASE_URL` en configuration globale sans perdre l'accès aux
vrais modèles Claude.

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

Note : sous passthrough, `/v1/messages/count_tokens` renvoie toujours
l'estimation locale sans interroger l'API Anthropic (approximative pour un
modèle Claude).

## Consommation de jetons : deux pièges à connaître

Les quotas d'Albert comptent les jetons d'entrée par minute et une session
Claude Code en consomme beaucoup plus que la difficulté des questions ne le
laisse croire. Le plafond dépend du modèle visé et du rôle du compte : il
vaut 246 000 jetons par minute pour tous les rôles sur `DeepSeek-V4-Flash`,
valeur retenue comme ordre de grandeur dans ce qui suit. Les autres se
lisent sur la [page des tarifs et
limites](https://ia.numerique.gouv.fr/outils-ia/albert-api/tarifs-et-limites/)
et dans la [documentation des
quotas](https://guides.ia.numerique.gouv.fr/albert-api/compte-and-usage/quotas).
Deux mécanismes suffisent à saturer un tel plafond.

> [!NOTE]
> Depuis le 27 juillet 2026, `DeepSeek-V4-Flash` n'a plus de limite de
> requêtes ni de jetons par jour : seule la limite par minute subsiste. Le
> motif tient à l'usage agentique, qui renvoie le contexte à chaque tour,
> alors que les prompts et les tool calls servis depuis le cache étaient
> malgré tout décomptés des quotas. Le modèle reste en expérimentation
> jusqu'au 1er octobre 2026, ses quotas peuvent donc encore évoluer et les
> autres modèles gardent leurs limites journalières. Le proxy tient compte
> de cette divergence : son cooldown de quota long ne vise que le modèle qui
> a reçu le 429, sans quoi un repli à bout de quota journalier bloquerait
> aussi les requêtes vers un modèle qui n'en a plus.

### Le mode de permission "auto"

En mode "auto", Claude Code soumet chaque commande à un classifieur de
sûreté avant de l'exécuter, en interrogeant le modèle `claude-sonnet-5`.
Sans passthrough, cette requête tombe sur le repli du proxy et part vers
`ALBERT_FALLBACK_MODEL`. Elle emporte le contexte complet de la session,
catalogue d'outils compris, soit de l'ordre de 25 000 jetons d'entrée à
chaque commande. Cinq à douze commandes par minute suffisent alors à épuiser
le quota et le classifieur reçoit un 429. Claude Code affiche un message qui
ne mentionne ni Albert ni le proxy :

```
claude-sonnet-5 is temporarily unavailable, so auto mode cannot determine
the safety of Bash right now.
```

Le remède est de quitter le mode "auto" : le classifieur disparaît et avec
lui la totalité de ce trafic. Déplacer `ALBERT_FALLBACK_MODEL` ne sert à
rien, les quotas d'Albert étant appliqués par routeur. Le pointer sur le
modèle qui sert la conversation transporte la saturation vers cet échange,
jusque-là épargné. Le pointer sur un modèle inutilisé par ailleurs ne change
rien non plus : le classifieur épuise le quota de ce modèle au lieu de celui
du repli habituel et le même message d'indisponibilité revient au bout de
cinq à douze commandes.

Le repli par palier ne change rien à cette saturation, le classifieur
consommant toujours autant. Il permet seulement de la confiner : le
classifieur interrogeant `claude-sonnet-5`, `ALBERT_FALLBACK_SONNET` l'isole
sur un modèle à lui, sans avoir à déplacer celui qui sert la conversation.

### Le poids du catalogue d'outils

Claude Code transmet la définition de tous ses outils à chaque tour. Sur une
session ordinaire, ces définitions représentent environ 87 % du corps de la
requête et les serveurs MCP connectés en constituent une part appréciable.
Débrancher ceux dont la session en cours n'a pas besoin allège donc chaque
échange, y compris chaque question du classifieur de sûreté si le mode
"auto" reste actif.

Le proxy journalise le coût d'entrée réel de chaque requête, ce qui permet
de mesurer plutôt que de supposer :

```
📊 Contexte openweight-large : 25260 / 131072 tokens (19%) · réponse en 3.1 s pour 210 jeton(s), 68 jeton(s)/s
```
