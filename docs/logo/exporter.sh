#!/usr/bin/env bash
# Régénère les PNG du logo à partir des SVG, via Chrome sans interface.
set -euo pipefail

cd "$(dirname "$0")"
chrome=$(command -v google-chrome || command -v chromium || command -v chromium-browser)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

exporter() {
    local svg=$1 taille=$2 sortie=$3
    printf '<style>html,body{margin:0}img{width:%spx;height:%spx;display:block}</style><img src="%s">' \
        "$taille" "$taille" "$PWD/$svg" > "$tmp/page.html"
    "$chrome" --headless --disable-gpu --no-sandbox --hide-scrollbars \
        --default-background-color=00000000 --virtual-time-budget=3000 \
        --window-size="$taille,$taille" --screenshot="$sortie" "file://$tmp/page.html" 2>/dev/null
    echo "$sortie"
}

for t in 512 256 128; do exporter llm-proxy.svg "$t" "llm-proxy-$t.png"; done
for t in 512 256; do exporter llm-proxy-sombre.svg "$t" "llm-proxy-sombre-$t.png"; done
exporter llm-proxy-mono.svg 256 llm-proxy-mono-256.png
for t in 128 64 48 32 16; do
    exporter favicon.svg "$t" "favicon-$t.png"
    exporter favicon-albert.svg "$t" "favicon-albert-$t.png"
done
