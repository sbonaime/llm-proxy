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

# --pure : sans le plugin de découverte, qui vise le proxy en service.
opencode run --pure -m essai/openweight-code "$2"
