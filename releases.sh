#!/usr/bin/env bash
#
# releases.sh -- compile les binaires Linux x86_64 et Windows x86_64 puis
# publie une release sur le fork obook/llm-proxy.
#
# IMPORTANT : ce script ne publie QUE sur le fork. L'upstream jbousquie/llm-proxy
# a la fonction "Releases" desactivee (et pas de runner Actions) : toute
# tentative de publication y echoue. Un garde-fou interdit tout depot != obook/*.
#
# Prerequis (une seule fois) :
#   rustup target add x86_64-pc-windows-gnu
#   sudo apt install -y gcc-mingw-w64-x86-64
#
# Binaire Linux ARM64 (optionnel) : le cross-compile via `cross`/Docker lie a
# une glibc trop recente pour tourner sur un Raspberry Pi OS/Debian stable
# (`GLIBC_2.38 not found`). Le binaire doit donc etre compile nativement sur
# une machine ARM64 (ex: le Raspberry Pi, `cargo build --release` a la racine
# du meme commit), puis rapatrie ici avant de lancer ce script :
#   scp pi4:.../target/release/llm-proxy dist-arm64/llm-proxy
# S'il est absent, la release se fait normalement sans lui (x86_64 + Windows
# uniquement).
#
# Usage :
#   ./releases.sh [TAG]
#   TAG par defaut = "v<version de Cargo.toml>".   Exemple : ./releases.sh v0.4.0
#
# Le jeton Codeberg (droit write:repository) est demande en local, saisie
# masquee : il n'est ni affiche, ni enregistre dans l'historique du shell.
#
set -euo pipefail

SERVER="https://codeberg.org"
REPO="obook/llm-proxy"           # UNIQUEMENT le fork -- voir le garde-fou plus bas
REMOTE="origin"                  # doit pointer sur le fork
WIN_TARGET="x86_64-pc-windows-gnu"
ARM64_STAGING="dist-arm64/llm-proxy"   # binaire aarch64 pre-compile, voir en-tete

# Se placer a la racine du depot (le script y est versionne)
cd "$(dirname "$0")"

