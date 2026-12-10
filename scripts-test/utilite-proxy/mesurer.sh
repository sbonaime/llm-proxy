#!/usr/bin/env bash
#
# Nom : mesurer.sh
# Description : Envoie chaque cas à Albert en direct puis par le proxy, pour
#               savoir quels contournements servent encore.
# Auteur : O. Booklage
# Date : Septembre 2026
# Licence : MIT
#
# Verdicts :
#   inutile     accepté en direct
#   nécessaire  refusé en direct, accepté par le proxy
#   sans effet  refusé des deux côtés
#   à rejouer   ni accepté ni refusé : 401, 403, 429, 5xx ou coupure
#
# Un cas qui a un fichier .jq doit aussi satisfaire ce filtre.
#
# Les réponses brutes sont conservées : la conclusion reste vérifiable quand
# Albert aura changé ses modèles.
#
set -euo pipefail

DOSSIER="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RACINE="$(cd "${DOSSIER}/../.." && pwd)"

# Les quatre modèles de conversation du catalogue Albert, relevés le 2026-12-02.
# L'OCR et l'audio sont écartés.
MODELES=(
  "openweight-large"
  "openweight-medium"
  "openweight-small"
  "openweight-code"
)

# Réglages par défaut, tous surchargeables en option.
# L'attente tient sous le plafond de requêtes par minute le plus bas du compte :
# 7 s sur un seul modèle, 1 s quand les modèles alternent.
passes=3
attente_requete=""
attente_passe=0
proxy="http://127.0.0.1:8080"
# Passe à 1 avec --publier : les résultats sont recopiés dans mesurer.md.
publier=0

# Codeberg retire un fond posé par `style` mais garde `<mark>` et la couleur
# du texte (vérifié le 2026-10-18). Ce vert contraste à 4 contre 1 sur les
# fonds clair et sombre de Codeberg, comme sur le jaune de `<mark>`.
NECESSAIRE_SURLIGNE='<mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark>'

rouge=$'\033[0;31m'
vert=$'\033[0;32m'
jaune=$'\033[0;33m'
gris=$'\033[0;90m'
neutre=$'\033[0m'


