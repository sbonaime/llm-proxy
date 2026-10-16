/*
Le harnais commun aux vérifications de la page d'état : un DOM réduit à ce que
la page touche, le script de la page chargé tel quel et un état de départ sans
trafic.

Le script est évalué en portée globale, de sorte que les fonctions de la page
(`afficherBilan`, `afficherModeles`...) soient visibles depuis chaque fichier de
vérification sans avoir à les exporter une par une.

Les fichiers sont découpés par position dans le script d'origine, pas par carte :
les cas se passent l'état du faux DOM, regrouper par carte les réordonnerait.
*/

const fs = require("fs");
const path = require("path");

/* Le compte des vérifications réellement passées. Le script annonçait un
   nombre en dur, qui ne bougeait pas quand on ajoutait des cas : on le lisait
   comme une mesure alors que c'était une constante. */
let verifications = 0;
const assert = new Proxy(require("assert"), {
  get(module, nom) {
    const membre = module[nom];
    if (typeof membre !== "function") {
      return membre;
    }
    return function (...arguments_) {
      verifications += 1;
      return membre.apply(module, arguments_);
    };
  },
});

/* Les fichiers du script, dans l'ordre où `assemblage.rs` les réunit. */
const FICHIERS = ["format.js", "courbe.js", "quota.js", "modeles.js",
                  "criteres.js", "cartes.js", "regulateur.js", "compte-plafonds.js",
                  "compte-allure.js", "compte.js", "reglages.js", "fenetres.js", "bilan.js",
                  "empreinte.js", "page.js"];
function lireScript(fichier) {
  const chemin = path.join(__dirname, "..", "..", "..", "src", "http", "etat", "js", fichier);
  return fs.readFileSync(chemin, "utf8");
}

const source = FICHIERS.map(lireScript).join("");

/*
Les onze fichiers finissent dans un seul script : deux fonctions de même nom ne
lèvent rien, la dernière chargée gagne et l'autre disparaît sans bruit. C'est
arrivé une fois avec `ligneAttente`, présent dans le régulateur et dans le
bilan. Le doublon s'arrête ici plutôt qu'au premier symptôme.
*/
const noms = [...source.matchAll(/^function ([A-Za-z_$][\w$]*)/gm)].map(function (t) {
  return t[1];
});
const doublons = noms.filter(function (nom, rang) {
  return noms.indexOf(nom) !== rang;
});
if (doublons.length > 0) {
  throw new Error("fonctions en double dans les fichiers js : " + doublons.join(", "));
}

/*
Une carte factice. `innerHTML` relit les plis à chaque écriture, comme le
ferait le navigateur : c'est la seule mécanique du DOM dont la page dépende
vraiment, le report des plis ouverts d'un relevé au suivant.
*/
function carteFactice() {
  const el = { textContent: "", _html: "", _plis: [], _ecritures: 0 };
  Object.defineProperty(el, "innerHTML", {
    get: () => el._html,
    set(html) {
      el._ecritures += 1;
      el._html = html;
      el._plis = [...html.matchAll(/<details[^>]*data-cle="([^"]+)"/g)]
        .map(function (trouve) {
          return { open: false, dataset: { cle: trouve[1] } };
        });
    },
  });
  el.querySelectorAll = function (selecteur) {
    /* Les niveaux de barre ne sont pas modélisés. */
    if (selecteur.startsWith(".niveau")) {
      return [];
    }
    if (selecteur !== "details[open]") {
      return el._plis;
    }
    return el._plis.filter(function (pli) { return pli.open; });
  };
  /* La courbe du quota écrit ses points par attribut, pas par innerHTML. */
  el._attrs = {};
  el.setAttribute = (nom, valeur) => { el._attrs[nom] = valeur; };
  el.getAttribute = (nom) => el._attrs[nom];
  return el;
}

const cartes = {};

/* La carte d'un identifiant, créée au premier accès comme le ferait le DOM. */
function carte(id) {
  if (!cartes[id]) {
    cartes[id] = carteFactice();
    /* Les plis gardés au stockage sont rangés sous cet id. */
    cartes[id].id = id;
  }
  return cartes[id];
}

globalThis.document = {
  getElementById: carte,
  querySelector: () => ({ textContent: "" }),
  querySelectorAll: () => [],
  addEventListener() {},
};
globalThis.window = { addEventListener() {} };
globalThis.location = { hash: "" };
/* L'historique du quota s'y range pour survivre au passage sur une autre page. */
globalThis.localStorage = {};
globalThis.setInterval = () => 0;
/* Un vrai minuteur relancerait le relevé sans fin et Node ne rendrait pas la main. */
globalThis.setTimeout = () => 0;
globalThis.clearTimeout = () => {};
/*
Le premier relevé part au chargement du script : il est neutralisé ici, la
vérification appelant elle-même la fonction d'affichage.
*/
function promesseMuette() {
  return {
    then: promesseMuette,
    catch: promesseMuette,
    finally: promesseMuette,
  };
}
globalThis.fetch = promesseMuette;

/* Portée globale, pour que chaque fichier de vérification y accède. */
(0, eval)(source);

const base = {
  requetes_traitees: 0,
  corrections: [],
  refus_429: [],
  erreurs_client: [],
  passes_traduction: 0,
  fonctionne_depuis_secs: 3600,
  fonctionnement_cumule_secs: 3600,
  compte_depuis: null,
  sluicer: {
    plafonds: { tpm: null, tpm_modeles: [], rpm: [], compte_aligne: false, rpd: [], tpd: [],
                cle_refusee: null },
    fenetres: [],
    en_cours: [],
    compteurs: { portillon: 0, reprise: 0, panne: 0, spreader: 0, total_ms: 0, occupe_ms: 0,
                 ms_retenue: 0, ms_reprise: 0, refus_apres_retenue: 0, reprise_palier_secs: 6 },
    prediction: { derniere_ecart_pct: null, tours_connus: 0 },
    journee: [],
    journee_relevee_il_y_a_secs: null,
  },
};

/* Un modèle de la carte "modèles", réduit aux champs que le débit regarde. La
   disponibilité est sans mesure : les cas qui la jugent posent la leur. */
function modele(nom, minute, habituel, creux) {
  return {
    modele: nom, requetes: 12, requetes_minute: 6,
    latence_p50_ms: null, latence_p95_ms: null, pic_contexte_pct: null,
    debit_minute: minute, debit_habituel: habituel,
    debit_creux: creux === undefined ? minute : creux,
    /* Repli en caractères, posé par les cas qui s'en servent : sur un appel
       d'outil Albert ne compte aucun jeton de sortie. */
    debit_caracteres_minute: null, debit_caracteres_habituel: null,
    dispo: dispo(null, 0, 0, 0),
  };
}

/* Une disponibilité de modèle : les seaux horaires tels que `/status` les rend.
   `jour` nul vaut "aucune requête sur la fenêtre", jamais "tout va bien" : le
   proxy ne rend alors aucun taux et `aboutis` est nul avec lui. */
function dispo(jour, pannes, refus, aboutis) {
  return {
    heure_pct: jour, jour_pct: jour, semaine_pct: jour,
    aboutis_jour: aboutis === undefined ? 100 : aboutis,
    pannes_jour: pannes, refus_jour: refus,
  };
}

module.exports = {
  assert,
  cartes,
  base,
  modele,
  dispo,
  total: () => verifications,
};
