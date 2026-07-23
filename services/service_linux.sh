#!/usr/bin/env bash
#
# service_linux.sh -- recompile le proxy et applique le binaire au service
# systemd user llm-proxy.service : arrêt / mise à jour du binaire /
# redémarrage s'il existe déjà, proposition d'installation sinon.
#
# Usage : ./services/service_linux.sh
#
set -euo pipefail

cd "$(dirname "$0")/.."

# Charge l'environnement Rust si présent. En exécution non interactive (SSH,
# cron), le profil du shell n'est pas lu, donc `cargo` n'est pas dans le PATH :
# sans ce garde-fou, la compilation échoue avec "cargo : commande introuvable".
if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck source=/dev/null
    source "$HOME/.cargo/env"
fi

SERVICE_NAME="llm-proxy.service"
SERVICE_DIR="$HOME/.config/systemd/user"
SERVICE_FILE="$SERVICE_DIR/$SERVICE_NAME"
SHARE_DIR="$HOME/.local/share/llm-proxy"
BIN_DIR="$HOME/.local/bin"
BIN_DEST="$BIN_DIR/llm-proxy"
BIN_SRC="target/release/llm-proxy"

ARCH="$(uname -m)"
case "$ARCH" in
    x86_64)  ARCH_PATTERN="x86-64" ;;
    aarch64) ARCH_PATTERN="ARM aarch64" ;;
    *)
        echo "ERREUR : architecture non prise en charge par ce script ($ARCH)." >&2
        exit 1
        ;;
esac

echo "=== Compilation (cargo build --release) sur $ARCH ==="
cargo build --release

if [ ! -f "$BIN_SRC" ]; then
    echo "ERREUR : binaire absent après compilation ($BIN_SRC)." >&2
    exit 1
fi

# Garde-fou : le binaire compilé doit correspondre à l'architecture de la
# machine (évite de déployer un binaire erroné en cas de config cargo/cross
# inattendue, cf. releases.sh pour le même contrôle sur l'ARM64).
FILETYPE=$(file -b "$BIN_SRC")
case "$FILETYPE" in
    *"$ARCH_PATTERN"*) : ;;
    *)
        echo "ERREUR : le binaire compilé ($FILETYPE) ne correspond pas" \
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
    case "$reponse" in
        o|O|oui|Oui|OUI)
            echo "-- Préparation de $SHARE_DIR --"
            mkdir -p "$SHARE_DIR" "$BIN_DIR" "$SERVICE_DIR"

            if [ ! -f "$SHARE_DIR/.env" ]; then
                cp .env.example "$SHARE_DIR/.env"
                echo "ATTENTION : $SHARE_DIR/.env créé depuis .env.example," \
                    "à compléter (ALBERT_API_KEY notamment)."
            fi

            echo "-- Copie du binaire vers $BIN_DEST --"
            cp "$BIN_SRC" "$BIN_DEST"
            chmod +x "$BIN_DEST"

            echo "-- Écriture de l'unité systemd $SERVICE_FILE --"
            cat > "$SERVICE_FILE" <<'EOF'
[Unit]
Description=Proxy local de correction des tool calls Albert (Qwen3-Coder)
Documentation=https://codeberg.org/jbousquie/llm-proxy
After=graphical-session.target network-online.target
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
            echo "Installation ignorée. Binaire compilé mais service non modifié."
            ;;
    esac
fi
