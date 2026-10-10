#!/usr/bin/env bash
#
# qualite.sh -- vérifications de qualité déterministes avant commit.
# N'écrit rien, ne corrige rien : liste les fautes fichier:ligne, rend 0 si
# tout est propre, 1 sinon.
#
# Usage : qualite.sh [--rapide]
#   --rapide : saute les quatre commandes cargo/node, ne fait que les greps
#
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
set -uo pipefail

RACINE="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$RACINE"

RAPIDE=0
[ "${1:-}" = "--rapide" ] && RAPIDE=1

ECHECS=0
SORTIE="$(mktemp)"
trap 'rm -f "$SORTIE"' EXIT

# Lance une commande bloquante : "ok" ou la sortie complète, compte l'échec.
bloquant() {
    local nom="$1"
    shift
    if "$@" >"$SORTIE" 2>&1; then
        echo "ok  $nom"
    else
        echo "ÉCHEC : $nom"
        cat "$SORTIE"
        ECHECS=$((ECHECS + 1))
    fi
}

# Fichiers versionnés sous les chemins donnés : `git ls-files` plutôt que
# `grep -r` évite les artefacts locaux non suivis (docs/*.log de latexmk,
# déjà dans .gitignore). Le script s'exclut lui-même : il cite les
# caractères qu'il recherche.
fichiers_verifies() {
    git ls-files -- "$@" | grep -v '^scripts-test/avant-commit/qualite\.sh$'
}

# Sous-ensemble .rs/.js de fichiers_verifies, pour les greps sur les
# commentaires de code seulement.
fichiers_code() {
    fichiers_verifies "$@" | grep -E '\.(rs|js)$' || true
}

# Un grep bloquant sur une liste de fichiers (une par ligne, en dernier
# argument) : "ok" si vide, sinon la liste fichier:ligne et l'échec compte.
grep_bloquant() {
    local nom="$1" motif="$2" liste="$3"
    local trouve
    trouve="$(printf '%s\n' "$liste" | xargs -r -d '\n' grep -HnE "$motif" 2>/dev/null || true)"
    if [ -z "$trouve" ]; then
        echo "ok  $nom"
    else
        echo "ÉCHEC : $nom"
        echo "$trouve"
        ECHECS=$((ECHECS + 1))
    fi
}

# Même chose, sans compter d'échec : affiché pour information. "-i" en
# premier argument rend la recherche insensible à la casse (début de phrase).
grep_avertissement() {
    local option=""
    if [ "$1" = "-i" ]; then
        option="-i"
        shift
    fi
    local nom="$1" motif="$2" liste="$3"
    local trouve
    trouve="$(printf '%s\n' "$liste" | xargs -r -d '\n' grep -HnE $option "$motif" 2>/dev/null || true)"
    if [ -z "$trouve" ]; then
        echo "ok  $nom"
    else
        echo "avertissement : $nom"
        echo "$trouve"
    fi
}

echo "Qualité sur $RACINE"
echo "Vérifie fmt, clippy, les tests et le style. Ne corrige rien."
if [ "$RAPIDE" -eq 1 ]; then
    echo "Durée : quelques secondes."
else
    echo "Durée : environ 30 secondes, davantage si le code Rust a changé."
fi

if [ "$RAPIDE" -eq 0 ]; then
    bloquant "cargo fmt --check" cargo fmt --check
    bloquant "cargo clippy --all-targets" cargo clippy --all-targets --locked -- -D warnings
    # Sans les tests : un crate binaire pur n'a pas d'API externe, donc ce
    # passage signale aussi les `pub` jamais appelées et le code qui ne vit
    # que par les tests, invisibles à --all-targets.
    bloquant "cargo clippy --bin llm-proxy" cargo clippy --bin llm-proxy --locked -- -D warnings
    bloquant "cargo test" cargo test --locked
    bloquant "node scripts-test/avant-commit/page-etat.js" node scripts-test/avant-commit/page-etat.js
else
    echo "-- --rapide : greps seulement --"
fi

# Fichiers .rs versionnés de src/, pour les vérifications suivantes.
LISTE_RS="$(fichiers_verifies src/ | grep '\.rs$' || true)"

