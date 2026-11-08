#!/usr/bin/env bash
#
# Nom : claude-albert.sh
# Description : Lance Claude Code branché sur le proxy llm-proxy (Albert).
#               Aucun paramètre : le script pose les variables d'environnement
#               voulues et lance Claude Code. Le proxy doit déjà tourner sur
#               127.0.0.1:8080 ou à l'adresse donnée par LLM_PROXY_URL
#               (exemple : LLM_PROXY_URL=http://127.0.0.1:8082). La découverte
#               des modèles Albert est active : on choisit le modèle avec la
#               commande /model dans Claude Code. Les variables ne valent que
#               pour ce processus : la configuration globale de Claude Code
#               n'est pas touchée.
# Auteur : O. Booklage
# Date : Juillet 2026
# Licence : Licence Ouverte 2.0 (Etalab)
#
set -euo pipefail

URL_PROXY="${LLM_PROXY_URL:-http://127.0.0.1:8080}"

# Premier modèle proposé par le proxy (première entrée de /v1/models, champ
# display_name). Sert de modèle actif au démarrage ; on en change ensuite avec
# la commande /model dans Claude Code.
# Le `|| MODELE=""` évite que `set -e`/`pipefail` ne fassent avorter le script
# quand /v1/models ne renvoie rien (proxy indisponible ou trop ancien) : dans ce
# cas MODELE reste vide et Claude Code utilise son défaut (repli du proxy).
# Pas d'en-tête si l'environnement ne pose aucun jeton.
OPTIONS_CURL=()
if [ -n "${PROXY_API_KEY:-}" ]; then
  OPTIONS_CURL=(-H "x-api-key: $PROXY_API_KEY")
fi
# La forme `${tableau[@]+...}` est requise sous `set -u` : le bash 3.2 de macOS
# traite un tableau vide comme une variable non définie.
MODELES="$(curl -s --max-time 5 \
  ${OPTIONS_CURL[@]+"${OPTIONS_CURL[@]}"} \
  "$URL_PROXY/v1/models" 2>/dev/null)" || MODELES=""

# Les deux valeurs sont tirées de la même entrée, la première de la liste : le
# proxy omet `max_context_length` quand Albert ne le déclare pas et les lire
# séparément donnerait la fenêtre du modèle suivant.
PREMIER="$(printf '%s' "$MODELES" | sed 's/.*"data"[[:space:]]*:[[:space:]]*\[//; s/}.*//')" || PREMIER=""

MODELE="$(printf '%s' "$PREMIER" \
  | grep -oE '"display_name"[[:space:]]*:[[:space:]]*"[^"]+"' \
  | head -1 | grep -oE '"[^"]+"$' | tr -d '"')" || MODELE=""

# Fenêtre de contexte du modèle de démarrage.
#
# Claude Code ne connaît pas les modèles Albert : sans cette variable, il
# suppose 200 000 jetons et ne compacte qu'à l'approche de ce seuil. Sur
# openweight-large, qui n'en accepte que 131 072, la session casse avant. Après
# un changement par /model, relancer le script pour la remettre à jour.
FENETRE="$(printf '%s' "$PREMIER" \
  | grep -oE '"max_context_length"[[:space:]]*:[[:space:]]*[0-9]+' \
  | head -1 | grep -oE '[0-9]+$')" || FENETRE=""

# La découverte des modèles Albert (/model) est toujours active. Le modèle actif
# est passé sous forme aliasée (anthropic-albert/<modele>, préfixe correspondant
# à ALIAS_MODELE_ALBERT côté proxy) pour coïncider avec une entrée de /v1/models.
# Si aucun modèle n'a pu être déterminé, on ne le pose pas : Claude Code utilise
# son défaut, redirigé par le repli du proxy.
export CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY=1
# Moins d'appels vers Anthropic (voir docs/clients/claude-code.md).
export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1

VARS_MODELE=(ANTHROPIC_SMALL_FAST_MODEL="openweight-small")
if [[ -n "$MODELE" ]]; then
  VARS_MODELE+=(ANTHROPIC_MODEL="anthropic-albert/${MODELE}")
fi
# Compactage déclenché à 90 % de la fenêtre, pas au bord : l'opération consomme
# elle-même du contexte et Albert refuse au premier jeton de trop.
COMPACTAGE=""
if [[ -n "$FENETRE" ]]; then
  COMPACTAGE="$((FENETRE * 9 / 10))"
  VARS_MODELE+=(CLAUDE_CODE_MAX_CONTEXT_TOKENS="$FENETRE")
  VARS_MODELE+=(CLAUDE_CODE_AUTO_COMPACT_WINDOW="$COMPACTAGE")
fi

# WebSearch n'est pas exécuté par le client mais par l'infrastructure d'Anthropic
# et Albert n'a rien d'équivalent : le proxy écarte l'outil de la requête. Exposé
# quand même, il ne renvoie jamais rien, ce que le modèle prend pour une
# recherche infructueuse et relance en boucle. Mieux vaut ne pas le proposer : la
# recherche passe par un serveur MCP de navigateur. À retirer si le passthrough
# Anthropic est activé, les modèles Claude sachant s'en servir.
# Mode manual : derrière le proxy, le mode auto ne peut pas vérifier les commandes.
echo "Lancement de Claude Code (modèle ${MODELE:-par défaut}, contexte ${FENETRE:-inconnu}, compactage à ${COMPACTAGE:-défaut}) ..."
env \
  ANTHROPIC_BASE_URL="$URL_PROXY" \
  ANTHROPIC_AUTH_TOKEN="${PROXY_API_KEY:-llm-proxy}" \
  "${VARS_MODELE[@]}" \
  claude --permission-mode manual --disallowedTools WebSearch "$@"
