#!/usr/bin/env bash
#
# install.sh -- installe llm-proxy en service systemd utilisateur, depuis ce
# dépôt : binaire target/release/llm-proxy, .env du dépôt, journal dans journald.
# Voir --help pour les options.
#
set -euo pipefail

ICI="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$ICI/../.." && pwd)"

NAME="llm-proxy-git"
START=1
ACTION="install"
DIR="$REPO"

# Marqueur présent dans les unités que ce script écrit : il permet de refuser
# d'écraser, ou de retirer, un fichier posé par un autre script ou à la main.
MARQUEUR="Généré par services/systemd-user/install.sh"

# Affiche l'aide. Texte figé ici plutôt que lu dans l'en-tête du script : la
# sortie ne dépend alors plus du numéro de ligne du bloc de commentaires.
usage() {
    cat <<'FIN'
install.sh -- installe llm-proxy en service systemd utilisateur, depuis ce dépôt.

Binaire : target/release/llm-proxy, compilé sur place.
Configuration : le .env du répertoire de travail, que le binaire lit lui-même.
Journal : journald, à lire avec journalctl --user -u <unité>.

Options :
  (aucune)                          installe, active et démarre
  --no-start                        installe et active, sans démarrer
  --uninstall                       arrête, désactive et retire l'unité
  --dir /autre/conf                 configuration dans un autre répertoire
  --name mon-unite                  nom d'unité, pour une instance d'essai
  -h, --help                        affiche cette aide

L'unité s'appelle llm-proxy-git.service par défaut, et non llm-proxy.service,
pour ne pas écraser celle de services/service_linux.sh. Le script refuse aussi
de retirer ou d'écraser une unité qu'il n'a pas écrite.

Linux seulement : systemd n'existe pas ailleurs. Sur Windows, voir
services/autostart_windows.ps1 ; macOS n'a pas d'unité fournie.

Code de sortie : 0 si tout est en place, 1 au premier contrôle en échec.
FIN
}

# Sort sur une erreur d'usage ou de plateforme, avec un message explicite.
erreur() {
    echo "ERREUR : $*" >&2
    exit 1
}

# Lit une clé du .env sans charger le fichier : il contient la clé d'API, on ne
# l'exporte donc pas dans l'environnement et on ne l'affiche jamais.
valeur_env() {
    sed -n "s/^$1=//p" "$DIR/.env" 2>/dev/null | tail -1 | tr -d '[:space:]"'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --no-start) START=0 ;;
        --uninstall) ACTION="uninstall" ;;
        --dir) DIR="${2:-}"; shift ;;
        --name) NAME="${2:-}"; shift ;;
        -h|--help) usage; exit 0 ;;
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

# --- Plateforme -------------------------------------------------------------

OS="$(uname -s)"
if [ "$OS" != "Linux" ]; then
    erreur "systemd n'existe que sous Linux (système détecté : $OS).
        Windows : services/autostart_windows.ps1 (tâche planifiée)
        macOS   : aucune unité fournie, lancer target/release/llm-proxy à la main"
fi

command -v systemctl >/dev/null 2>&1 ||
    erreur "systemctl absent : Linux sans systemd, cette unité ne peut pas servir."

systemctl --user show-environment >/dev/null 2>&1 ||
    erreur "pas de gestionnaire systemd utilisateur joignable.
        Vérifier : systemctl --user status"

# --- Propriété de l'unité ---------------------------------------------------

# Contrôlé avant toute action, désinstallation comprise : une unité étrangère au
# même nom ne doit être ni écrasée ni retirée en silence. Elle vient peut-être de
# services/service_linux.sh, qui utilise llm-proxy.service.
if [ -f "$UNIT_DEST" ] && ! grep -qF "$MARQUEUR" "$UNIT_DEST"; then
    erreur "$UNIT_DEST existe et n'a pas été écrit par ce script.
        Il appartient probablement à services/service_linux.sh.
        Choisir un autre nom avec --name, ou retirer ce fichier à la main."
fi

# --- Désinstallation -------------------------------------------------------

