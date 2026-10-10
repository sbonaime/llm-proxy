#!/usr/bin/env bash
#
# clients.sh -- vérifie avec les clients du poste qu'un appel à un outil
# inconnu du client lui parvient et qu'il poursuit son tour.
# À passer avant chaque release. N'appelle ni Albert ni le proxy en service :
# le script lance un faux Albert et un proxy d'essai sur deux ports à lui.
#
# Un script par client dans scripts-test/avant-release/clients/, du nom de sa page dans
# docs/clients/. Il reçoit l'URL du proxy d'essai et la consigne, tourne dans
# un dossier vide et sort en 77 si le client n'est pas installé.
#
# Usage : clients.sh [BINAIRE] [CLIENT...]
#   BINAIRE : défaut target/release/llm-proxy
#   CLIENT  : défaut, tous les clients qui ont un script
#
# Auteur : O. Booklage
# Date : Octobre 2026
# Licence : MIT
#
set -euo pipefail

RACINE="$(cd "$(dirname "$0")/../.." && pwd)"
BINAIRE="$(realpath "${1:-$RACINE/target/release/llm-proxy}")"
shift || true
PORT_ALBERT="${PORT_ALBERT:-8091}"
PORT_PROXY="${PORT_PROXY:-8092}"
URL="http://127.0.0.1:$PORT_PROXY"
CONSIGNE="Lis le fichier notes.txt puis dis ce qu'il contient."
DELAI_CLIENT=120

TRAVAIL="$(mktemp -d)"
JOURNAL="$TRAVAIL/journal"
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$TRAVAIL"' EXIT

# Attend dix secondes au plus qu'une adresse réponde.
attendre() {
    for _ in $(seq 50); do
        curl -s -o /dev/null "$1" && return 0
        sleep 0.2
    done
    echo "ÉCHEC : pas de réponse sur $1" >&2
    return 1
}

python3 "$RACINE/scripts-test/avant-release/clients/faux-albert.py" "$PORT_ALBERT" "$JOURNAL" &
# Avant le proxy, qui lit modèles et plafonds à son démarrage.
attendre "http://127.0.0.1:$PORT_ALBERT/v1/models"

# Le proxy lit son .env dans le dossier courant et y pose ses fichiers d'état.
mkdir "$TRAVAIL/proxy"
printf '%s\n' "ALBERT_API_KEY=essai" "ALBERT_API_URL=http://127.0.0.1:$PORT_ALBERT/v1" \
    "PROXY_PORT=$PORT_PROXY" > "$TRAVAIL/proxy/.env"
( cd "$TRAVAIL/proxy" && exec "$BINAIRE" ) > "$TRAVAIL/proxy.log" 2>&1 &
attendre "$URL/v1/models" || { cat "$TRAVAIL/proxy.log" >&2; exit 1; }
echo "Clients sur $BINAIRE"
echo "Lance chaque client du poste contre un faux Albert : il doit recevoir un"
echo "appel à un outil inconnu et poursuivre son tour."
echo "Durée : $DELAI_CLIENT secondes au plus par client."

VERIFIES=0
ECHECS=0

# Compte l'échec et montre la fin de la sortie du client.
echec() {
    echo "ÉCHEC : $1" >&2
    tail -n 15 "$TRAVAIL/$nom.log" >&2
    ECHECS=$((ECHECS + 1))
}

for script in "$RACINE"/scripts-test/avant-release/clients/*.sh; do
    nom="$(basename "$script" .sh)"
    [ $# -eq 0 ] || [[ " $* " == *" $nom "* ]] || continue

    mkdir "$TRAVAIL/$nom"
    echo "Le ciel est bleu." > "$TRAVAIL/$nom/notes.txt"
    : > "$JOURNAL"
    code=0
    ( cd "$TRAVAIL/$nom" && timeout "$DELAI_CLIENT" "$script" "$URL" "$CONSIGNE" ) \
        > "$TRAVAIL/$nom.log" 2>&1 < /dev/null || code=$?

    if [ "$code" = 77 ]; then
        echo "--  $nom : absent du poste"
        continue
    fi
    VERIFIES=$((VERIFIES + 1))
    if grep -qx suite "$JOURNAL"; then
        echo "ok  $nom"
    elif grep -qx appel "$JOURNAL"; then
        echec "$nom : l'appel d'un outil inconnu est resté sans suite (code $code)"
    else
        echec "$nom : aucune requête avec ses outils (code $code)"
    fi
done

[ "$VERIFIES" -gt 0 ] || { echo "ÉCHEC : aucun client vérifié" >&2; exit 1; }
[ "$ECHECS" -eq 0 ] || exit 1
echo "Clients passés."
