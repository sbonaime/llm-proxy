#!/usr/bin/env bash
#
# releases.sh -- compile les binaires Linux x86_64 et Windows x86_64 puis
# publie une release sur jbousquie/llm-proxy, via tea.
#
# La compilation se fait dans un WORKTREE git placé sur le commit cible
# (origin/master par défaut) et non sur le HEAD courant : le binaire embarque
# donc le bon SHA, sans que d'éventuels fichiers non commités polluent le build.
#
# Prérequis (une seule fois) :
#   rustup target add x86_64-pc-windows-gnu
#   sudo apt install -y gcc-mingw-w64-x86-64
#
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#   tea connecté à Codeberg  (tea login list -> login "codeberg")
#
# Binaire Linux ARM64 : le cross-compilé via `cross`/Docker est lié à une glibc
# trop récente pour un Raspberry Pi OS/Debian stable (`GLIBC_2.38 not found`),
# il se compile donc nativement sur une machine ARM64.
# Le script s'en charge : il compile sur $ARM64_HOST, sur le commit ciblé, et
# rapatrie le binaire avant le tag. ARM64_HOST vide, il se contente du fichier
# déposé à la main en $ARM64_STAGING et publie sans lui s'il est absent.
#
# Usage :
#   ./releases.sh [TAG] [REF_CIBLE]
#   TAG        : nom du tag (défaut = v<version de Cargo.toml à la ref cible>)
#   REF_CIBLE  : commit/branche à publier (défaut = origin/master)
#
# Notes de version : docs/notes-de-version/<TAG>.md si ce fichier existe au
# commit ciblé, sinon la section correspondante du CHANGELOG.
#
set -euo pipefail

REPO="jbousquie/llm-proxy"
TEA_LOGIN="codeberg"
REMOTE="origin"                        # doit pointer sur jbousquie/llm-proxy
WIN_TARGET="x86_64-pc-windows-gnu"
ARM64_STAGING="dist-arm64/llm-proxy"   # binaire aarch64 rapatrié, voir en-tête
ARM64_HOST="pi4"                       # machine de compilation aarch64, vide pour ne pas compiler
ARM64_CLONE="~/Documents/CodeBerg/llm-proxy"   # clone permanent sur $ARM64_HOST
NOTES_DIR="docs/notes-de-version"      # notes rédigées à la main, facultatives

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
command -v zip >/dev/null || {
    echo "ERREUR : zip introuvable (archive Windows). Faire : sudo apt install -y zip" >&2; exit 1; }
command -v pdftotext >/dev/null || {
    echo "ERREUR : pdftotext introuvable (contrôle du PDF). Faire : sudo apt install -y poppler-utils" >&2; exit 1; }

