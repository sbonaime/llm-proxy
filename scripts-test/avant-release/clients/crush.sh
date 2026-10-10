#!/usr/bin/env bash
#
# crush.sh -- un tour de Crush sur le proxy d'essai, pour clients.sh.
# Provider de docs/clients/crush.md, déclaré dans un crushrc de projet.
#
# Usage : crush.sh URL CONSIGNE
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

command -v crush >/dev/null || exit 77

cat > crushrc <<EOF
provider add essai --name "Proxy d'essai" --type lmstudio \\
    --base-url "$1/v1" --api-key "none"
permissions allow view ls
EOF

# Config globale écartée : son provider interrogerait le proxy en service.
XDG_CONFIG_HOME="$PWD/config" \
    crush run -q -m essai/openweight-code --small-model essai/openweight-small "$2"
