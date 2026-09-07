#!/usr/bin/env bash
# Régénère les PNG à partir des SVG, via Chrome sans interface.
# Les PNG ne sont jamais retouchés à la main : ce script fait foi.
set -euo pipefail

cd "$(dirname "$0")"
chrome=$(command -v google-chrome || command -v chromium || command -v chromium-browser)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Hauteur déduite du viewBox, pour que le bandeau ne soit pas écrasé.
hauteur_pour() {
    local svg=$1 largeur=$2
    sed -n 's/.*viewBox="[-0-9.]* [-0-9.]* \([0-9.]*\) \([0-9.]*\)".*/\1 \2/p' "$svg" \
        | head -1 | awk -v l="$largeur" '{printf "%d", l * $2 / $1 + 0.5}'
}

rendre() {
    local svg=$1 largeur=$2 sortie=$3
    local hauteur; hauteur=$(hauteur_pour "$svg" "$largeur")
    printf '<style>html,body{margin:0}img{width:%spx;height:%spx;display:block}</style><img src="%s">' \
        "$largeur" "$hauteur" "$PWD/$svg" > "$tmp/page.html"
    "$chrome" --headless --disable-gpu --no-sandbox --hide-scrollbars \
        --default-background-color=00000000 --virtual-time-budget=3000 \
        --window-size="$largeur,$hauteur" --screenshot="$sortie" "file://$tmp/page.html" 2>/dev/null
    echo "$sortie"
}

# lot <dossier> <largeurs...>
lot() {
    local dossier=$1; shift
    local svg largeur
    for svg in "$dossier"/*.svg; do
        [ -e "$svg" ] || continue
        for largeur in "$@"; do rendre "$svg" "$largeur" "${svg%.svg}-$largeur.png"; done
    done
}

lot favicon 128 64 48 32 16
lot echange 512 256 128
lot oblique 512 256 128

# pistes/ ne contient que des esquisses : les planches suffisent.
