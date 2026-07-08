#!/usr/bin/env bash
#
# releases-upstream.sh -- compile les binaires Linux x86_64 et Windows x86_64
# puis publie une release sur l'UPSTREAM jbousquie/llm-proxy, via tea.
#
# A n'utiliser QUE si la fonction "Publications" (Releases) est activee sur le
# depot de jbousquie et avec son accord. L'upstream n'a pas de runner Actions :
# les binaires sont compiles localement puis attaches a la release.
#
# CORRECTIONS par rapport a la version initiale :
#   - la compilation se fait dans un WORKTREE git place sur le commit cible
#     (upstream/master par defaut), et non sur le HEAD courant : le binaire
#     embarque donc le bon SHA, sans que les fichiers propres au fork
#     (releases.sh, .forgejo/build.yml) polluent la compilation ;
#   - la publication passe par tea (jeton gere en interne, aucun secret
#     manipule par le script) : creation de la release + upload des assets.
#
# Prerequis : rustup target add x86_64-pc-windows-gnu
#             sudo apt install -y gcc-mingw-w64-x86-64
#             tea connecte a Codeberg  (tea login list -> login "codeberg")
#
# Usage : ./releases-upstream.sh [TAG] [REF_CIBLE]
#   TAG        : nom du tag (defaut = v<version de Cargo.toml a la ref cible>)
#   REF_CIBLE  : commit/branche a publier (defaut = upstream/master)
#
set -euo pipefail

REPO="jbousquie/llm-proxy"
TEA_LOGIN="codeberg"
UPSTREAM_SSH="git@codeberg.org:jbousquie/llm-proxy.git"
WIN_TARGET="x86_64-pc-windows-gnu"

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$SCRIPT_DIR"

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

# --- Outils requis ---
command -v cargo >/dev/null || { echo "ERREUR : cargo introuvable." >&2; exit 1; }
command -v tea   >/dev/null || { echo "ERREUR : tea introuvable." >&2; exit 1; }
rustup target list --installed | grep -q "$WIN_TARGET" || {
    echo "ERREUR : cible $WIN_TARGET absente. Faire : rustup target add $WIN_TARGET" >&2; exit 1; }
command -v x86_64-w64-mingw32-gcc >/dev/null || {
    echo "ERREUR : linker mingw absent. Faire : sudo apt install -y gcc-mingw-w64-x86-64" >&2; exit 1; }

# --- Cible et tag ---
git fetch upstream --quiet 2>/dev/null || true
REF="${2:-upstream/master}"
COMMIT="$(git rev-parse --verify "$REF^{commit}")"
VERSION="$(git show "$COMMIT:Cargo.toml" | grep -m1 '^version' | sed -E 's/.*"([^"]+)".*/\1/')"
TAG="${1:-v$VERSION}"
echo "=== Release $TAG -> $REPO (UPSTREAM) ==="
echo "    commit cible : $(git rev-parse --short "$COMMIT")"

# --- Compilation dans un worktree propre place sur le commit cible ---
WT="$(mktemp -d)"
cleanup() { git worktree remove --force "$WT" 2>/dev/null || true; rm -rf "$WT"; }
trap cleanup EXIT
git worktree add --detach --quiet "$WT" "$COMMIT"

echo "-- Build Linux x86_64 (natif) --"
( cd "$WT" && cargo build --release --locked )
echo "-- Build Windows x86_64 (cross mingw) --"
( cd "$WT" && cargo build --release --target "$WIN_TARGET" --locked )

# --- Artefacts + sommes (dans le clone principal) ---
rm -rf dist && mkdir -p dist
cp "$WT/target/release/llm-proxy"                    dist/llm-proxy-linux-x86_64
cp "$WT/target/$WIN_TARGET/release/llm-proxy.exe"    dist/llm-proxy-windows-x86_64.exe
( cd dist && sha256sum llm-proxy-linux-x86_64 llm-proxy-windows-x86_64.exe > SHA256SUMS )
echo "-- Artefacts --"; ls -lh dist/
echo "-- Version embarquee --"; strings dist/llm-proxy-linux-x86_64 | grep -m1 'llm-proxy v' || true

# --- Tag annote sur le commit cible, pousse sur l'upstream (SSH) ---
if ! git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    git tag -a "$TAG" -m "llm-proxy $TAG" "$COMMIT"
    echo "Tag $TAG cree sur $(git rev-parse --short "$COMMIT")."
fi
git push "$UPSTREAM_SSH" "$TAG"

# --- Notes de release : section du CHANGELOG.md (au commit cible) + pied de page ---
FOOTER="Binaires compilés localement (Rust stable) : llm-proxy-linux-x86_64 (Linux glibc x86_64), llm-proxy-windows-x86_64.exe (Windows x86_64, cross-compilé mingw-w64) et SHA256SUMS (vérifiable avec sha256sum -c SHA256SUMS)."
SECTION="$(changelog_section "$VERSION" "$WT")"
if [ -n "$SECTION" ]; then
    NOTE="$(printf '%s\n\n---\n\n%s' "$SECTION" "$FOOTER")"
else
    echo "AVERTISSEMENT : aucune section [$VERSION] dans CHANGELOG.md, notes minimales." >&2
    NOTE="$FOOTER"
fi

# --- Creation de la release + upload des assets, via tea ---

tea releases create \
    --login "$TEA_LOGIN" \
    --repo "$REPO" \
    --tag "$TAG" \
    --title "llm-proxy $TAG" \
    --note "$NOTE" \
    --asset dist/llm-proxy-linux-x86_64 \
    --asset dist/llm-proxy-windows-x86_64.exe \
    --asset dist/SHA256SUMS

echo
echo "Termine. Release publiee : https://codeberg.org/$REPO/releases/tag/$TAG"
