# Claude Code

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

Claude Code parle le format Anthropic (`/v1/messages`) : le proxy le traduit
vers Albert sans réglage. Version testée : 2.1.319 (8 novembre 2026). Claude
Code est optimisé pour les modèles Claude : avec ceux d'Albert,
l'enchaînement d'outils peut rester moins fiable, malgré les corrections du
proxy.

```bash
export ANTHROPIC_BASE_URL="http://127.0.0.1:8080"
# Valeur exigée par Claude Code ; le jeton de PROXY_API_KEY si le proxy en a un.
export ANTHROPIC_AUTH_TOKEN="peu-importe"
export ANTHROPIC_MODEL="openweight-large"
export ANTHROPIC_SMALL_FAST_MODEL="openweight-small"
# Fenêtre d'openweight-large (sinon 200 000 supposés), compactage à 90 %.
export CLAUDE_CODE_MAX_CONTEXT_TOKENS=131072
export CLAUDE_CODE_AUTO_COMPACT_WINDOW=117964
# Voir "Trafic vers Anthropic".
export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
claude
```

## Lanceurs prêts à l'emploi

- Linux / macOS : `./clients/claude-code/claude-albert.sh`
- Windows : double-clic sur `clients\claude-code\claude-albert.cmd` ou
  `claude-albert.ps1`

Ils supposent le proxy sur `127.0.0.1:8080` (autre adresse :
`LLM_PROXY_URL=http://127.0.0.1:8082`), posent les variables ci-dessus,
activent la découverte des modèles et ouvrent Claude Code en mode `manual`
(voir "Le mode de permission auto").

Ils démarrent sur `openweight-large`, écrit en dur : Claude Code lit la
fenêtre de contexte au lancement et `/v1/models` ne désigne aucun modèle par
défaut. `/model` change ensuite de modèle, mais la fenêtre reste celle
d'`openweight-large`. `/model` enregistre aussi son choix dans
`~/.claude/settings.json` : un `claude` lancé sans le lanceur le reprend et
demande alors un modèle Albert à Anthropic.

### Les modèles Albert dans `/model`

Le `.env` du proxy doit poser `ANTHROPIC_MODELES_PREFIXE=true` : `/v1/models`
expose alors chaque modèle sous la forme `anthropic-albert/<nom>`, préfixe
que le proxy retire avant d'appeler Albert. Sans lui, le sélecteur reste
vide, car Claude Code ignore les identifiants qui ne commencent pas par
`claude` ou `anthropic`. Côté client, il faut
`CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1` (Claude Code >= 2.1.129),
posé par les lanceurs.

Le sélecteur liste les modèles de conversation du compte sous leur alias
court (`openweight-large`, `openweight-code`...), sinon sous leur nom le plus
court, étiquetés "From gateway". Le proxy sert les modèles audio
(`openweight-audio`) sans préfixe, exprès : ils n'y figurent pas.

Il liste aussi les modèles Claude (Fable, Opus, Sonnet, Haiku...). Sans
passthrough, le proxy les redirige vers `ALBERT_FALLBACK_MODEL` (défaut
`openweight-large`) et le journalise. `ALBERT_FALLBACK_HAIKU`, `_SONNET`,
`_OPUS` et `_FABLE` règlent ce repli par palier : Claude Code envoie en
Haiku les titres, les résumés et le compactage, à router vers
`openweight-small` (voir `.env.example`).

## Configuration manuelle

Pour ne pas exporter les variables à chaque session, les placer dans le bloc
`env` d'un profil à part, `~/.claude-albert/settings.json`, puis lancer
`CLAUDE_CONFIG_DIR=~/.claude-albert claude`.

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

> [!WARNING]
> Pas dans `~/.claude/settings.json` si vous utilisez aussi Claude Code avec
> les modèles d'Anthropic : le bloc `env` l'emporte sur les variables du
> shell (mesuré en 2.1.319), toute session partirait vers le proxy, lanceurs
> compris.

## Trafic vers Anthropic

