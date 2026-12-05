#!/usr/bin/env bash
#
# remise-cache.sh -- mesure la part des jetons en cache qu'Albert retire de son
# compte TPM. Envoie en direct la même grosse requête en boucle et lit le coût
# de chaque appel dans les en-têtes x-ratelimit, présents depuis Albert 0.9.1.
# Compte aussi les blocs d'usage d'une réponse en flux.
#
# Usage : remise-cache.sh [MODELE] [LIGNES]
#   MODELE : défaut gemma-4-31b-it, qui trouve son cache un appel sur deux
#            (deepseek-v4-flash, plus rarement, mesuré le 2026-11-02)
#   LIGNES : taille du texte envoyé, défaut 3300 (environ 60 000 jetons)
#
# Attention : remplit le TPM du modèle pour toutes les clés du compte Albert
# pendant une minute au plus.
#
# Auteur : O. Booklage
# Date : Novembre 2026
# Licence : MIT
#
set -euo pipefail

DOSSIER="$(cd "$(dirname "$0")" && pwd)"
RACINE="$(cd "$DOSSIER/../.." && pwd)"
MODELE="${1:-gemma-4-31b-it}"
LIGNES="${2:-3300}"
APPELS_MAX=25
# La fenêtre TPM d'Albert est fixe : toute la boucle doit tenir dans la minute.
DUREE_MAX=55

if [ -z "${ALBERT_API_KEY:-}" ] && [ -f "$RACINE/.env" ]; then
    # shellcheck disable=SC1091
    set -a; source "$RACINE/.env"; set +a
fi
# Clé encodée par ALBERT_API_KEY_CRYPT : le proxy la rend en clair.
if [[ "${ALBERT_API_KEY:-}" == crypt:* ]]; then
    ALBERT_API_KEY="$(cd "$RACINE" && cargo run --quiet -- --key)"
fi
: "${ALBERT_API_KEY:?ALBERT_API_KEY manque : à poser dans le .env ou dans le shell}"
URL="${ALBERT_API_URL:-https://albert.api.etalab.gouv.fr/v1}"

TRAVAIL="$(mktemp -d)"
trap 'rm -rf "$TRAVAIL"' EXIT

# Les en-têtes de quota d'une réponse, sur une ligne.
quotas() {
    grep -i '^x-ratelimit' "$1" | tr -d '\r' | paste -sd ' ' || true
}

# Envoie un corps JSON à /chat/completions et rend le code HTTP.
envoyer() {
    curl -s --max-time 120 -o "$TRAVAIL/corps" -D "$TRAVAIL/entetes" -w '%{http_code}' \
        "$URL/chat/completions" -H "Authorization: Bearer $ALBERT_API_KEY" \
        -H "Content-Type: application/json" -d @"$1"
}

# La valeur d'un en-tête de la dernière réponse, "-" s'il manque.
entete() {
    local valeur
    valeur="$(grep -i "^$1:" "$TRAVAIL/entetes" | tr -d '\r' | awk '{print $2}' | tail -1 || true)"
    echo "${valeur:--}"
}

# Les blocs d'usage de la dernière réponse en flux, un par ligne.
usages() {
    sed -n 's/^data: {/{/p' "$TRAVAIL/corps" | jq -c 'select(.usage != null) | .usage'
}

# La remise lue sur chaque appel servi par le cache et suivi d'un autre, une
# par ligne. Son coût est l'écart entre le reste annoncé avant lui et celui
# annoncé au suivant : le contrôle avant l'envoi compte la même entrée pour
# les deux et s'annule.
remises() {
    awk -v e="${entrees[*]}" -v s="${sorties[*]}" -v c="${caches[*]}" \
        -v r="${restes[*]}" 'BEGIN {
        n = split(e, E, " ")
        split(s, S, " ")
        split(c, C, " ")
        split(r, R, " ")
        for (i = 1; i < n; i++) {
            if (C[i] > 0 && R[i] != "-" && R[i + 1] != "-") {
                cout = R[i] - R[i + 1]
                printf "%.2f\n", (E[i] + S[i] - cout) / C[i]
            }
        }
    }'
}