# --- Cible et tag ---
git fetch "$REMOTE" --quiet 2>/dev/null || true
REF="${2:-$REMOTE/master}"
COMMIT="$(git rev-parse --verify "$REF^{commit}")"
VERSION="$(git show "$COMMIT:Cargo.toml" | grep -m1 '^version' | sed -E 's/.*"([^"]+)".*/\1/')"
TAG="${1:-v$VERSION}"
echo "=== Release $TAG -> $REPO ==="
echo "    commit cible : $(git rev-parse --short "$COMMIT")"

# --- Concordance des numéros de version ---
# Trois fichiers portent le numéro : Cargo.toml, Cargo.lock et la version
# affichée par la documentation LaTeX. Seul le premier détermine le tag, si bien
# qu'un oubli sur les autres passerait inaperçu et publierait une version dont
# le PDF annonce la précédente. On refuse de publier dans ce cas.
# Aucun maillon ne sort avant la fin de son entrée. Un `grep -m1` refermerait
# le tube alors que `git show` a encore 60 Ko à écrire : celui-ci prend un
# SIGPIPE que `pipefail` remonte et la release échoue environ une fois sur
# cinq. Le premier résultat est donc retenu par `sed -n 1p`, qui lit tout.
VERSION_LOCK="$(git show "$COMMIT:Cargo.lock" \
    | grep -A1 '^name = "llm-proxy"' \
    | grep '^version' | sed -nE '1s/.*"([^"]+)".*/\1/p')"
if [ "$VERSION_LOCK" != "$VERSION" ]; then
    echo "ERREUR : Cargo.lock annonce $VERSION_LOCK, Cargo.toml $VERSION." >&2
    echo "        Lancer 'cargo build' pour resynchroniser le lock, puis commiter." >&2
    exit 1
fi

VERSION_DOC="$(git show "$COMMIT:docs/documentation.tex" \
    | grep 'newcommand{.version}' | sed -nE '1s/.*\{v?([0-9.]+)\}.*/\1/p')"
if [ "$VERSION_DOC" != "$VERSION" ]; then
    echo "ERREUR : docs/documentation.tex annonce ${VERSION_DOC:-rien}, Cargo.toml $VERSION." >&2
    echo "        Corriger \\version dans documentation.tex, recompiler le PDF, puis commiter." >&2
    exit 1
fi
echo "    versions concordantes : Cargo.toml, Cargo.lock et documentation.tex"

# --- Compilation dans un worktree propre placé sur le commit cible ---
WT="$(mktemp -d)"
cleanup() { git worktree remove --force "$WT" 2>/dev/null || true; rm -rf "$WT"; }
trap cleanup EXIT
git worktree add --detach --quiet "$WT" "$COMMIT"

# --- Contrôles qualité sur le commit cible ---
# Placés avant les compilations et exécutés dans le worktree plutôt que dans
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
echo "-- Clients du poste --"
"$WT/scripts-test/avant-release/clients.sh" "$WT/target/release/llm-proxy"
echo "-- Build Windows x86_64 (cross mingw) --"
( cd "$WT" && cargo build --release --target "$WIN_TARGET" --locked )

# --- Préparation des artefacts + sommes de contrôle ---
# Chaque cible est publiée sous forme d'archive plutôt que de binaire nu :
# l'exécutable y voyage avec la documentation PDF, le .env.example et la
# licence de la même version, si bien que celui qui télécharge repart avec le
# mode d'emploi de ce qu'il installe. Ces fichiers sont pris dans le worktree,
# donc au commit publié.
DOC_PDF="$WT/docs/documentation.pdf"
[ -f "$DOC_PDF" ] || {
    echo "ERREUR : docs/documentation.pdf absent du commit ciblé." >&2
    echo "        Recompiler le PDF et le commiter avant de publier." >&2
    exit 1; }

# Version réellement imprimée en page de garde du PDF, relevée une fois pour
# toutes. Le contrôle plus haut porte sur documentation.tex, c'est-à-dire sur
# la source ; or le PDF est un artefact commité à la main, qui peut très bien
# dater d'avant le dernier changement de \version. Sans cette lecture, une
# archive livrerait le mode d'emploi de la version précédente.
PDF_TEXTE="$(pdftotext -f 1 -l 1 "$DOC_PDF" -)"
VERSION_PDF="$(grep -m1 -oE 'Version v?[0-9]+\.[0-9]+\.[0-9]+' <<< "$PDF_TEXTE" | sed -E 's/.*[ v]//')"
[ -n "$VERSION_PDF" ] || {
    echo "ERREUR : aucune version lisible en page de garde de documentation.pdf." >&2; exit 1; }
echo "    version imprimée dans le PDF : $VERSION_PDF"

rm -rf dist && mkdir -p dist
ASSETS=()

# Fabrique dist/<nom>_v<version>.tar.gz (ou .zip) contenant un dossier du même
# nom avec l'exécutable et la documentation. Le dossier évite l'archive qui se
# déverse dans le répertoire courant à l'extraction.
#
# La version est dans le nom : une archive téléchargée il y a trois mois et
# retrouvée dans un dossier de téléchargements ne dit sinon rien de ce qu'elle
# contient et deux versions successives portent le même nom de fichier.
#   $1 = nom de base de l'archive, sans la version
#   $2 = chemin de l'exécutable à empaqueter
#   $3 = format, "tar" (Linux) ou "zip" (Windows)
make_archive() {
    local nom="$1_v$VERSION" bin="$2" format="$3" exe=llm-proxy version_bin
    local dir="dist/$nom"
    [ "$format" = zip ] && exe=llm-proxy.exe

    # L'exécutable et le PDF empaquetés ensemble doivent annoncer la même
    # version : une archive qui livre le mode d'emploi d'une autre version est
    # pire qu'une archive sans documentation. Le contrôle vaut pour chaque
    # cible, l'ARM64 en particulier venant d'une autre machine.
    # Le `|| true` évite que le SIGPIPE de `grep -m1` sur `strings` n'arrête la
    # release sans message (voir l'explication au contrôle ARM64).
    version_bin="$(strings "$bin" | grep -m1 -oE 'llm-proxy v[0-9.]+' | sed -E 's/.*v//' || true)"
    if [ "$version_bin" != "$VERSION_PDF" ]; then
        echo "ERREUR : $nom annonce la version ${version_bin:-introuvable}," \
            "le PDF empaqueté $VERSION_PDF." >&2
        exit 1
    fi

    mkdir -p "$dir"
    cp "$bin" "$dir/$exe"
    chmod +x "$dir/$exe"
    cp "$DOC_PDF" "$dir/documentation.pdf"
    cp "$WT/.env.example" "$WT/LICENSE.md" "$WT/docs/notes-techniques.md" "$dir/"
    if [ "$format" = zip ]; then
        ( cd dist && zip -qr "$nom.zip" "$nom" )
        ASSETS+=("$nom.zip")
    else
        ( cd dist && tar czf "$nom.tar.gz" "$nom" )
        ASSETS+=("$nom.tar.gz")
    fi
    rm -rf "$dir"
}

make_archive llm-proxy-linux-x86_64   "$WT/target/release/llm-proxy"                 tar
make_archive llm-proxy-windows-x86_64 "$WT/target/$WIN_TARGET/release/llm-proxy.exe" zip

SHA_ATTENDU="$(git rev-parse --short=9 "$COMMIT")"

# SHA gravé dans la bannière d'un binaire (voir build.rs), vide s'il est absent
# ou muet.
# Le `|| true` final est indispensable : `grep -m1` ferme le tube dès le
# premier résultat, `strings` reçoit alors SIGPIPE et sort en 141. Sous
# `set -o pipefail` le pipeline hérite de ce code et `set -e` interrompt la
# release sans le moindre message, y compris quand le binaire est valide.
sha_grave() {
    [ -f "$1" ] || return 0
    strings "$1" | grep -m1 -oE 'llm-proxy v[0-9.]+ \([0-9a-f]+' | sed -E 's/.*\(//' || true
}

# Le binaire ARM64 est le seul que ce script ne compile pas ici. Il se fabrique
# sur $ARM64_HOST, sur le commit ciblé et se rapatrie avant le tag : le
# déposer à la main revenait à publier le binaire d'un autre commit.
if [ -n "$ARM64_HOST" ] && [ "$(sha_grave "$ARM64_STAGING")" != "$SHA_ATTENDU" ]; then
    echo "-- Compilation du binaire ARM64 sur $ARM64_HOST ($SHA_ATTENDU) --"
    # `source $HOME/.cargo/env` est obligatoire : en ssh non interactif, le
    # profil qui pose cargo dans le PATH n'est pas lu.
    # Le retour sur master évite de laisser le clone détaché, la procédure de
    # déploiement du pi4 faisant un `pull --ff-only`.
    if ! ssh "$ARM64_HOST" "cd $ARM64_CLONE && git fetch -q origin \
        && git checkout -q --detach $SHA_ATTENDU \
        && source \$HOME/.cargo/env && cargo build --release \
        && git checkout -q master"; then
        echo "ERREUR : compilation ARM64 impossible sur $ARM64_HOST." >&2
        echo "        Vider ARM64_HOST pour publier sans le binaire ARM64." >&2
        exit 1
    fi
    mkdir -p "$(dirname "$ARM64_STAGING")"
    scp -q "$ARM64_HOST:$ARM64_CLONE/target/release/llm-proxy" "$ARM64_STAGING"
fi

# Inclus seulement s'il est présent et valide. Un fichier absent n'est pas une
# erreur quand aucune machine ARM64 n'est déclarée ; un fichier présent mais
# invalide en est une, pour ne jamais publier silencieusement un mauvais
# binaire.
if [ -f "$ARM64_STAGING" ]; then
    FILETYPE=$(file -b "$ARM64_STAGING")
    case "$FILETYPE" in
        *"ELF 64-bit"*"ARM aarch64"*) : ;;
        *) echo "ERREUR : $ARM64_STAGING n'est pas un binaire ELF aarch64 ($FILETYPE)." >&2; exit 1 ;;
    esac

    # Contrôle de provenance, le seul qui garantisse le résultat. Un binaire
    # oublié d'une release précédente a exactement la bonne architecture et
    # passerait le contrôle ci-dessus, pour finir publié sous un numéro de
    # version qui n'est pas le sien.
    SHA_BINAIRE="$(sha_grave "$ARM64_STAGING")"
    if [ "$SHA_BINAIRE" != "$SHA_ATTENDU" ]; then
        echo "ERREUR : le binaire ARM64 vient du commit ${SHA_BINAIRE:-introuvable}," \
            "or la release cible $SHA_ATTENDU." >&2
        echo "        Recompiler sur la machine ARM64 placée sur $SHA_ATTENDU," \
            "puis rapatrier le binaire dans $ARM64_STAGING." >&2
        exit 1
    fi

    make_archive llm-proxy-linux-aarch64 "$ARM64_STAGING" tar
    echo "-- Binaire ARM64 détecté et inclus ($ARM64_STAGING) --"
elif [ -n "$ARM64_HOST" ]; then
    echo "ERREUR : aucun binaire ARM64 en $ARM64_STAGING alors que $ARM64_HOST est déclaré." >&2
    exit 1
else
    echo "-- Pas de binaire ARM64 en $ARM64_STAGING, release limitée à x86_64 + Windows --"
fi

( cd dist && sha256sum "${ASSETS[@]}" > SHA256SUMS )
ASSETS+=(SHA256SUMS)
echo "-- Artefacts --"; ls -lh dist/
echo "-- Version embarquée --"; strings "$WT/target/release/llm-proxy" | grep -m1 'llm-proxy v' || true

# --- Tag annoté sur le commit cible, poussé sur le remote ---
if ! git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    git tag -a "$TAG" -m "llm-proxy $TAG" "$COMMIT"
    echo "Tag $TAG créé sur $(git rev-parse --short "$COMMIT")."
fi
git push "$REMOTE" "$TAG"

# --- Notes de release : notes de la version (au commit cible) + section Archives ---
CIBLES="Linux x86_64 et Windows x86_64"
if [ -f "dist/llm-proxy-linux-aarch64_v$VERSION.tar.gz" ]; then
    CIBLES="Linux x86_64, Linux ARM64 (Raspberry Pi OS, Debian aarch64) et Windows x86_64"
fi
FOOTER="### Archives

$CIBLES. Chacune contient l'exécutable, la documentation PDF de la version, le \`.env.example\` et la licence. Les empreintes sont dans \`SHA256SUMS\`.

Les binaires Linux et Windows sont compilés avec rustls, la pile TLS embarquée dans l'exécutable. Si votre réseau coupe la connexion vers Albert (\`Connection reset by peer\` alors que curl passe), compilez le proxy avec la pile TLS du système : \`cargo build --release --features reqwest/native-tls\`. Voir \"Si le proxy ne joint pas Albert\" dans le README."
# Deux sources possibles, dans cet ordre. Un fichier de notes écrit à la main
# pour cette version, s'il existe : il sert quand la section du CHANGELOG est
# trop longue. À défaut, la section du CHANGELOG, le cas courant.
NOTES_MANUELLES="$WT/$NOTES_DIR/$TAG.md"
if [ -f "$NOTES_MANUELLES" ]; then
    SECTION="$(cat "$NOTES_MANUELLES")"
    echo "-- Notes de version lues dans $NOTES_DIR/$TAG.md --"
else
    SECTION="$(changelog_section "$VERSION" "$WT")"
    if [ -n "$SECTION" ]; then
        echo "-- Notes de version reprises du CHANGELOG (pas de $NOTES_DIR/$TAG.md) --" >&2
    fi
fi

if [ -n "$SECTION" ]; then
    NOTE="$(printf '%s\n\n%s' "$SECTION" "$FOOTER")"
else
    echo "AVERTISSEMENT : ni $NOTES_DIR/$TAG.md ni section [$VERSION] dans CHANGELOG.md, notes minimales." >&2
    NOTE="$FOOTER"
fi

# --- Création de la release puis envoi des assets, via tea ---
# En deux temps et un fichier à la fois : `tea releases create` échoue par
# intermittence sur un "Error:" vide, sans rien créer (0.4.0, 0.5.0, 0.6.1).
# Le nombre d'assets passés n'y change rien, la 0.6.1 ayant échoué sur une
# création note seule ; c'est bien la commande qui rate et la relancer passe.
# D'où le second essai ci-dessous et l'envoi des fichiers un par un ensuite.
#
# Le troisième cas est celui d'une release déjà publiée, qu'on relance pour en
# remplacer les fichiers après correction. Les deux essais échouent alors pour
# de bon et sans ce dernier repli `set -e` couperait avant l'envoi : la
# release resterait en ligne sans aucun binaire.
creer_release() {
    tea releases create \
        --login "$TEA_LOGIN" \
        --repo "$REPO" \
        --tag "$TAG" \
        --title "llm-proxy $TAG" \
        --note "$NOTE"
}
creer_release || {
    echo "-- tea a échoué sans message, second essai dans 3 s --" >&2
    sleep 3
    creer_release
} || echo "-- Release déjà publiée, envoi des fichiers seuls --" >&2

for f in "${ASSETS[@]}"; do
    echo "-- Envoi de $f --"
    tea releases assets create \
        --login "$TEA_LOGIN" \
        --repo "$REPO" \
        "$TAG" "dist/$f"
done

echo
echo "Terminé. Release publiée : https://codeberg.org/$REPO/releases/tag/$TAG"
