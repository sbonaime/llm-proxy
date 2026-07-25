#!/usr/bin/env bash
#
# releases.sh -- compile les binaires Linux x86_64 et Windows x86_64 puis
# publie une release sur jbousquie/llm-proxy, via tea.
#
# La compilation se fait dans un WORKTREE git placé sur le commit cible
# (origin/master par défaut), et non sur le HEAD courant : le binaire embarque
# donc le bon SHA, sans que d'éventuels fichiers non commités polluent le build.
#
# Prérequis (une seule fois) :
#   rustup target add x86_64-pc-windows-gnu
#   sudo apt install -y gcc-mingw-w64-x86-64
#   tea connecté à Codeberg  (tea login list -> login "codeberg")
#
# Binaire Linux ARM64 (optionnel) : le cross-compilé via `cross`/Docker lié à
# une glibc trop récente pour tourner sur un Raspberry Pi OS/Debian stable
# (`GLIBC_2.38 not found`). Le binaire doit donc être compilé nativement sur une
# machine ARM64 (ex: le Raspberry Pi, `cargo build --release` sur le MÊME commit
# que la cible), puis rapatrié ici avant de lancer ce script :
#   scp pi4:.../target/release/llm-proxy dist-arm64/llm-proxy
# S'il est absent, la release se fait sans lui (x86_64 + Windows uniquement).
#
# Usage :
#   ./releases.sh [TAG] [REF_CIBLE]
#   TAG        : nom du tag (défaut = v<version de Cargo.toml à la ref cible>)
#   REF_CIBLE  : commit/branche à publier (défaut = origin/master)
#
set -euo pipefail

REPO="jbousquie/llm-proxy"
TEA_LOGIN="codeberg"
REMOTE="origin"                        # doit pointer sur jbousquie/llm-proxy
WIN_TARGET="x86_64-pc-windows-gnu"
ARM64_STAGING="dist-arm64/llm-proxy"   # binaire aarch64 pré-compilé, voir en-tête

# Se placer à la racine du dépôt (le script y est versionné).
cd "$(dirname "$0")"

# Extrait la section "## [X.Y.Z]" du CHANGELOG.md (contenu jusqu'à la section
# suivante), depuis le dossier passé en 2e argument. Vide si fichier ou section
# absents. Sert à alimenter les notes de release.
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
git fetch "$REMOTE" --quiet 2>/dev/null || true
REF="${2:-$REMOTE/master}"
COMMIT="$(git rev-parse --verify "$REF^{commit}")"
VERSION="$(git show "$COMMIT:Cargo.toml" | grep -m1 '^version' | sed -E 's/.*"([^"]+)".*/\1/')"
TAG="${1:-v$VERSION}"
echo "=== Release $TAG -> $REPO ==="
echo "    commit cible : $(git rev-parse --short "$COMMIT")"

# --- Compilation dans un worktree propre placé sur le commit cible ---
WT="$(mktemp -d)"
cleanup() { git worktree remove --force "$WT" 2>/dev/null || true; rm -rf "$WT"; }
trap cleanup EXIT
git worktree add --detach --quiet "$WT" "$COMMIT"

# --- Contrôles qualité sur le commit cible ---
# Placés avant les compilations, et exécutés dans le worktree plutôt que dans
# l'arbre de travail courant : ils portent ainsi sur le commit réellement
# publié, pas sur des modifications locales non validées.
# Le dépôt n'ayant pas d'Actions sur Codeberg, ce script est le seul garde-fou
# automatique du projet. Le set -euo pipefail du début interrompt la release
# dès qu'un de ces contrôles échoue.
echo "-- Contrôle du formatage --"
( cd "$WT" && cargo fmt --check )
echo "-- Analyse clippy --"
( cd "$WT" && cargo clippy --all-targets --locked -- -D warnings )
echo "-- Tests --"
( cd "$WT" && cargo test --locked )

echo "-- Build Linux x86_64 (natif) --"
( cd "$WT" && cargo build --release --locked )
echo "-- Build Windows x86_64 (cross mingw) --"
( cd "$WT" && cargo build --release --target "$WIN_TARGET" --locked )

# --- Préparation des artefacts + sommes de contrôle ---
rm -rf dist && mkdir -p dist
cp "$WT/target/release/llm-proxy"                 dist/llm-proxy-linux-x86_64
cp "$WT/target/$WIN_TARGET/release/llm-proxy.exe" dist/llm-proxy-windows-x86_64.exe
ASSETS=(llm-proxy-linux-x86_64 llm-proxy-windows-x86_64.exe)

# Binaire ARM64 optionnel : inclus seulement s'il est présent et valide (voir
# en-tête du script pour comment le produire). Un fichier absent n'est pas une
# erreur ; un fichier présent mais de la mauvaise architecture en est une, pour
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
    echo "-- Binaire ARM64 détecté et inclus ($ARM64_STAGING) --"
else
    echo "-- Pas de binaire ARM64 en $ARM64_STAGING, release limitée à x86_64 + Windows --"
fi

( cd dist && sha256sum "${ASSETS[@]}" > SHA256SUMS )
ASSETS+=(SHA256SUMS)
echo "-- Artefacts --"; ls -lh dist/
echo "-- Version embarquée --"; strings dist/llm-proxy-linux-x86_64 | grep -m1 'llm-proxy v' || true

# --- Tag annoté sur le commit cible, poussé sur le remote ---
if ! git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    git tag -a "$TAG" -m "llm-proxy $TAG" "$COMMIT"
    echo "Tag $TAG créé sur $(git rev-parse --short "$COMMIT")."
fi
git push "$REMOTE" "$TAG"

# --- Notes de release : section du CHANGELOG.md (au commit cible) + pied de page ---
FOOTER="Binaires compilés localement (Rust stable) : llm-proxy-linux-x86_64 (Linux glibc x86_64), llm-proxy-windows-x86_64.exe (Windows x86_64, cross-compilé mingw-w64)"
if [ -f dist/llm-proxy-linux-aarch64 ]; then
    FOOTER="$FOOTER, llm-proxy-linux-aarch64 (Linux glibc ARM64, compilé nativement)"
fi
FOOTER="$FOOTER et SHA256SUMS (vérifiable avec sha256sum -c SHA256SUMS)."
SECTION="$(changelog_section "$VERSION" "$WT")"
if [ -n "$SECTION" ]; then
    NOTE="$(printf '%s\n\n---\n\n%s' "$SECTION" "$FOOTER")"
else
    echo "AVERTISSEMENT : aucune section [$VERSION] dans CHANGELOG.md, notes minimales." >&2
    NOTE="$FOOTER"
fi

# --- Création de la release + upload des assets, via tea ---
ASSET_ARGS=()
for f in "${ASSETS[@]}"; do
    ASSET_ARGS+=(--asset "dist/$f")
done

tea releases create \
    --login "$TEA_LOGIN" \
    --repo "$REPO" \
    --tag "$TAG" \
    --title "llm-proxy $TAG" \
    --note "$NOTE" \
    "${ASSET_ARGS[@]}"

echo
echo "Terminé. Release publiée : https://codeberg.org/$REPO/releases/tag/$TAG"