# --- Garde-fou : ne jamais publier ailleurs que sur le fork ---
case "$REPO" in
    obook/*) : ;;
    *) echo "REFUS : REPO=$REPO n'est pas le fork obook/*. Publication interdite." >&2; exit 1 ;;
esac

# Extrait la section "## [X.Y.Z]" du CHANGELOG.md (contenu jusqu'a la section
# suivante), depuis le dossier passe en 2e argument. Vide si fichier ou section
# absents. Sert a alimenter les notes de release.
changelog_section() {
    local version="$1" dir="${2:-.}" file
    file="$dir/CHANGELOG.md"
    [ -f "$file" ] || return 0
    awk -v ver="$version" '
        $0 ~ ("^## \\[" ver "\\]") {found=1; next}
        found && /^## \[/ {exit}
        found {print}
    ' "$file" | sed -e '1{/^$/d}' -e '${/^$/d}'
}

# --- Version / tag ---
VERSION=$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
TAG="${1:-v$VERSION}"
echo "=== Release $TAG -> $REPO ==="

# --- Verification de la toolchain ---
command -v cargo >/dev/null || { echo "ERREUR : cargo introuvable." >&2; exit 1; }
rustup target list --installed | grep -q "$WIN_TARGET" || {
    echo "ERREUR : cible $WIN_TARGET absente. Faire : rustup target add $WIN_TARGET" >&2; exit 1; }
command -v x86_64-w64-mingw32-gcc >/dev/null || {
    echo "ERREUR : linker mingw absent. Faire : sudo apt install -y gcc-mingw-w64-x86-64" >&2; exit 1; }

# --- Compilation ---
echo "-- Build Linux x86_64 (natif) --"
cargo build --release --locked
echo "-- Build Windows x86_64 (cross mingw) --"
cargo build --release --target "$WIN_TARGET" --locked

# --- Preparation des artefacts + sommes de controle ---
rm -rf dist && mkdir -p dist
cp target/release/llm-proxy               dist/llm-proxy-linux-x86_64
cp "target/$WIN_TARGET/release/llm-proxy.exe" dist/llm-proxy-windows-x86_64.exe
ASSETS=(llm-proxy-linux-x86_64 llm-proxy-windows-x86_64.exe)

# Binaire ARM64 optionnel : inclus seulement s'il est present et valide (voir
# en-tete du script pour comment le produire). Un fichier absent n'est pas une
# erreur ; un fichier present mais de la mauvaise architecture en est une, pour
# ne jamais publier silencieusement un mauvais binaire.
if [ -f "$ARM64_STAGING" ]; then
    FILETYPE=$(file -b "$ARM64_STAGING")
    case "$FILETYPE" in
        *"ELF 64-bit"*"ARM aarch64"*) : ;;
        *) echo "ERREUR : $ARM64_STAGING n'est pas un binaire ELF aarch64 ($FILETYPE)." >&2; exit 1 ;;
    esac
    cp "$ARM64_STAGING" dist/llm-proxy-linux-aarch64
    chmod +x dist/llm-proxy-linux-aarch64
    ASSETS+=(llm-proxy-linux-aarch64)
    echo "-- Binaire ARM64 detecte et inclus ($ARM64_STAGING) --"
else
    echo "-- Pas de binaire ARM64 en $ARM64_STAGING, release limitee a x86_64 + Windows --"
fi

(cd dist && sha256sum "${ASSETS[@]}" > SHA256SUMS)
ASSETS+=(SHA256SUMS)
echo "-- Artefacts --"; ls -lh dist/
echo "-- Version embarquee --"; strings dist/llm-proxy-linux-x86_64 | grep -m1 'llm-proxy v' || true

# --- Tag : cree en local si absent, puis pousse sur le fork ---
if ! git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    git tag -a "$TAG" -m "llm-proxy $TAG"
    echo "Tag $TAG cree sur $(git rev-parse --short HEAD)."
fi
git push "$REMOTE" "$TAG"

# --- Jeton (saisie masquee) ---
read -rsp "Jeton Codeberg (write:repository) : " TOKEN; echo
[ -n "$TOKEN" ] || { echo "ERREUR : jeton vide." >&2; exit 1; }
AUTH="Authorization: token $TOKEN"

# --- Notes de release : section du CHANGELOG.md + pied de page sur les binaires ---
FOOTER="Binaires compilés localement (Rust stable) : llm-proxy-linux-x86_64 (Linux glibc x86_64), llm-proxy-windows-x86_64.exe (Windows x86_64, cross-compilé mingw-w64)"
if [ -f dist/llm-proxy-linux-aarch64 ]; then
    FOOTER="$FOOTER, llm-proxy-linux-aarch64 (Linux glibc ARM64, compilé nativement)"
fi
FOOTER="$FOOTER et SHA256SUMS (vérifiable avec sha256sum -c SHA256SUMS)."
SECTION="$(changelog_section "$VERSION" .)"
if [ -n "$SECTION" ]; then
    BODY="$(printf '%s\n\n---\n\n%s' "$SECTION" "$FOOTER")"
else
    echo "AVERTISSEMENT : aucune section [$VERSION] dans CHANGELOG.md, notes minimales." >&2
    BODY="$FOOTER"
fi

# --- Creation de la release ---

printf '{"tag_name":"%s","name":"llm-proxy %s","body":%s,"draft":false,"prerelease":false}\n' \
    "$TAG" "$TAG" "$(printf '%s' "$BODY" | python3 -c 'import json,sys;print(json.dumps(sys.stdin.read()))')" \
    > /tmp/releases-sh.json

HTTP=$(curl -sS -o /tmp/releases-sh.resp -w '%{http_code}' \
    -X POST "$SERVER/api/v1/repos/$REPO/releases" \
    -H "$AUTH" -H "Content-Type: application/json" --data @/tmp/releases-sh.json)
if [ "$HTTP" != "201" ]; then
    echo "ECHEC creation release (HTTP $HTTP) :" >&2; cat /tmp/releases-sh.resp >&2; exit 1
fi
RID=$(python3 -c 'import json;print(json.load(open("/tmp/releases-sh.resp"))["id"])')
echo "Release creee : id=$RID  tag=$TAG"

# --- Upload des assets (deux ou trois selon la presence du binaire ARM64) ---
for f in "${ASSETS[@]}"; do
    echo "Upload de $f ..."
    UP=$(curl -sS -o /tmp/releases-sh-asset.resp -w '%{http_code}' \
        -X POST "$SERVER/api/v1/repos/$REPO/releases/$RID/assets?name=$f" \
        -H "$AUTH" -H "Content-Type: application/octet-stream" --data-binary @"dist/$f")
    if [ "$UP" != "201" ]; then
        echo "ECHEC upload $f (HTTP $UP) :" >&2; cat /tmp/releases-sh-asset.resp >&2; exit 1
    fi
done

echo
echo "Termine. Release publiee : $SERVER/$REPO/releases/tag/$TAG"
