#!/usr/bin/env bash
#
# Nom : mesurer.sh
# Description : Mesure quels contournements d'Albert servent encore, en
#               envoyant chaque cas directement à l'API Albert, sans passer
#               par le proxy, sur tous les modèles du catalogue.
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
# Un cas accepté par tous les modèles sur plusieurs passes est candidat à la
# suppression du contournement correspondant. Un cas refusé, ne serait-ce que
# par un modèle, prouve que le contournement sert encore.
#
# Les réponses brutes sont conservées : la conclusion reste vérifiable quand
# Albert aura changé ses modèles.
#
set -euo pipefail

DOSSIER="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RACINE="$(cd "${DOSSIER}/../.." && pwd)"

# Les six modèles de conversation du catalogue Albert, relevés le 2026-09-04.
# Les modèles OCR et audio n'acceptent pas /chat/completions.
MODELES=(
  "openweight-large"
  "openweight-medium"
  "openweight-small"
  "openweight-code"
  "deepseek-v4-flash"
  "gemma-4-31b-it"
)

# Réglages par défaut, tous surchargeables en option.
# L'attente entre requêtes tient le plafond de 10 requêtes par minute
# d'openweight-large, le plus bas du compte.
passes=3
attente_requete=7
attente_passe=0

rouge=$'\033[0;31m'
vert=$'\033[0;32m'
jaune=$'\033[0;33m'
gris=$'\033[0;90m'
neutre=$'\033[0m'


afficher_aide() {
  cat <<'AIDE'
Usage : mesurer.sh [options]

  --passes N            nombre de passes (défaut : 3)
  --attente-requete S   secondes entre deux requêtes (défaut : 7)
  --attente-passe S     secondes entre deux passes (défaut : 0)
  --modele NOM          ne mesurer que ce modèle, répétable
  --aide                afficher cette aide

Une passe unique ne prouve rien : Albert route derrière et une requête isolée
n'échantillonne qu'une décision de routage. Pour une mesure étalée dans le
temps, rejouer le script à plusieurs jours d'intervalle et comparer les
résumés horodatés.
AIDE
}


