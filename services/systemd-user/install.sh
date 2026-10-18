#!/usr/bin/env bash
#
# install.sh -- installe llm-proxy en service systemd *utilisateur*, depuis ce
# dépôt : binaire compilé sur place (target/release/llm-proxy), .env du dépôt,
# journal dans logs/.
#
# Linux seulement : systemd n'existe pas ailleurs. Sur Windows, voir
# services/autostart_windows.ps1 ; macOS n'a pas d'unité fournie.
#
# Usage :
#   ./install.sh                       installe, active et démarre
#   ./install.sh --no-start            installe et active, sans démarrer
#   ./install.sh --uninstall           arrête, désactive et retire l'unité
#   ./install.sh --port 8061           impose le port (défaut : PROXY_PORT du .env)
#   ./install.sh --dir /autre/conf     configuration dans un autre répertoire
#   ./install.sh --name llm-proxy-8061 nom d'unité, pour une seconde instance
#
set -euo pipefail

ICI="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$ICI/../.." && pwd)"

NAME="llm-proxy"
START=1
ACTION="install"
PORT=""
DIR="$REPO"

# Sort sur une erreur d'usage ou de plateforme, avec un message explicite.
erreur() {
    echo "ERREUR : $*" >&2
    exit 1
}

while [ $# -gt 0 ]; do
    case "$1" in
        --no-start) START=0 ;;
        --uninstall) ACTION="uninstall" ;;
        --port) PORT="${2:-}"; shift ;;
        --dir) DIR="${2:-}"; shift ;;
        --name) NAME="${2:-}"; shift ;;
        -h|--help)
            sed -n '3,18p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) erreur "argument inconnu ($1). Voir --help." ;;
    esac
    shift
done

[ -n "$NAME" ] || erreur "--name vide."
[ -n "$DIR" ] || erreur "--dir vide."
DIR="$(cd "$DIR" 2>/dev/null && pwd)" || erreur "répertoire introuvable ($DIR)."

UNIT_NAME="$NAME.service"
UNIT_DIR="$HOME/.config/systemd/user"
UNIT_DEST="$UNIT_DIR/$UNIT_NAME"
BIN="$REPO/target/release/llm-proxy"
LOGDIR="$DIR/logs"

# --- Plateforme -------------------------------------------------------------

OS="$(uname -s)"
if [ "$OS" != "Linux" ]; then
    erreur "systemd n'existe que sous Linux (système détecté : $OS).
        Windows : services/autostart_windows.ps1 (tâche planifiée)
        macOS   : aucune unité fournie, lancer target/release/llm-proxy à la main"
fi

command -v systemctl >/dev/null 2>&1 ||
    erreur "systemctl absent : Linux sans systemd, cette unité ne peut pas servir."

SYSTEMD_MAJOR="$(systemctl --version | awk 'NR==1{print $2}')"
if [ "${SYSTEMD_MAJOR:-0}" -lt 240 ]; then
    erreur "systemd $SYSTEMD_MAJOR trop ancien : StandardOutput=append: exige 240."
fi

systemctl --user show-environment >/dev/null 2>&1 ||
    erreur "pas de gestionnaire systemd utilisateur joignable.
        Vérifier : systemctl --user status"

# --- Désinstallation -------------------------------------------------------

if [ "$ACTION" = "uninstall" ]; then
    echo "=== Désinstallation de $UNIT_NAME ==="
    systemctl --user disable --now "$UNIT_NAME" 2>/dev/null || true
    rm -f "$UNIT_DEST"
    systemctl --user daemon-reload
    systemctl --user reset-failed "$UNIT_NAME" 2>/dev/null || true
    echo "Unité retirée : $UNIT_DEST"
    echo "Le binaire, le .env et les journaux restent en place."
    exit 0
fi

# --- Contrôles avant de toucher au service ---------------------------------

[ -x "$BIN" ] || erreur "binaire absent ou non exécutable ($BIN).
        Compiler d'abord : cargo build --release"

[ -f "$DIR/.env" ] || erreur "$DIR/.env absent : le proxy a besoin d'ALBERT_API_KEY."

