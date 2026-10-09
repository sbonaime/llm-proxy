#!/usr/bin/env bash
#
# jcode.sh -- un tour de jcode sur le proxy d'essai, pour clients.sh.
# Variables de docs/clients/jcode.md, passées par l'environnement.
#
# Usage : jcode.sh URL CONSIGNE
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

command -v jcode >/dev/null || exit 77

JCODE_OPENAI_COMPAT_API_BASE="$1/v1" OPENAI_COMPAT_API_KEY=none \
    jcode run --quiet --no-update -p openai-compatible -m openweight-code "$2"