if [ "$ACTION" = "uninstall" ]; then
    echo "=== Désinstallation de $UNIT_NAME ==="
    systemctl --user disable --now "$UNIT_NAME" 2>/dev/null || true
    rm -f "$UNIT_DEST"
    systemctl --user daemon-reload
    systemctl --user reset-failed "$UNIT_NAME" 2>/dev/null || true
    echo "Unité retirée : $UNIT_DEST"
    echo "Le binaire et le .env restent en place."
    exit 0
fi

# --- Contrôles avant de toucher au service ---------------------------------

[ -x "$BIN" ] || erreur "binaire absent ou non exécutable ($BIN).
        Compiler d'abord : cargo build --release"

[ -f "$DIR/.env" ] || erreur "$DIR/.env absent : le proxy a besoin d'ALBERT_API_KEY."

# Port et état de la page d'état : lus pour vérifier, jamais imposés. Seul le
# .env fait foi, puisque c'est le binaire qui l'ouvre par dotenvy.
PORT="$(valeur_env PROXY_PORT)"
PORT="${PORT:-8080}"
case "$PORT" in
    ''|*[!0-9]*) erreur "PROXY_PORT non numérique dans $DIR/.env ($PORT)." ;;
esac
STATUS="$(valeur_env STATUS_ENABLED)"

mkdir -p "$UNIT_DIR"

# Port déjà tenu : on le signale et on s'arrête, sans tuer de processus. Une
# instance arrêtée par ce script sortirait en 0 et Restart=on-failure ne la
# relancerait pas.
if [ "$START" -eq 1 ] && ! systemctl --user is-active --quiet "$UNIT_NAME"; then
    if ss -tln 2>/dev/null | grep -q ":$PORT "; then
        echo "Port $PORT déjà en écoute :" >&2
        ss -tlnp 2>/dev/null | grep ":$PORT " | sed 's/^/    /' >&2 || true
        erreur "un autre processus tient le port $PORT.
        L'arrêter avant d'installer : systemctl --user stop llm-proxy.service
        (service_linux.sh), autre instance, ou le processus affiché ci-dessus."
    fi
fi

# --- Installation ----------------------------------------------------------

RESTART=0
if systemctl --user is-active --quiet "$UNIT_NAME"; then
    echo "Service déjà actif : unité régénérée puis redémarrée."
    RESTART=1
fi

echo "=== Génération de $UNIT_DEST ==="
WORKDIR_UNIT="${DIR/#$HOME/%h}"
BIN_UNIT="${BIN/#$HOME/%h}"

sed -e "s|@WORKDIR@|$WORKDIR_UNIT|g" \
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

# Contrôle le service qui vient de démarrer : actif, port du .env en écoute,
# page d'état si elle est annoncée, linger. Sort en erreur au premier échec.
verifier() {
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
        echo "  ✗ port $PORT non écouté (PROXY_PORT de $DIR/.env ?)" >&2
        exit 1
    fi

    # /status n'existe que si STATUS_ENABLED=true dans le .env. Le réglage
    # status_enabled vaut false par défaut dans la configuration du binaire :
    # sans lui, l'appel renvoie 404, on ne teste donc la page que lorsqu'elle
    # est annoncée.
    case "$STATUS" in
        true|TRUE|True|1|yes|on)
            if command -v curl >/dev/null 2>&1 &&
               curl -fsS -o /dev/null -m 5 "http://127.0.0.1:${PORT}/status"; then
                echo "  ✓ GET /status répond (STATUS_ENABLED=$STATUS)"
            else
                echo "  ✗ GET /status ne répond pas (STATUS_ENABLED=$STATUS)" >&2
                exit 1
            fi
            ;;
        *)
            echo "  - GET /status non testé : STATUS_ENABLED absent ou false dans le .env"
            ;;
    esac

    if loginctl show-user "$USER" 2>/dev/null | grep -q "Linger=yes"; then
        echo "  ✓ linger actif : le service survit à la déconnexion"
    else
        echo "  ATTENTION : linger inactif, le service s'arrêtera à la fermeture de session." >&2
        echo "              loginctl enable-linger $USER" >&2
    fi
}

if [ "$START" -eq 1 ]; then
    verifier
fi

echo
echo "=== Commandes ==="
echo "  systemctl --user status $UNIT_NAME"
echo "  systemctl --user restart $UNIT_NAME"
echo "  systemctl --user stop $UNIT_NAME"
echo "  journalctl --user -u $UNIT_NAME -f"
