#!/usr/bin/env bash
#
# opencode.sh -- un tour d'OpenCode sur le proxy d'essai, pour clients.sh.
# Provider de docs/clients/opencode.md, déclaré dans un opencode.json de projet.
#
# Usage : opencode.sh URL CONSIGNE
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

command -v opencode >/dev/null || exit 77

cat > opencode.json <<EOF
{
  "provider": {
    "essai": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "essai",
      "options": { "baseURL": "$1/v1", "apiKey": "essai" },
      "models": { "openweight-code": { "name": "openweight-code" } }
    }
  },
  "model": "essai/openweight-code",
  "small_model": "essai/openweight-code"
}
EOF

# --standalone : un serveur à lui, qui lit l'opencode.json de ce dossier.
# OpenCode 2 n'a plus --pure.
opencode run --standalone -m essai/openweight-code "$2"