analyser_options() {
  local modeles_demandes=()
  while [ $# -gt 0 ]; do
    case "$1" in
      --passes) passes="$2"; shift 2 ;;
      --attente-requete) attente_requete="$2"; shift 2 ;;
      --attente-passe) attente_passe="$2"; shift 2 ;;
      --modele) modeles_demandes+=("$2"); shift 2 ;;
      --aide|-h) afficher_aide; exit 0 ;;
      *) echo "Option inconnue : $1" >&2; afficher_aide >&2; exit 2 ;;
    esac
  done
  if [ ${#modeles_demandes[@]} -gt 0 ]; then
    MODELES=("${modeles_demandes[@]}")
  fi
}


# Charge ALBERT_API_URL et ALBERT_API_KEY depuis l'environnement, sinon
# depuis le .env du dépôt. La clé n'est jamais affichée.
charger_configuration() {
  if [ -z "${ALBERT_API_KEY:-}" ] && [ -f "${RACINE}/.env" ]; then
    # shellcheck disable=SC1091
    set -a; source "${RACINE}/.env"; set +a
  fi
  : "${ALBERT_API_URL:?ALBERT_API_URL absent de l'environnement et du .env}"
  : "${ALBERT_API_KEY:?ALBERT_API_KEY absent de l'environnement et du .env}"
}


# Envoie un cas à un modèle et écrit la réponse brute. Affiche le code HTTP.
envoyer_cas() {
  local fichier_cas="$1" modele="$2" sortie="$3"
  local corps
  corps="$(sed "s/MODELE/${modele}/" "${fichier_cas}")"

  curl -s -o "${sortie}" -w '%{http_code}' \
    --max-time 60 \
    -X POST "${ALBERT_API_URL}/chat/completions" \
    -H "Authorization: Bearer ${ALBERT_API_KEY}" \
    -H "Content-Type: application/json" \
    -d "${corps}" || echo "000"
}


# Rejoue tous les cas sur tous les modèles en une passe et note les codes HTTP
# dans le fichier de relevé.
jouer_une_passe() {
  local numero="$1" dossier_passe="$2" releve="$3"
  mkdir -p "${dossier_passe}"

  for modele in "${MODELES[@]}"; do
    printf '  %s%-18s%s' "${gris}" "${modele}" "${neutre}"
    for fichier_cas in "${DOSSIER}"/cas/*.json; do
      local cas code sortie
      cas="$(basename "${fichier_cas}" .json)"
      sortie="${dossier_passe}/${modele}__${cas}.json"
      code="$(envoyer_cas "${fichier_cas}" "${modele}" "${sortie}")"
      echo "${cas};${modele};${code}" >> "${releve}"

      if [ "${code}" = "200" ]; then
        printf '%s.%s' "${vert}" "${neutre}"
      else
        printf '%s%s%s' "${rouge}" "${code:0:1}" "${neutre}"
      fi
      sleep "${attente_requete}"
    done
    printf '\n'
  done
}


# Rend un verdict par couple cas/modèle : accepté partout, refusé partout, ou
# instable. Seul "refusé" prouve qu'un contournement sert encore ; "instable"
# est le cas que plusieurs passes servent justement à débusquer.
verdict_du_couple() {
  local releve="$1" cas="$2" modele="$3"
  local codes total ok
  codes="$(grep "^${cas};${modele};" "${releve}" | cut -d';' -f3)"
  total="$(echo "${codes}" | grep -c .)"
  ok="$(echo "${codes}" | grep -c '^200$' || true)"

  if [ "${ok}" -eq "${total}" ]; then
    echo "accepté"
  elif [ "${ok}" -eq 0 ]; then
    echo "refusé"
  else
    echo "instable ${ok}/${total}"
  fi
}


# Rend le motif du premier refus trouvé pour ce couple, tel qu'Albert l'écrit.
#
# Un code 400 seul ne dit pas ce qui a été refusé : le motif peut porter sur
# le cas testé comme sur un défaut du scénario. Sans lui, un refus se lit de
# travers.
motif_du_refus() {
  local dossier="$1" cas="$2" modele="$3"
  local reponse
  for reponse in "${dossier}"/passe-*/"${modele}__${cas}.json"; do
    [ -f "${reponse}" ] || continue
    jq -r '.detail.error.message // .detail // empty' "${reponse}" 2>/dev/null \
      | head -1 | cut -c1-110
    return
  done
}


# Écrit le résumé horodaté et l'affiche. La date compte autant que le
# résultat : "accepté aujourd'hui" est une propriété qui se périme.
ecrire_resume() {
  local releve="$1" resume="$2" horodatage="$3"
  {
    echo "# Contournements d'Albert : ce que la mesure dit"
    echo
    echo "Mesuré le ${horodatage}, ${passes} passe(s) par couple cas/modèle,"
    echo "en direct sur ${ALBERT_API_URL}, sans passer par le proxy."
    echo
    printf '| Cas |'
    for modele in "${MODELES[@]}"; do printf ' %s |' "${modele}"; done
    printf '\n|---|'
    for _ in "${MODELES[@]}"; do printf '%s' '---|'; done
    printf '\n'

    for fichier_cas in "${DOSSIER}"/cas/*.json; do
      local cas
      cas="$(basename "${fichier_cas}" .json)"
      printf '| `%s` |' "${cas}"
      for modele in "${MODELES[@]}"; do
        printf ' %s |' "$(verdict_du_couple "${releve}" "${cas}" "${modele}")"
      done
      printf '\n'
    done

    echo
    echo "## Motifs des refus, tels qu'Albert les écrit"
    echo
    for fichier_cas in "${DOSSIER}"/cas/*.json; do
      local cas
      cas="$(basename "${fichier_cas}" .json)"
      for modele in "${MODELES[@]}"; do
        if [[ "$(verdict_du_couple "${releve}" "${cas}" "${modele}")" != accepté ]]; then
          printf -- '- `%s` / `%s` : %s\n' "${cas}" "${modele}" \
            "$(motif_du_refus "$(dirname "${releve}")" "${cas}" "${modele}")"
        fi
      done
    done

    echo
    echo "Réponses brutes conservées à côté de ce fichier."
    echo "Un refus ne se lit qu'avec son motif : il peut porter sur le cas"
    echo "testé comme sur un défaut du scénario."
  } > "${resume}"

  echo
  cat "${resume}"
}


main() {
  analyser_options "$@"
  charger_configuration

  local horodatage dossier_resultats releve resume
  horodatage="$(date +%Y-%m-%d_%H-%M)"
  dossier_resultats="${DOSSIER}/resultats/${horodatage}"
  releve="${dossier_resultats}/releve.csv"
  resume="${dossier_resultats}/resume.md"
  mkdir -p "${dossier_resultats}"
  echo "cas;modele;code_http" > "${releve}"

  echo "Mesure des contournements d'Albert"
  echo "  ${#MODELES[@]} modèle(s), ${passes} passe(s), résultats dans"
  echo "  ${dossier_resultats}"
  echo

  for numero in $(seq 1 "${passes}"); do
    echo "${jaune}Passe ${numero}/${passes}${neutre}"
    jouer_une_passe "${numero}" "${dossier_resultats}/passe-${numero}" "${releve}"
    if [ "${numero}" -lt "${passes}" ] && [ "${attente_passe}" -gt 0 ]; then
      sleep "${attente_passe}"
    fi
  done

  ecrire_resume "${releve}" "${resume}" "${horodatage}"
}

main "$@"
