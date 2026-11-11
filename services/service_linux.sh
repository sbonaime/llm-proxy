#!/usr/bin/env bash
#
# service_linux.sh -- installe un binaire llm-proxy en service systemd user :
# arrêt / mise à jour / redémarrage si le service existe déjà, proposition
# d'installation sinon.
#
# Il installe le binaire qu'on lui donne : celui de l'archive de release, ou
# celui d'une compilation locale.
#
# Usage : ./service_linux.sh [chemin du binaire]
#         défaut : le llm-proxy posé à côté du script
#
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
set -euo pipefail

ICI="$(cd "$(dirname "$0")" && pwd)"

# Le chemin donné en argument est relatif au répertoire de l'appelant : le
# rendre absolu avant de se déplacer, sinon il serait cherché dans services/.
BIN_ARG="${1:-}"
if [ -n "$BIN_ARG" ] && [ -e "$BIN_ARG" ]; then
    BIN_ARG="$(cd "$(dirname "$BIN_ARG")" && pwd)/$(basename "$BIN_ARG")"
fi

cd "$ICI"

SERVICE_NAME="llm-proxy.service"
SERVICE_DIR="$HOME/.config/systemd/user"
SERVICE_FILE="$SERVICE_DIR/$SERVICE_NAME"
SHARE_DIR="$HOME/.local/share/llm-proxy"
BIN_DIR="$HOME/.local/bin"
BIN_DEST="$BIN_DIR/llm-proxy"
BIN_SRC="${BIN_ARG:-$ICI/llm-proxy}"

if [ ! -f "$BIN_SRC" ]; then
    echo "ERREUR : binaire introuvable ($BIN_SRC)." >&2
    echo "        Poser le llm-proxy de l'archive de release à côté de ce" >&2
    echo "        script ou donner son chemin en argument." >&2
    exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
    x86_64)  ARCH_PATTERN="x86-64" ;;
    aarch64) ARCH_PATTERN="ARM aarch64" ;;
    *)
        echo "ERREUR : architecture non prise en charge par ce script ($ARCH)." >&2
        exit 1
        ;;
esac

echo "=== Binaire à installer : $BIN_SRC ==="

# Garde-fou : le binaire doit correspondre à l'architecture de la machine
# (évite d'installer l'archive d'une autre cible, cf. releases.sh pour le même
# contrôle sur l'ARM64).
FILETYPE=$(file -b "$BIN_SRC")
case "$FILETYPE" in
    *"$ARCH_PATTERN"*) : ;;
    *)
        echo "ERREUR : le binaire ($FILETYPE) ne correspond pas" \
            "à l'architecture de la machine ($ARCH)." >&2
        exit 1
        ;;
esac

service_existe() {
    systemctl --user list-unit-files --no-legend "$SERVICE_NAME" 2>/dev/null \
        | grep -q "$SERVICE_NAME"
}

if service_existe; then
    echo "=== Service $SERVICE_NAME détecté : mise à jour ==="

    echo "-- Arrêt du service --"
    systemctl --user stop "$SERVICE_NAME"

    echo "-- Copie du binaire vers $BIN_DEST --"
    mkdir -p "$BIN_DIR"
    cp "$BIN_SRC" "$BIN_DEST"
    chmod +x "$BIN_DEST"

    echo "-- Redémarrage du service --"
    systemctl --user start "$SERVICE_NAME"

    echo
    systemctl --user status "$SERVICE_NAME" --no-pager
else
    echo "=== Aucun service $SERVICE_NAME installé ==="
    read -rp "Installer et démarrer le service maintenant ? [o/N] " reponse
    # Espaces retirés : la réponse peut en porter, au clavier comme par une
    # redirection et les motifs ci-dessous sont exacts.
    reponse="$(printf '%s' "$reponse" | tr -d '[:space:]')"
    case "$reponse" in
        o|O|oui|Oui|OUI)
            echo "-- Préparation de $SHARE_DIR --"
            mkdir -p "$SHARE_DIR" "$BIN_DIR" "$SERVICE_DIR"

            # À côté du script dans l'archive de release, un cran au-dessus
            # dans le dépôt, où le script est sous services/.
            EXEMPLE=""
            for c in "$ICI/.env.example" "$ICI/../.env.example"; do
                [ -f "$c" ] && EXEMPLE="$c" && break
            done

            if [ ! -f "$SHARE_DIR/.env" ] && [ -n "$EXEMPLE" ]; then
                cp "$EXEMPLE" "$SHARE_DIR/.env"
                chmod 600 "$SHARE_DIR/.env"
                echo "ATTENTION : $SHARE_DIR/.env créé depuis .env.example," \
                    "à compléter (ALBERT_API_KEY notamment)."
            elif [ ! -f "$SHARE_DIR/.env" ]; then
                echo "ATTENTION : .env.example introuvable," \
                    "$SHARE_DIR/.env est à écrire à la main."
            fi

            echo "-- Copie du binaire vers $BIN_DEST --"
            cp "$BIN_SRC" "$BIN_DEST"
            chmod +x "$BIN_DEST"

            echo "-- Écriture de l'unité systemd $SERVICE_FILE --"
            cat > "$SERVICE_FILE" <<'EOF'
[Unit]
Description=Proxy local entre les clients OpenAI ou Anthropic et l'API Albert
Documentation=https://codeberg.org/jbousquie/llm-proxy
# Évite le cycle que drkonqi 6.8.2 (KDE) ferme par basic.target.
# https://bugs.kde.org/show_bug.cgi?id=528003
DefaultDependencies=no
Conflicts=shutdown.target
Before=shutdown.target
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
WorkingDirectory=%h/.local/share/llm-proxy
EnvironmentFile=%h/.local/share/llm-proxy/.env
ExecStart=%h/.local/bin/llm-proxy
Restart=on-failure
RestartSec=5s

MemoryMax=200M
CPUQuota=50%

NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=read-only
ReadWritePaths=%h/.local/share/llm-proxy

[Install]
WantedBy=default.target
EOF

            echo "-- Activation --"
            systemctl --user daemon-reload
            systemctl --user enable --now "$SERVICE_NAME"

            echo
            systemctl --user status "$SERVICE_NAME" --no-pager
            ;;
        *)
            # Code distinct de 0 : un appelant automatisé doit pouvoir séparer
            # l'installation faite du refus, sans lire la sortie.
            echo "Installation ignorée. Service inchangé."
            exit 2
            ;;
    esac
fi

# Rappelé en dernier : le chemin défile sinon au milieu du déroulé, alors que
# c'est la seule chose qui reste à faire.
echo
echo "=== Fichier de configuration ==="
echo "  $SHARE_DIR/.env"
echo "  Y renseigner ALBERT_API_KEY, puis relancer le service :"
echo "  systemctl --user restart $SERVICE_NAME"
echo
echo "  \${EDITOR:-nano} $SHARE_DIR/.env"
