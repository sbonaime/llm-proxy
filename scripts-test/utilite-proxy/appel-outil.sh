#!/usr/bin/env bash
#
# appel-outil.sh -- demande un appel d'outil à chaque modèle, en direct puis
# par le proxy. Dit si la correction du proxy est nécessaire et si le proxy rend
# intact un appel déjà correct.
#
# Usage : appel-outil.sh [MODELE...]
#   MODELE : défaut, tous les modèles de conversation de /v1/models
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

DOSSIER="$(cd "$(dirname "$0")" && pwd)"
RACINE="$(cd "$DOSSIER/../.." && pwd)"
CAS="$DOSSIER/cas/09-appel-outil-xml.json"
PROXY_URL="http://localhost:8080/v1"

# La clé n'est jamais affichée, sa provenance si.
ORIGINE_CLE="l'environnement"
if [ -z "${ALBERT_API_KEY:-}" ] && [ -f "$RACINE/.env" ]; then
    # shellcheck disable=SC1091
    set -a; source "$RACINE/.env"; set +a
    ORIGINE_CLE="$RACINE/.env"
fi
# Clé encodée par ALBERT_API_KEY_CRYPT : le proxy la rend en clair.
if [[ "${ALBERT_API_KEY:-}" == crypt:* ]]; then
    ALBERT_API_KEY="$(cd "$RACINE" && cargo run --quiet -- --key)"
fi
: "${ALBERT_API_URL:?ALBERT_API_URL manque : à poser dans le .env ou dans le shell}"
: "${ALBERT_API_KEY:?ALBERT_API_KEY manque : à poser dans le .env ou dans le shell}"

# Avec une clé refusée, aucun appel direct ne se compare : on s'arrête.
CODE="$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 \
    -H "Authorization: Bearer $ALBERT_API_KEY" "$ALBERT_API_URL/models" || true)"
if [ "$CODE" != "200" ]; then
    echo "Appel direct refusé : HTTP $CODE sur $ALBERT_API_URL/models." >&2
    echo "Vérifier ALBERT_API_KEY, lue dans $ORIGINE_CLE." >&2
    exit 1
fi

REPONSE="$(mktemp)"
trap 'rm -f "$REPONSE"' EXIT

# Envoie le cas à une adresse et rend l'appel d'outil reçu, nom et arguments.
# Rien si l'appel manque ou si le contenu porte encore du XML.
appel_outil() {
    local adresse="$1"
    shift
    curl -s -o "$REPONSE" --max-time 120 -X POST "$adresse/chat/completions" \
        -H "Content-Type: application/json" "$@" \
        -d "$(sed "s/MODELE/$MODELE/" "$CAS")"
    jq -cS '.choices[0]
        | select(.finish_reason == "tool_calls")
        | select((.message.content // "") | contains("<tool_call>") | not)
        | .message.tool_calls[0].function
        | {name, arguments: (.arguments | fromjson)}' "$REPONSE" 2> /dev/null || true
}

# openweight-ocr porte le type d'un modèle de conversation sans en être un.
if [ $# -eq 0 ]; then
    mapfile -t modeles < <(curl -s --max-time 10 "$PROXY_URL/models" | jq -r '.data[]
        | select(.model_type == "text-generation" or .model_type == "image-text-to-text")
        | select(.id | test("ocr") | not) | .id')
    set -- "${modeles[@]}"
fi
[ $# -gt 0 ] || { echo "ÉCHEC : aucun modèle sur $PROXY_URL/models" >&2; exit 1; }

echo "Demande un appel d'outil à $# modèle(s), en direct puis par le proxy,"
echo "et dit si la correction des appels d'outil écrits en XML est nécessaire."
echo "Durée : quelques secondes par modèle, 2 minutes au plus pour chacun."
echo "Clé Albert lue dans $ORIGINE_CLE."
echo

ECHECS=0
UTILES=0
INTACTS=0
CORRECTS=0
for MODELE in "$@"; do
    direct="$(appel_outil "$ALBERT_API_URL" -H "Authorization: Bearer $ALBERT_API_KEY")"
    proxy="$(appel_outil "$PROXY_URL")"
    if [ -n "$direct" ]; then
        CORRECTS=$((CORRECTS + 1))
    fi

    if [ -z "$direct" ] && [ -n "$proxy" ]; then
        verdict="correction nécessaire : le proxy rend l'appel d'outil qu'Albert ne rend pas"
        UTILES=$((UTILES + 1))
    elif [ -z "$direct" ]; then
        verdict="correction sans effet : pas d'appel d'outil, ni en direct ni par le proxy"
    elif [ "$direct" = "$proxy" ]; then
        verdict="correction inutile sur cette requête : Albert rend déjà l'appel, le proxy le rend intact"
        INTACTS=$((INTACTS + 1))
    else
        verdict="ÉCHEC, direct $direct, proxy ${proxy:-rien}"
        ECHECS=$((ECHECS + 1))
    fi
    printf '%-18s %s\n' "$MODELE" "$verdict"
done

NOTE="inutile sur cette requête"
[ "$UTILES" -eq 0 ] || NOTE="nécessaire"
echo
echo "Utilité : $UTILES/$#, correction des appels d'outil écrits en XML $NOTE"
echo "Intact  : $INTACTS/$CORRECTS"
echo "Limite : une requête courte, sans streaming, une passe. Ne juge ni les autres"
echo "corrections ni le proxy entier. Plusieurs passes : mesurer.sh."
[ "$ECHECS" -eq 0 ]