# Port : l'option l'emporte, sinon le .env, sinon le défaut du binaire (8080).
# Il ne sert qu'à nommer le journal et à vérifier l'écoute : le port réellement
# écouté reste celui du .env, que le binaire lit lui-même.
if [ -z "$PORT" ]; then
    PORT="$(sed -n 's/^PROXY_PORT=//p' "$DIR/.env" | tail -1 | tr -d ' ')"
    PORT="${PORT:-8080}"
fi
case "$PORT" in
    ''|*[!0-9]*) erreur "PROXY_PORT non numérique ($PORT)." ;;
esac

mkdir -p "$UNIT_DIR" "$LOGDIR"

# --- Instances lancées à la main ------------------------------------------
# Un processus détaché laissé par un lancement manuel tiendrait le port et le
# service échouerait à se lier. On l'arrête, sauf s'il appartient déjà à
# l'unité qu'on remplace.
if systemctl --user is-active --quiet "$UNIT_NAME"; then
    echo "Service déjà actif : unité remplacée puis redémarrée."
    RESTART=1
else
    RESTART=0
    STRAY="$(pgrep -f "$BIN" 2>/dev/null | tr '\n' ' ' || true)"
    if [ -n "${STRAY// /}" ]; then
        echo "=== Instance(s) lancée(s) à la main : arrêt ($STRAY) ==="
        # shellcheck disable=SC2086
        kill $STRAY 2>/dev/null || true
        for _ in 1 2 3 4 5; do
            pgrep -f "$BIN" >/dev/null 2>&1 || break
            sleep 1
        done
        if pgrep -f "$BIN" >/dev/null 2>&1; then
            pkill -9 -f "$BIN" || true
        fi
    fi
fi

# --- Installation ----------------------------------------------------------

echo "=== Génération de $UNIT_DEST ==="
WORKDIR_UNIT="${DIR/#$HOME/%h}"
LOGDIR_UNIT="${LOGDIR/#$HOME/%h}"
BIN_UNIT="${BIN/#$HOME/%h}"

sed -e "s|@PORT@|$PORT|g" \
    -e "s|@WORKDIR@|$WORKDIR_UNIT|g" \
    -e "s|@LOGDIR@|$LOGDIR_UNIT|g" \
    -e "s|@BIN@|$BIN_UNIT|g" \
    "$ICI/llm-proxy.service.in" > "$UNIT_DEST.tmp"
install -m 0644 "$UNIT_DEST.tmp" "$UNIT_DEST"
rm -f "$UNIT_DEST.tmp"

systemctl --user daemon-reload

if [ "$START" -eq 1 ]; then
    if [ "$RESTART" -eq 1 ]; then
        systemctl --user restart "$UNIT_NAME"
    else
        systemctl --user enable --now "$UNIT_NAME"
    fi
else
    systemctl --user enable "$UNIT_NAME"
    echo "Unité activée, pas démarrée (--no-start)."
fi

# --- Vérification ---------------------------------------------------------

echo
echo "=== Vérification ==="
sleep 2

if ! systemctl --user is-active --quiet "$UNIT_NAME"; then
    echo "  ✗ service inactif" >&2
    systemctl --user status "$UNIT_NAME" --no-pager -l | sed 's/^/    /' >&2 || true
    echo "    journalctl --user -u $UNIT_NAME -n 30" >&2
    exit 1
fi
echo "  ✓ service actif"

if ss -tln 2>/dev/null | grep -q ":${PORT} "; then
    echo "  ✓ port $PORT en écoute"
else
    echo "  ✗ port $PORT non écouté (PROXY_PORT du .env diffère de $PORT ?)" >&2
    exit 1
fi

if curl -fsS -o /dev/null -m 5 "http://127.0.0.1:${PORT}/status"; then
    echo "  ✓ GET /status répond"
else
    echo "  ✗ GET /status ne répond pas" >&2
    exit 1
fi

if loginctl show-user "$USER" 2>/dev/null | grep -q "Linger=yes"; then
    echo "  ✓ linger actif : le service survit à la déconnexion"
else
    echo "  ATTENTION : linger inactif, le service s'arrêtera à la fermeture de session." >&2
    echo "              loginctl enable-linger $USER" >&2
fi

echo
echo "=== Commandes ==="
echo "  systemctl --user status $UNIT_NAME"
echo "  systemctl --user restart $UNIT_NAME"
echo "  systemctl --user stop $UNIT_NAME"
echo "  tail -F $LOGDIR/llm-proxy-$PORT.log"
