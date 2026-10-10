#!/usr/bin/env bash
#
# fumee.sh -- contrôles rapides d'un proxy installé, contre l'Albert réel.
# À passer après l'installation du binaire d'une release. Consomme moins de
# cent jetons : un chat d'un message, un embeddings, un rerank.
#
# Usage : fumee.sh [URL] [VERSION]
#   URL     : défaut http://127.0.0.1:8080
#   VERSION : défaut, celle de Cargo.toml du dépôt
#
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
set -euo pipefail

RACINE="$(cd "$(dirname "$0")/../.." && pwd)"
URL="${1:-http://127.0.0.1:8080}"
VERSION="${2:-$(grep -m1 '^version' "$RACINE/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')}"
CORPS="$(mktemp)"
trap 'rm -f "$CORPS"' EXIT

# Appelle l'URL, garde le corps dans $CORPS et rend le statut HTTP.
appeler() {
    curl -s -o "$CORPS" -w '%{http_code}' "$@"
}

# Arrête le script avec le nom du contrôle en échec.
echec() {
    echo "ÉCHEC : $1" >&2
    head -c 300 "$CORPS" >&2 || true
    echo >&2
    exit 1
}

# Vérifie le statut attendu puis, si fourni, une expression Python sur le JSON `d`.
controler() {
    local nom="$1" attendu="$2" statut="$3" expression="${4:-}"
    [ "$statut" = "$attendu" ] || echec "$nom (HTTP $statut, attendu $attendu)"
    if [ -n "$expression" ]; then
        python3 -c "import json,sys; d=json.load(open(sys.argv[1])); sys.exit(0 if ($expression) else 1)" "$CORPS" \
            || echec "$nom"
    fi
    echo "ok  $nom"
}

echo "Fumée sur $URL, version attendue $VERSION"
echo "Contrôle un proxy installé : version, pages, modèles, chat, embeddings, rerank."
echo "Durée : environ 10 secondes."

controler "/status et version" 200 "$(appeler "$URL/status")" "d['proxy']['version'] == '$VERSION'"
# compte_depuis n'existe que si le proxy reprend etat.json, donc sous
# ETAT_PERSISTANT=true. Sinon les cumuls partent du démarrage et le champ est nul.
controler "compte_depuis accordé à ETAT_PERSISTANT" 200 "$(appeler "$URL/status")" \
    "bool(d.get('compte_depuis')) == d['config']['etat_persistant']"

statut="$(appeler "$URL/")"
[ "$statut" = 200 ] && grep -q 'id="vue-bilan"' "$CORPS" || echec "page d'état avec la vue bilan"
echo "ok  page d'état avec la vue bilan"

controler "/v1/models" 200 "$(appeler "$URL/v1/models")" \
    "d['data'] and d['data'][0].get('model_type') in ('text-generation', 'image-text-to-text') \
     and any('bge-m3' in m.get('aliases', []) and not m['id'].startswith('anthropic-albert/') for m in d['data'])"
PREMIER="$(python3 -c "import json,sys; print(json.load(open(sys.argv[1]))['data'][0]['id'])" "$CORPS")"

controler "chat sur $PREMIER" 200 "$(appeler "$URL/v1/chat/completions" -H 'Content-Type: application/json' \
    -d "{\"model\":\"$PREMIER\",\"messages\":[{\"role\":\"user\",\"content\":\"Réponds OK.\"}],\"max_tokens\":5}")" \
    "d.get('choices')"

controler "embeddings bge-m3" 200 "$(appeler "$URL/v1/embeddings" -H 'Content-Type: application/json' \
    -d '{"model":"bge-m3","input":"bonjour"}')" \
    "d['usage']['prompt_tokens'] > 0"

controler "rerank openweight-rerank" 200 "$(appeler "$URL/v1/rerank" -H 'Content-Type: application/json' \
    -d '{"model":"openweight-rerank","query":"capitale","documents":["Paris est la capitale.","Le chat dort."]}')" \
    "d.get('results')"

controler "collections" 200 "$(appeler "$URL/v1/collections?limit=1")"
controler "collections refusées à une page web" 403 "$(appeler "$URL/v1/collections?limit=1" -H 'Origin: https://exemple.fr')"
controler "route hors table" 404 "$(appeler "$URL/v1/ocr")"

echo "Fumée passée."