# La partie prod d'un fichier .rs, numéros de ligne préservés : les éléments
# marqués #[cfg(test)] sont remplacés par des lignes vides plutôt que retirés,
# sinon grep -n décale tous les fichier:ligne qui suivent.
#
# #[cfg(test)] suivi de `mod ` : c'est le module de test final, on s'arrête
# là (rien après un vrai mod tests n'est du code de prod). Suivi d'autre
# chose (use, fn...) : on ne saute que cet élément seul, un `use`/une
# constante sur sa ligne qui finit par `;`, une fn ou un bloc en comptant les
# accolades jusqu'au retour à zéro.
#
# ponytail: le compte d'accolades ne sait pas qu'une chaîne ou un commentaire
# peut en contenir une seule ; correct sur le code actuel, pas une garantie.
partie_prod() {
    awk '
        function compte_accolades(ligne,    tmp, ouvre, ferme) {
            tmp = ligne; ouvre = gsub(/{/, "{", tmp)
            tmp = ligne; ferme = gsub(/}/, "}", tmp)
            return ouvre - ferme
        }
        {
            if (profondeur > 0) {
                profondeur += compte_accolades($0)
                print ""
                next
            }
            if (attente) {
                attente = 0
                if ($0 ~ /^[[:space:]]*$/) { print; attente = 1; next }
                if ($0 ~ /^[[:space:]]*mod[[:space:]]/) { exit }
                if ($0 ~ /;[[:space:]]*$/) { print ""; next }
                d = compte_accolades($0)
                print ""
                if (d > 0) { profondeur = d }
                next
            }
            if ($0 ~ /#\[cfg\(test\)\]/) { print; attente = 1; next }
            print
        }
    ' "$1"
}

# Panic-safety : hors code de test. Les fichiers de test entiers (dossiers
# tests/, fichiers *tests.rs) sont ignorés ; le reste passe par partie_prod.
# unwrap_or/unwrap_or_else/unwrap_or_default ne matchent pas .unwrap\(\) et
# ne sont donc jamais signalés.
verifier_panic_safety() {
    local motif='\.unwrap\(\)|\.expect\(|panic!|unreachable!|todo!|unimplemented!'
    local trouve=""
    local fichier
    while IFS= read -r fichier; do
        case "$fichier" in
        */tests/*) continue ;;
        *tests.rs) continue ;;
        esac
        local extrait
        extrait="$(partie_prod "$fichier")"
        local lignes
        lignes="$(printf '%s\n' "$extrait" | grep -nE "$motif" || true)"
        if [ -n "$lignes" ]; then
            while IFS= read -r ligne; do
                trouve="${trouve}${fichier}:${ligne}"$'\n'
            done <<<"$lignes"
        fi
    done <<<"$LISTE_RS"
    if [ -z "$trouve" ]; then
        echo "ok  panic-safety (unwrap/expect/panic!/unreachable!/todo!/unimplemented!) hors tests"
    else
        echo "ÉCHEC : panic-safety (unwrap/expect/panic!/unreachable!/todo!/unimplemented!) hors tests"
        printf '%s' "$trouve"
        ECHECS=$((ECHECS + 1))
    fi
}
verifier_panic_safety

PERIMETRE_DOC="src/ docs/ README.md CHANGELOG.md scripts-test/ clients/"
LISTE_DOC="$(fichiers_verifies $PERIMETRE_DOC)"
LISTE_CODE="$(fichiers_code src/)"

# Ponctuation interdite par Olivier : guillemets courbes, tirets longs,
# ellipse. Bloquant.
grep_bloquant "ponctuation interdite (guillemets courbes, tirets longs, ellipse)" \
    $'[‘’“”–—…]' "$LISTE_DOC"

# Chevrons « » : peu nombreux dans le dépôt à ce jour (docs/ROADMAP.md et un
# test), mis en avertissement plutôt que bloqués tant qu'Olivier n'a pas
# tranché sur la doc existante.
grep_avertissement "chevrons « »" $'[«»]' "$LISTE_DOC"

# Virgule devant "et" : avertissement, pas un blocage. Grep sur toute la
# ligne, chaînes et code compris, tests compris : ne filtre pas davantage.
grep_avertissement "virgule devant \", et \" dans les .rs/.js de src/" ', et ' "$LISTE_CODE"

# Blocs de commentaires // de plus de trois lignes consécutives, hors ///
# et //! qui décrivent un contrat, hors code de test.
verifier_blocs_longs() {
    local trouve=""
    local fichier
    while IFS= read -r fichier; do
        case "$fichier" in
        */tests/*) continue ;;
        *tests.rs) continue ;;
        esac
        local extrait
        extrait="$(partie_prod "$fichier")"
        local rapport
        rapport="$(printf '%s\n' "$extrait" | awk -v f="$fichier" '
            /^[[:space:]]*\/\/[^!/]/ || /^[[:space:]]*\/\/$/ { if (start==0) start=NR; compte++; next }
            { if (compte>3) print f":"start"-"(start+compte-1); compte=0; start=0 }
            END { if (compte>3) print f":"start"-"(start+compte-1) }
        ')"
        [ -n "$rapport" ] && trouve="${trouve}${rapport}"$'\n'
    done <<<"$LISTE_RS"
    if [ -z "$trouve" ]; then
        echo "ok  blocs de commentaires // de plus de trois lignes"
    else
        echo "avertissement : blocs de commentaires // de plus de trois lignes"
        printf '%s' "$trouve"
    fi
}
verifier_blocs_longs

# Mots de remplissage : avertissement. Grep sur toute la ligne, chaînes et
# code compris, tests compris : ne filtre pas davantage.
grep_avertissement -i "mots de remplissage dans les .rs/.js de src/" \
    "(^|[^a-zàâéèêëîïôûüç])(en effet|afin de|il s'agit|notamment|tout simplement|il convient|à noter|bien sûr)" \
    "$LISTE_CODE"

echo
if [ "$ECHECS" -eq 0 ]; then
    echo "Qualité passée."
    exit 0
else
    echo "Qualité en échec : $ECHECS vérification(s) bloquante(s) en défaut."
    exit 1
fi