Branché sur le proxy, Claude Code contacte encore d'autres serveurs. Sur une
session de 45 s (mesure du 8 novembre 2026) : huit connexions vers
`api.anthropic.com`, trois vers `downloads.claude.ai` et une vers
`raw.githubusercontent.com`. `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` en
supprime presque tout : il reste une connexion vers `downloads.claude.ai`
et, au premier lancement, le clonage du catalogue de greffons officiel depuis
GitHub. Derrière un faux proxy qui laissait chaque connexion sans réponse,
Claude Code a quand même répondu ; un poste coupé d'Anthropic n'a pas été
essayé.

## Passthrough Anthropic (routeur par modèle)

Avec le passthrough, le proxy relaie tel quel vers l'API Anthropic tout
modèle dont le nom commence par `claude` ; les autres continuent vers
Albert. Claude Code vise une seule adresse et bascule entre modèles Albert
et Claude avec `/model` ; `ANTHROPIC_BASE_URL` peut alors passer en
configuration globale.

```dotenv
PASSTHROUGH_ENABLED=true
ANTHROPIC_API_KEY=votre_cle_anthropic_obligatoire
# Optionnel (valeurs par défaut) :
ANTHROPIC_API_URL=https://api.anthropic.com
PASSTHROUGH_MODEL_PREFIX=claude
ANTHROPIC_VERSION=2023-06-01
```

Le `.env` porte alors deux clés (Albert, Anthropic) : le garder en
`chmod 600`. Sans `ANTHROPIC_API_KEY`, le passthrough reste désactivé.
`/v1/messages/count_tokens` renvoie toujours l'estimation locale,
approximative pour un modèle Claude.

## Consommation de jetons

Albert compte les jetons d'entrée par minute : une session Claude Code en
consomme bien plus que ses questions ne le laissent croire. Plafonds par
modèle et par rôle : [page des tarifs et
limites](https://ia.numerique.gouv.fr/outils-ia/albert-api/tarifs-et-limites/)
et [documentation des
quotas](https://guides.ia.numerique.gouv.fr/albert-api/compte-and-usage/quotas).

### Le mode de permission "auto"

Mode par défaut de Claude Code 2.1.319, il fait vérifier les commandes à
risque par un classifieur qui tourne chez Anthropic (`ls`, `touch` et `rm`
dans le dossier de travail s'en passent). Mesuré le 8 novembre 2026 :

- avec `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` (exemples et lanceurs),
  la vérification échoue : Claude Code fait approuver chaque commande à
  risque et refuse sans rien demander les actions visées par des règles de
  refus du mode auto, lancement d'un skill compris ;
- sans la variable, une fenêtre sur la facturation du classifieur bloque la
  session jusqu'à Entrée. Le classifieur interroge ensuite
  `claude-sonnet-5`, que le proxy replie sur `ALBERT_FALLBACK_MODEL` : six
  requêtes d'environ 30 900 jetons d'entrée pour une seule commande `curl`.
  À bout de quota, il reçoit un 429 et Claude Code (2.1.247) affiche :

```
claude-sonnet-5 is temporarily unavailable, so auto mode cannot determine
the safety of Bash right now.
```

Quitter ce mode supprime le classifieur et son trafic : Maj+Tab dans la
session, `--permission-mode manual` ou `acceptEdits` au lancement, ou
`"permissions": {"defaultMode": "manual"}` dans `settings.json`. Changer
`ALBERT_FALLBACK_MODEL` ne résout rien : Albert compte les quotas par
modèle, le classifieur épuise donc celui du modèle choisi, conversation
comprise si c'est le même. `ALBERT_FALLBACK_SONNET` isole au moins le
classifieur sur un modèle à lui.

### Le poids du catalogue d'outils

Claude Code transmet la définition de tous ses outils à chaque tour :
environ 87 % du corps de la requête sur une session ordinaire, dont une
bonne part vient des serveurs MCP. Débrancher ceux dont la session n'a pas
besoin allège chaque échange. Le proxy journalise le coût d'entrée de
chaque requête :

```
📊 Contexte openweight-large : 25260 / 131072 tokens (19%) · réponse en 3.1 s pour 210 jeton(s), 68 jeton(s)/s
```