# --fail : sans lui, un 404 passait pour un compte sans limites.
echo "== /v1/me"
curl -sf --max-time 15 "$URL/me" -H "Authorization: Bearer $ALBERT_API_KEY" \
    | jq -c '{limites: (.limits | length), budget: has("budget"), organisation: .organization_id}' \
    || echo "réponse illisible"

echo "== Flux : blocs d'usage (deux avant la 0.9.1)"
jq -n --arg m "$MODELE" '{model: $m, max_tokens: 5, stream: true,
    stream_options: {include_usage: true},
    messages: [{role: "user", content: "Dis bonjour."}]}' > "$TRAVAIL/flux.json"
envoyer "$TRAVAIL/flux.json" > /dev/null
usages
echo "En-têtes de quota : $(quotas "$TRAVAIL/entetes")"

echo "Attente de 61 s : la mesure part d'une fenêtre TPM neuve."
sleep 61

# Première ligne propre à ce lancement : le premier appel ne trouve rien en cache.
{
    echo "Mesure $(date +%s%N) : lisez ce relevé puis répondez OK."
    seq -f 'Ligne %05.0f : contrôle du portillon, aucune anomalie signalée.' "$LIGNES"
} > "$TRAVAIL/texte.txt"
# En flux : avant la 0.9.1, seul le bloc d'usage de vLLM rapporte le cache.
jq -n --arg m "$MODELE" --rawfile t "$TRAVAIL/texte.txt" \
    '{model: $m, max_tokens: 1, temperature: 0, stream: true,
      stream_options: {include_usage: true},
      messages: [{role: "user", content: $t}]}' > "$TRAVAIL/requete.json"

echo "== Requête identique en boucle"
printf '%3s %4s %5s %8s %6s %8s %8s\n' n s http entrée sortie cache reste
debut=$SECONDS
entrees=()
sorties=()
caches=()
restes=()
limite=-
for n in $(seq "$APPELS_MAX"); do
    [ $((SECONDS - debut)) -lt "$DUREE_MAX" ] || break
    code="$(envoyer "$TRAVAIL/requete.json")"
    reste="$(entete x-ratelimit-remaining-tokens)"
    if [ "$code" != 200 ]; then
        printf '%3d %4d %5s %8s %6s %8s %8s\n' "$n" $((SECONDS - debut)) "$code" - - - "$reste"
        echo "Corps : $(jq -c . "$TRAVAIL/corps" 2> /dev/null || cat "$TRAVAIL/corps")"
        [ "$code" = 429 ] || exit 1
        break
    fi
    [ "$n" -gt 1 ] || limite="$(entete x-ratelimit-limit-tokens)"
    # Le dernier bloc d'usage non nul : celui qu'Albert compte.
    usage="$(usages | jq -s 'map(select(.prompt_tokens > 0)) | last // {}')"
    entrees+=("$(jq '.prompt_tokens // 0' <<< "$usage")")
    sorties+=("$(jq '.completion_tokens // 0' <<< "$usage")")
    caches+=("$(usages | jq -s 'map(.prompt_tokens_details.cached_tokens // 0) | max // 0')")
    restes+=("$reste")
    printf '%3d %4d %5s %8d %6d %8d %8s\n' "$n" $((SECONDS - debut)) "$code" \
        "${entrees[-1]}" "${sorties[-1]}" "${caches[-1]}" "$reste"
    # Deux remises lues suffisent : inutile de remplir le TPM jusqu'au refus.
    [ "$(remises | wc -l)" -lt 2 ] || break
done

if [ "${#restes[@]}" -eq 0 ] || [ "${restes[0]}" = - ]; then
    echo "Pas d'en-tête x-ratelimit : mesure impossible (Albert avant sa 0.9.1 ?)."
    exit 1
fi
# Au premier appel la fenêtre est vide : son reste ne retire que le contrôle.
echo "Contrôle avant l'envoi : $((limite - restes[0])) jetons par appel, plafond $limite."
lues="$(remises | paste -sd ' ')"
if [ -z "$lues" ]; then
    echo "Aucun appel servi par le cache puis suivi d'un autre : refaire."
    exit 1
fi
echo "Remise lue : $lues."
echo "Repères : 0 = cache compté en entier (avant la 0.9.1), 0,8 = défaut du"
echo "code amont, 1 = cache hors limites. Un autre client sur ce modèle pendant"
echo "la mesure fausse le coût : deux valeurs qui diffèrent le trahissent."