afficher_aide() {
  cat <<'AIDE'
Usage : mesurer.sh [options]

  --passes N            nombre de passes (défaut : 3)
  --attente-requete S   secondes entre deux requêtes (défaut : 1, ou 7
                        sur un seul modèle)
  --attente-passe S     secondes entre deux passes (défaut : 0)
  --modele NOM          ne mesurer que ce modèle, répétable
  --proxy URL           proxy à comparer (défaut : http://127.0.0.1:8080)
  --publier             recopier les résultats dans mesurer.md, tous
                        les modèles seulement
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
      --proxy) proxy="${2%/}"; shift 2 ;;
      --publier) publier=1; shift ;;
      --aide|-h) afficher_aide; exit 0 ;;
      *) echo "Option inconnue : $1" >&2; afficher_aide >&2; exit 2 ;;
    esac
  done
  if [ ${#modeles_demandes[@]} -gt 0 ]; then
    # Un tableau partiel effacerait les autres modèles de mesurer.md.
    if [ "${publier}" -eq 1 ]; then
      echo "--publier demande tous les modèles, sans --modele." >&2
      exit 2
    fi
    MODELES=("${modeles_demandes[@]}")
  fi
  if [ -z "${attente_requete}" ]; then
    attente_requete=1
    if [ ${#MODELES[@]} -eq 1 ]; then attente_requete=7; fi
  fi
}


# Charge ALBERT_API_URL et ALBERT_API_KEY depuis l'environnement, sinon
# depuis le .env du dépôt. La clé n'est jamais affichée, sa provenance si.
charger_configuration() {
  origine_cle="l'environnement"
  if [ -z "${ALBERT_API_KEY:-}" ] && [ -f "${RACINE}/.env" ]; then
    # shellcheck disable=SC1091
    set -a; source "${RACINE}/.env"; set +a
    origine_cle="${RACINE}/.env"
  fi
  # Clé encodée par ALBERT_API_KEY_CRYPT : le proxy la rend en clair.
  if [[ "${ALBERT_API_KEY:-}" == crypt:* ]]; then
    ALBERT_API_KEY="$(cd "${RACINE}" && cargo run --quiet -- --key)"
  fi
  # Même défaut que le proxy (src/config/mod.rs).
  ALBERT_API_URL="${ALBERT_API_URL:-https://albert.api.etalab.gouv.fr/v1}"
  : "${ALBERT_API_KEY:?ALBERT_API_KEY manque : à poser dans le .env ou dans le shell}"
}


# Arrête la mesure si l'appel direct échoue : avec une clé refusée, aucun cas
# ne se compare.
verifier_cle() {
  local code
  code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 \
    -H "Authorization: Bearer ${ALBERT_API_KEY}" "${ALBERT_API_URL}/models" || true)"
  if [ "${code}" != "200" ]; then
    echo "Appel direct refusé : HTTP ${code} sur ${ALBERT_API_URL}/models." >&2
    echo "Vérifier ALBERT_API_KEY, lue dans ${origine_cle}." >&2
    exit 1
  fi
}


# Arrête la mesure si le proxy a des corrections coupées : un cas refusé des
# deux côtés passerait pour "sans effet" au lieu de "nécessaire". Une clé
# absente de /status vient d'une version où la correction est toujours active.
verifier_corrections() {
  local coupees
  coupees="$(curl -s --max-time 5 "${proxy}/status" | jq -r '.config
    | {RETRAIT_TOOL_CALLS_VIDES: .retrait_tool_calls_vides,
       TOOL_CALL_ID_REWRITE: .tool_call_id_rewrite,
       TOOL_USER_BRIDGE: .tool_user_bridge}
    | to_entries | map(select(.value == false) | .key) | join(" ")')" || {
    echo "Lecture de ${proxy}/status impossible : lancer le proxy avec STATUS_ENABLED=true." >&2
    exit 1
  }
  if [ -n "${coupees}" ]; then
    echo "Corrections coupées sur le proxy : ${coupees}." >&2
    echo "Relancer le proxy avec chacune à true." >&2
    exit 1
  fi
}


# Envoie un cas par une voie, direct ou proxy. Affiche le code HTTP, ou
# "contenu" si le filtre .jq échoue.
envoyer_cas() {
  local fichier_cas="$1" modele="$2" voie="$3" sortie="$4"
  local corps code critere="${fichier_cas%.json}.jq"
  local adresse="${ALBERT_API_URL}"
  local en_tetes=(-H "Content-Type: application/json")
  corps="$(sed "s/MODELE/${modele}/" "${fichier_cas}")"

  # La clé Albert ne part pas vers le proxy : il a la sienne.
  if [ "${voie}" = "proxy" ]; then
    adresse="${proxy}/v1"
  else
    en_tetes+=(-H "Authorization: Bearer ${ALBERT_API_KEY}")
  fi

  # Sans réponse, curl écrit lui-même 000.
  code="$(curl -s -o "${sortie}" -w '%{http_code}' \
    --max-time 60 \
    -X POST "${adresse}/chat/completions" \
    "${en_tetes[@]}" \
    -d "${corps}" || true)"

  if [ "${code}" = "200" ] && [ -f "${critere}" ] \
    && ! jq -e -f "${critere}" "${sortie}" > /dev/null 2>&1; then
    code="contenu"
  fi
  echo "${code}"
}


# Joue une passe, en direct puis par le proxy, et note les codes au relevé.
jouer_une_passe() {
  local numero="$1" dossier_passe="$2" releve="$3"
  mkdir -p "${dossier_passe}"

  # Un cas sur tous les modèles, puis le suivant : deux requêtes au même
  # modèle sont ainsi espacées.
  for fichier_cas in "${DOSSIER}"/cas/*.json; do
    local cas modele voie code sortie
    cas="$(basename "${fichier_cas}" .json)"
    printf '  %s%-26s%s' "${gris}" "${cas}" "${neutre}"
    for modele in "${MODELES[@]}"; do
      for voie in direct proxy; do
        sortie="${dossier_passe}/${modele}__${cas}__${voie}.json"
        code="$(envoyer_cas "${fichier_cas}" "${modele}" "${voie}" "${sortie}")"
        echo "${cas};${modele};${voie};${code}" >> "${releve}"

        if [ "${code}" = "200" ]; then
          printf '%s.%s' "${vert}" "${neutre}"
        else
          printf '%s%s%s' "${rouge}" "${code:0:1}" "${neutre}"
        fi
        sleep "${attente_requete}"
      done
      printf ' '
    done
    printf '\n'
  done
}


# Compte acceptés, refusés et total d'une voie. Tout autre code, 403 ou 429
# par exemple, n'est ni l'un ni l'autre.
compter_codes() {
  local releve="$1" cas="$2" modele="$3" voie="$4"
  awk -F';' -v cas="${cas}" -v modele="${modele}" -v voie="${voie}" '
    $1 == cas && $2 == modele && $3 == voie {
      total++
      if ($4 == "200") acceptes++
      else if ($4 == "400" || $4 == "422" || $4 == "contenu") refuses++
    }
    END { print acceptes + 0, refuses + 0, total + 0 }' "${releve}"
}


# Rend le verdict d'un couple cas/modèle. Verdicts décrits en tête de script.
verdict_du_couple() {
  local releve="$1" cas="$2" modele="$3"
  local ok_direct refus_direct total_direct ok_proxy refus_proxy total_proxy
  read -r ok_direct refus_direct total_direct \
    <<< "$(compter_codes "${releve}" "${cas}" "${modele}" direct)"
  read -r ok_proxy refus_proxy total_proxy \
    <<< "$(compter_codes "${releve}" "${cas}" "${modele}" proxy)"

  if [ $((ok_direct + refus_direct)) -lt "${total_direct}" ] \
    || [ $((ok_proxy + refus_proxy)) -lt "${total_proxy}" ]; then
    echo "à rejouer"
  elif [ "${ok_direct}" -eq "${total_direct}" ] \
    && [ "${ok_proxy}" -eq "${total_proxy}" ]; then
    echo "inutile"
  elif [ "${ok_direct}" -eq 0 ] && [ "${ok_proxy}" -eq "${total_proxy}" ]; then
    echo "nécessaire"
  elif [ "${ok_direct}" -eq 0 ] && [ "${ok_proxy}" -eq 0 ]; then
    echo "sans effet"
  else
    echo "instable direct ${ok_direct}/${total_direct} proxy ${ok_proxy}/${total_proxy}"
  fi
}


# Rend le motif du premier échec d'une voie, tel que le serveur l'écrit.
#
# Un code 400 seul ne dit pas ce qui a été refusé : le motif peut porter sur
# le cas testé comme sur un défaut du scénario. Sans lui, un refus se lit de
# travers.
motif_du_refus() {
  local dossier="$1" cas="$2" modele="$3" voie="$4"
  local reponse motif critere="${DOSSIER}/cas/${cas}.jq"
  for reponse in "${dossier}"/passe-*/"${modele}__${cas}__${voie}.json"; do
    [ -f "${reponse}" ] || continue
    # Le proxy refuse en texte brut : sans JSON, prendre la première ligne.
    motif="$(jq -rc '.detail.error.message // .detail // .error.message // .error // empty' \
      "${reponse}" 2> /dev/null | head -1 || head -1 "${reponse}")"
    if [ -z "${motif}" ] && [ -f "${critere}" ] \
      && ! jq -e -f "${critere}" "${reponse}" > /dev/null 2>&1; then
      motif="filtre .jq non satisfait, contenu : $(jq -rc \
        '.choices[0].message.content // empty' "${reponse}" 2> /dev/null \
        | tr '\n' ' ' || true)"
    fi
    if [ -n "${motif}" ]; then
      echo "${motif}" | cut -c1-110
      return
    fi
  done
}


# Écrit le résumé horodaté et l'affiche. La date compte autant que le
# résultat : "accepté aujourd'hui" est une propriété qui se périme.
ecrire_resume() {
  local releve="$1" resume="$2" horodatage="$3"
  {
    echo "## Résultats"
    echo
    echo "Mesuré le ${horodatage}, ${passes} passe(s) par couple cas/modèle,"
    echo "en direct sur ${ALBERT_API_URL}, puis par le proxy ${proxy}."
    echo
    echo "- inutile : accepté en direct."
    echo "- nécessaire : refusé en direct, accepté par le proxy."
    echo "- sans effet : refusé des deux côtés."
    echo "- à rejouer : ni accepté ni refusé (401, 403, 429, 5xx ou coupure)."
    echo "- Utilité : modèles où la fonctionnalité est nécessaire. Un seul suffit"
    echo "  à la garder. Aucun : elle est inutile et peut devenir optionnelle,"
    echo "  sauf si un modèle la refuse des deux côtés (sans effet)."
    echo "  Aucun et un modèle à rejouer : pas de conclusion."
    echo
    printf '| Cas |'
    for modele in "${MODELES[@]}"; do printf ' %s |' "${modele}"; done
    printf ' Utilité |\n|---|'
    for _ in "${MODELES[@]}"; do printf '%s' '---|'; done
    printf '%s\n' '---|'

    for fichier_cas in "${DOSSIER}"/cas/*.json; do
      local cas verdict note utiles=0 sans_effet=0 a_rejouer=0
      cas="$(basename "${fichier_cas}" .json)"
      printf '| `%s` |' "${cas}"
      for modele in "${MODELES[@]}"; do
        verdict="$(verdict_du_couple "${releve}" "${cas}" "${modele}")"
        if [ "${verdict}" = "sans effet" ]; then sans_effet=$((sans_effet + 1)); fi
        if [ "${verdict}" = "à rejouer" ]; then a_rejouer=$((a_rejouer + 1)); fi
        # Surlignée : c'est la case qui oblige à garder la fonctionnalité.
        if [ "${verdict}" = "nécessaire" ]; then
          utiles=$((utiles + 1))
          verdict="${NECESSAIRE_SURLIGNE}"
        fi
        printf ' %s |' "${verdict}"
      done
      note="inutile"
      if [ "${utiles}" -gt 0 ]; then
        note="${NECESSAIRE_SURLIGNE}"
      elif [ "${a_rejouer}" -gt 0 ]; then
        # Un modèle non mesuré peut être celui qui la rend nécessaire.
        note="à rejouer"
      elif [ "${sans_effet}" -gt 0 ]; then
        note="sans effet"
      fi
      printf ' %s/%s, %s |\n' "${utiles}" "${#MODELES[@]}" "${note}"
    done

    echo
    echo "### Motifs des refus, tels que le serveur les écrit"
    echo
    for fichier_cas in "${DOSSIER}"/cas/*.json; do
      local cas voie motif
      cas="$(basename "${fichier_cas}" .json)"
      for modele in "${MODELES[@]}"; do
        for voie in direct proxy; do
          motif="$(motif_du_refus "$(dirname "${releve}")" "${cas}" "${modele}" "${voie}")"
          if [ -n "${motif}" ]; then
            printf -- '- `%s` / `%s` / %s : %s\n' "${cas}" "${modele}" "${voie}" "${motif}"
          fi
        done
      done
    done

    echo
    echo "Réponses brutes dans \`resultats/${horodatage}/\`, hors du dépôt."
    echo "Un refus ne se lit qu'avec son motif : il peut porter sur le cas"
    echo "testé comme sur un défaut du scénario."
  } > "${resume}"

  echo
  cat "${resume}"
}


# Avec --publier, remplace dans mesurer.md tout ce qui suit le repère par le
# résumé.
publier_resume() {
  local resume="$1" page="${DOSSIER}/mesurer.md"
  local repere="<!-- mesurer.sh --publier réécrit tout ce qui suit. -->"
  if [ "${publier}" -eq 0 ]; then
    return
  fi
  if ! grep -qxF "${repere}" "${page}"; then
    echo "Repère absent de ${page} : page non mise à jour." >&2
    return
  fi
  {
    awk -v repere="${repere}" '{ print } $0 == repere { exit }' "${page}"
    echo
    cat "${resume}"
  } > "${page}.tmp"
  mv "${page}.tmp" "${page}"
  echo "Résultats recopiés dans ${page}"
}


main() {
  analyser_options "$@"
  charger_configuration
  verifier_cle
  curl -s -o /dev/null --max-time 5 "${proxy}/v1/models" \
    || { echo "Pas de proxy sur ${proxy}." >&2; exit 1; }
  verifier_corrections

  local horodatage dossier_resultats releve resume
  horodatage="$(date +%Y-%m-%d_%H-%M)"
  dossier_resultats="${DOSSIER}/resultats/${horodatage}"
  releve="${dossier_resultats}/releve.csv"
  resume="${dossier_resultats}/resume.md"
  mkdir -p "${dossier_resultats}"
  echo "cas;modele;voie;code_http" > "${releve}"

  # Deux secondes par réponse, relevées le 2026-10-11.
  local fichiers_cas=("${DOSSIER}"/cas/*.json)
  local requetes=$((${#fichiers_cas[@]} * ${#MODELES[@]} * passes * 2))
  local minutes=$(((requetes * (attente_requete + 2) + 59) / 60))

  echo "Mesure des contournements d'Albert"
  echo "  Envoie chaque cas en direct puis par le proxy et dit, par modèle,"
  echo "  si le contournement est nécessaire."
  echo "  ${#MODELES[@]} modèle(s), ${passes} passe(s), ${requetes} requêtes."
  echo "  Durée : environ ${minutes} minute(s)."
  echo "  Clé Albert lue dans ${origine_cle}."
  echo "  Résultats dans ${dossier_resultats}"
  echo

  for numero in $(seq 1 "${passes}"); do
    echo "${jaune}Passe ${numero}/${passes}${neutre}"
    jouer_une_passe "${numero}" "${dossier_resultats}/passe-${numero}" "${releve}"
    if [ "${numero}" -lt "${passes}" ] && [ "${attente_passe}" -gt 0 ]; then
      sleep "${attente_passe}"
    fi
  done

  ecrire_resume "${releve}" "${resume}" "${horodatage}"
  publier_resume "${resume}"
}

main "$@"
