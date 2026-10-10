#!/usr/bin/env bash
#
# goose.sh -- un tour de Goose sur le proxy d'essai, pour clients.sh.
# Réglages de docs/clients/goose.md, l'URL passée par l'environnement.
#
# Usage : goose.sh URL CONSIGNE
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

command -v goose >/dev/null || exit 77

OPENAI_BASE_URL="$1" OPENAI_API_KEY=essai \
    goose run --no-session --provider openai --model openweight-code -t "$2"
