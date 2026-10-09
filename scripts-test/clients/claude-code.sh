#!/usr/bin/env bash
#
# claude-code.sh -- un tour de Claude Code sur le proxy d'essai, pour
# clients.sh. Variables de docs/clients/claude-code.md.
#
# Usage : claude-code.sh URL CONSIGNE
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

command -v claude >/dev/null || exit 77

# --bare : ni hooks ni plugins du poste, et la clé vient de l'environnement.
ANTHROPIC_BASE_URL="$1" ANTHROPIC_API_KEY=essai \
    ANTHROPIC_SMALL_FAST_MODEL=openweight-small \
    claude -p --bare --no-session-persistence --model openweight-code "$2"
