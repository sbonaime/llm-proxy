#!/usr/bin/env node
/*
Vérifie hors navigateur les deux endroits où la page d'état porte un jugement
plutôt qu'un chiffre : le verdict du bilan, et le signalement d'un modèle
ralenti. L'un sert à décider de garder le proxy, l'autre à ne pas lui imputer
une lenteur d'Albert. Tous deux doivent rester justes, y compris quand la
réponse honnête est "le direct aurait suffi".

Aucune dépendance : `node scripts-test/test_page_etat.js`. Le script de la
page est chargé tel quel, avec un DOM réduit à ce qu'il touche.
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
                  "cartes.js", "regulateur.js", "compte.js", "reglages.js",
                  "fenetres.js", "bilan.js", "page.js"];
function lireScript(fichier) {
  const chemin = path.join(__dirname, "..", "src", "http", "etat", "js", fichier);
  return fs.readFileSync(chemin, "utf8");
}

const source = FICHIERS.map(lireScript).join("");

/*
Une carte factice. `innerHTML` relit les plis à chaque écriture, comme le
ferait le navigateur : c'est la seule mécanique du DOM dont la page dépende
vraiment, le report des plis ouverts d'un relevé au suivant.
*/
function carteFactice() {
  const el = { textContent: "", _html: "", _plis: [] };
  Object.defineProperty(el, "innerHTML", {
    get: () => el._html,
    set(html) {
      el._html = html;
      el._plis = [...html.matchAll(/<details[^>]*data-cle="([^"]+)"/g)]
        .map(function (trouve) {
          return { open: false, dataset: { cle: trouve[1] } };
        });
    },
  });
  el.querySelectorAll = function (selecteur) {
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
  }
  return cartes[id];
}

globalThis.document = {
  getElementById: carte,
  querySelector: () => ({ textContent: "" }),
  querySelectorAll: () => [],
};
globalThis.window = { addEventListener() {} };
/* L'historique du quota s'y range pour survivre au passage sur une autre page. */
globalThis.localStorage = {};
globalThis.setInterval = () => 0;
/*
Le premier relevé part au chargement du script : il est neutralisé ici, la
vérification appelant elle-même la fonction d'affichage.
*/
function promesseMuette() {
  return {
    then: promesseMuette,
    catch() {},
  };
}
globalThis.fetch = promesseMuette;

eval(source);

const base = {
  requetes_traitees: 0,
  corrections: [],
  refus_429: [],
  erreurs_client: [],
  passes_traduction: 0,
  fonctionne_depuis_secs: 3600,
  sluicer: {
    plafonds: { tpm: null, tpm_modeles: [], rpm: [], compte_aligne: false, rpd: [], tpd: [] },
    fenetres: [],
    en_cours: [],
    compteurs: { portillon: 0, reprise: 0, panne: 0, spreader: 0, total_ms: 0, occupe_ms: 0,
                 ms_retenue: 0, ms_reprise: 0, refus_apres_retenue: 0, reprise_palier_secs: 6 },
    prediction: { derniere_ecart_pct: null, tours_connus: 0 },
    journee: [],
    journee_relevee_il_y_a_secs: null,
  },
};

/* 1. Aucun trafic : rien à comparer, et la carte ne fabrique pas de verdict. */
afficherBilan(base);
assert.match(cartes.bilan.innerHTML, /rien à comparer/);
assert.strictEqual(cartes["note-bilan"].textContent, "");

/* 2. Trafic propre : le direct aurait fait aussi bien, et la carte le dit. */
afficherBilan({ ...base, requetes_traitees: 500 });
assert.match(cartes["note-bilan"].textContent, /aurait fait aussi bien/);

/*
3. Tous les axes actifs. Les 429 rendus au client sont des échecs du proxy :
   ils se retranchent de ce qu'il revendique avoir encaissé.
*/
afficherBilan({
  ...base,
  requetes_traitees: 200,
  passes_traduction: 400,
  corrections: [
    { nom: "system_replie", total: 15 },          /* rejet Albert : échec certain */
    { nom: "tool_calls_xml", total: 9 },          /* redressement : échec probable */
    { nom: "arguments_json_irreparables", total: 4 }, /* échec du proxy lui-même */
  ],
  refus_429: [{ nom: "TPM", total: 30, derniere_il_y_a_secs: 5 }],
  erreurs_client: [{ nom: "429", total: 2 }, { nom: "500", total: 9 }],
});
const note = cartes["note-bilan"].textContent;
assert.match(note, /15 requêtes refusées en 400/);
assert.match(note, /28 refus 429 pour le client/); /* 30 essuyés moins 2 rendus */
assert.match(note, /400 passes/);
assert.match(note, /9 réponses à redresser/);
/* Les quatre échecs du proxy ne se comptent d'aucun côté. */
assert.doesNotMatch(note, /\b13 réponses|\b19 requêtes/);
assert.match(cartes.bilan.innerHTML, /sur 30 essuyé\(s\), 2 rendu\(s\) au client/);

/*
3 bis. Le jeu de données du stress du 2026-09-02 : 30 retenues du spreader,
aucun 429 derrière, 3 s d'attente par retenue contre le premier palier de
reprise à 6 s. La ligne annonce le gain, la carte du régulateur permet de le
recouper.
*/
afficherBilan({
  ...base,
  requetes_traitees: 39,
  sluicer: {
    ...base.sluicer,
    compteurs: { ...base.sluicer.compteurs, spreader: 30, ms_retenue: 89000 },
  },
});
assert.match(cartes.bilan.innerHTML, /refus évités<\/span><span class="val">30<\/span>/);
assert.match(cartes.bilan.innerHTML, /0 essuyé\(s\) malgré la régulation/);
/* 30 x (6 - 2,97) vaut 91 s, et la reprise n'ayant pas été observée on le dit. */
assert.match(cartes.bilan.innerHTML, /temps gagné<\/span><span class="val">1 min 31 s<\/span>/);
assert.match(cartes.bilan.innerHTML, /3,0 s d'attente au lieu de 6,0 s \(reprise estimée\)/);
assert.match(cartes["note-bilan"].textContent, /a évité 30 refus et fait gagner 1 min 31 s/);

/*
3 ter. Un 429 derrière une retenue dément la régulation : la ligne passe en
avertissement et le verdict nomme la cause, un plafond faux.
*/
afficherBilan({
  ...base,
  requetes_traitees: 100,
  refus_429: [{ nom: "RPM", total: 3, derniere_il_y_a_secs: 5 }],
  sluicer: {
    ...base.sluicer,
    compteurs: { ...base.sluicer.compteurs, portillon: 47, ms_retenue: 47000,
                 reprise: 3, ms_reprise: 19200, refus_apres_retenue: 2 },
  },
});
assert.match(cartes.bilan.innerHTML, /niv warn[^>]*>🛟/);
assert.match(cartes.bilan.innerHTML, /2 essuyé\(s\) malgré la régulation/);
assert.match(cartes["note-bilan"].textContent, /2 ont pris un 429 malgré tout : un plafond est faux/);
/* La reprise mesurée sert alors de référence : 6,4 s contre 1,0 s. */
assert.match(cartes.bilan.innerHTML, /1,0 s d'attente au lieu de 6,4 s/);
assert.doesNotMatch(cartes.bilan.innerHTML, /reprise estimée/);

/*
3 quater. Sans aucune retenue, la ligne reste à zéro et ne prétend rien : le
temps gagné disparaît faute de dénominateur.
*/
afficherBilan({ ...base, requetes_traitees: 100 });
assert.match(cartes.bilan.innerHTML, /refus évités<\/span><span class="val">0<\/span>/);
assert.match(cartes.bilan.innerHTML, /aucune requête retenue/);
assert.ok(!cartes.bilan.innerHTML.includes("temps gagné"));
assert.doesNotMatch(cartes["note-bilan"].textContent, /Le régulateur/);

/*
3 sexies. Les adaptations au tokenizer Mistral ne sont pas des rejets
certains : mesuré le 2026-09-02, openweight-large et -code les acceptent.
*/
afficherBilan({
  ...base,
  requetes_traitees: 7,
  corrections: [
    { nom: "tour_assistant_insere", total: 7 },
    { nom: "identifiants_raccourcis", total: 7 },
  ],
});
assert.match(cartes.bilan.innerHTML, /adaptations tokenizer<\/span><span class="val">14<\/span>/);
/* Elles ne gonflent plus les rejets certains, qui restent à zéro. */
assert.match(cartes.bilan.innerHTML, /rejets évités<\/span><span class="val">0<\/span>/);
assert.doesNotMatch(cartes["note-bilan"].textContent, /14 requêtes refusées en 400/);

/*
3 quinquies. L'ordre des lignes suit la certitude de l'échec évité : le
certain d'abord, le probable ensuite, le possible en dernier.
*/
afficherBilan({
  ...base,
  requetes_traitees: 100,
  passes_traduction: 10,
  corrections: [{ nom: "system_replie", total: 1 }, { nom: "tool_calls_xml", total: 1 }],
  sluicer: { ...base.sluicer, compteurs: { ...base.sluicer.compteurs, spreader: 5 } },
});
const rangs = ["rejets évités", "traduction", "résilience 429", "adaptations tokenizer",
  "redressements"]
  .map(function (mot) { return cartes.bilan.innerHTML.indexOf(mot); });
assert.ok(rangs.every(function (r) { return r >= 0; }), "les cinq lignes sont présentes");
assert.deepStrictEqual(rangs.slice().sort(function (a, b) { return a - b; }), rangs);

/*
4. Albert devenu conforme : les corrections s'éteignent, les raisons
   structurelles subsistent. C'est l'état que le harnais d'Albert vise.
*/
afficherBilan({ ...base, requetes_traitees: 200, passes_traduction: 400 });
assert.match(cartes["note-bilan"].textContent, /Rien à corriger/);
assert.doesNotMatch(cartes["note-bilan"].textContent, /refusées en 400/);

/* --- Signalement des modèles ralentis ------------------------------------ */

function modele(nom, minute, habituel, creux) {
  return {
    modele: nom, requetes: 12, requetes_minute: 6,
    latence_p50_ms: null, latence_p95_ms: null, pic_contexte_pct: null,
    debit_minute: minute, debit_habituel: habituel,
    debit_creux: creux === undefined ? minute : creux,
  };
}

/* 5. Débit effondré face à l'ordinaire du modèle : signalé, et nommé. */
afficherModeles([modele("openweight-code", 2, 22), modele("openweight-medium", 45, 47)]);
assert.match(cartes["note-modeles"].textContent, /openweight-code débite 2 jetons\/s contre 22/);
/* La comparaison reste dans la note, pas sur la ligne, qui n'a pas la place. */
assert.doesNotMatch(cartes.modeles.innerHTML, /au lieu de/);
assert.doesNotMatch(cartes["note-modeles"].textContent, /openweight-medium/);
assert.match(cartes.modeles.innerHTML, /🐢/);

/*
6. Un modèle lent par nature n'est pas un modèle ralenti : la comparaison
   porte sur son propre ordinaire, jamais sur un seuil absolu.
*/
afficherModeles([modele("openweight-lent", 3, 4)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/* 7. Sans ordinaire connu (trop peu d'appels), aucun verdict. */
afficherModeles([modele("openweight-neuf", 2, null)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/*
8. Moyenne flatteuse, creux profond : irrégulier, pas ralenti. C'est le cas
   que la moyenne seule laissait passer.
*/
afficherModeles([modele("openweight-code", 30, 32, 4)]);
assert.match(cartes["note-modeles"].textContent, /irrégulier, jusqu'à 4 jetons\/s/);
assert.match(cartes.modeles.innerHTML, /〰️/);
assert.doesNotMatch(cartes.modeles.innerHTML, /🐢/);

/* 9. Ralenti et creux à la fois : un seul signe, le plus grave. */
afficherModeles([modele("openweight-code", 2, 40, 1)]);
assert.match(cartes.modeles.innerHTML, /🐢/);
assert.doesNotMatch(cartes.modeles.innerHTML, /〰️/);

/*
10. Sous un jeton par seconde, la division entière donne zéro : l'afficher
    tel quel laissait croire à un modèle muet.
*/
afficherModeles([modele("openweight-code", 0, 5, 0)]);
assert.match(cartes.modeles.innerHTML, /moins de 1 j\/s/);
assert.doesNotMatch(cartes.modeles.innerHTML, /\b0 j\/s/);
assert.match(cartes["note-modeles"].textContent, /moins de 1 jeton\/s contre 5 d'ordinaire/);

/*
11. Carte clients : un glyphe par nombre, aucun mot d'unité, et le kilojeton
    au-delà de dix mille pour ne pas ronger la ligne.
*/
afficherClients([
  { client: "Charm-Crush/0.88.0", requetes: 412, corrections: 0, jetons_entree_minute: 1840 },
  { client: "claude-cli/1.2.3", requetes: 308, corrections: 212, jetons_entree_minute: 52683 },
]);
assert.match(cartes.clients.innerHTML, /📥 412/);
assert.match(cartes.clients.innerHTML, /🔧 212/);
/*
`\s` et non une espace : toLocaleString sépare les milliers par une espace
fine insécable, invisible à la lecture du fichier.
*/
assert.match(cartes.clients.innerHTML, /1\s840 j\/min/);
assert.match(cartes.clients.innerHTML, /53 kj\/min/);
assert.doesNotMatch(cartes.clients.innerHTML, /correction|appels/);

/* --- Cartes qui quittent la grille faute d'avoir quelque chose à dire ------ */

/* 12. Sans traduction ni refus 429, les deux cartes disparaissent. */
afficherTraduction({ ...base, passes_traduction: 0 });
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-traduction"].hidden, true);
assert.strictEqual(cartes["carte-retry"].hidden, true);

/* 13. Un seul 429 la fait revenir : son apparition est le signal. */
afficherRetry({
  ...base, throttle: [], reprises_coupees: 0,
  refus_429: [{ nom: "TPM", total: 1, derniere_il_y_a_secs: 3 }],
});
assert.strictEqual(cartes["carte-retry"].hidden, false);
assert.match(cartes.retry.innerHTML, /429 \[TPM\]/);

/* 14. Une reprise coupée compte aussi, même sans 429 listé. */
afficherRetry({ ...base, throttle: [], reprises_coupees: 2 });
assert.strictEqual(cartes["carte-retry"].hidden, false);

/*
13 ter. La carte du régulateur : le décompte occupe la colonne des valeurs,
    qui ne rétrécit pas, la clé tient sans troncature, et le modèle va au
    complément, qui se coupe proprement.
*/
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{
      modele: "deepseek-v4-flash", nature: "spreader",
      depuis_secs: 31, reste_secs: 9,
    }],
  },
});
assert.match(cartes.sluicer.innerHTML, /<span class="val">9 s<\/span>/);
assert.match(cartes.sluicer.innerHTML, /retenue de fin de réponse/);
assert.match(cartes.sluicer.innerHTML, /réponse, deepseek-v4-flash/);
/* La ligne d'attente ne porte pas les mots du compteur cumulé. */
assert.ok(!cartes.sluicer.innerHTML.includes("réponse retenue<"));
/* Le temps déjà écoulé n'est plus affiché : seul le décompte compte. */
assert.ok(!cartes.sluicer.innerHTML.includes("31 s"));
/* Le mot technique reste consultable sans occuper la ligne. */
assert.match(cartes.sluicer.innerHTML, /title="spreader"/);

/*
13 quinquies. Une rafale se replie en une ligne par nature et par modèle.
    Sans ça, soixante-dix requêtes lancées ensemble donnaient vingt-quatre
    lignes identiques qui chassaient les compteurs hors de l'écran.
*/
function rafale(combien, reste) {
  const attentes = [];
  for (let i = 0; i < combien; i += 1) {
    attentes.push({
      modele: "deepseek-v4-flash", nature: "portillon", depuis_secs: 1, reste_secs: reste,
    });
  }
  return attentes;
}
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [...rafale(20, 4), ...rafale(4, 63)],
  },
});
assert.match(cartes.sluicer.innerHTML, /24 retenues/);
assert.match(cartes.sluicer.innerHTML, /requêtes, deepseek-v4-flash/);
/*
Les deux bornes : le plus long seul dirait quand la dernière repart, mais
effacerait la forme de l'attente.
*/
assert.match(cartes.sluicer.innerHTML, /<span class="val">4 s - 1 min 3 s<\/span>/);
/* Une seule ligne, pas vingt-quatre. */
assert.strictEqual((cartes.sluicer.innerHTML.match(/24 retenues/g) || []).length, 1);

/*
13 sexies. Bornes confondues : une seule valeur, et c'est le diagnostic. Des
    attentes qui affichent toutes le même décompte repartiront ensemble.
*/
afficherSluicer({
  ...base,
  sluicer: { ...base.sluicer, en_cours: rafale(7, 21) },
});
assert.match(cartes.sluicer.innerHTML, /7 retenues avant envoi<\/span><span class="val">21 s<\/span>/);
assert.ok(!cartes.sluicer.innerHTML.includes("21 s - "));

/*
13 sexies bis. Le portillon dit quel plafond freine, et deux causes ne se
confondent pas : le même modèle peut attendre l'une le RPM, l'autre le TPM.
*/
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [
      { modele: "openweight-large", nature: "portillon", cause: "RPM", depuis_secs: 1, reste_secs: 6 },
      { modele: "openweight-large", nature: "portillon", cause: "TPM", depuis_secs: 1, reste_secs: 30 },
    ],
  },
});
assert.match(cartes.sluicer.innerHTML, /openweight-large, plafond RPM/);
assert.match(cartes.sluicer.innerHTML, /openweight-large, plafond TPM/);
/* Deux lignes, pas une : les deux plafonds ne se rejoignent pas. */
assert.strictEqual((cartes.sluicer.innerHTML.match(/retenue avant envoi/g) || []).length, 2);
/* La retenue de fin de réponse n'a pas de cause à afficher. */
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{ modele: "m", nature: "spreader", cause: "", depuis_secs: 1, reste_secs: 3 }],
  },
});
assert.ok(!cartes.sluicer.innerHTML.includes("plafond"));

/*
13 sexies ter. Le cumul dit lequel des deux plafonds freine, en complément
de la ligne existante. À zéro retenue, pas de détail : que des zéros.
*/
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    compteurs: { ...base.sluicer.compteurs, portillon: 30, portillon_rpm: 28, portillon_tpm: 2 },
  },
});
assert.match(cartes.sluicer.innerHTML, /dont 28 RPM et 2 TPM/);
afficherSluicer(base);
assert.ok(!cartes.sluicer.innerHTML.includes("RPM et"));

/* 13 septies. Deux modèles ne se mélangent pas : un groupe chacun. */
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [
      ...rafale(3, 5),
      { modele: "openweight-large", nature: "portillon", depuis_secs: 1, reste_secs: 12 },
    ],
  },
});
assert.match(cartes.sluicer.innerHTML, /3 retenues/);
/* Le groupe d'une seule attente garde le libellé au singulier. */
assert.match(cartes.sluicer.innerHTML, /retenue avant envoi<\/span><span class="val">12 s<\/span>/);
assert.match(cartes.sluicer.innerHTML, /requête, openweight-large/);

/*
13 decies. La part de temps à retenir se calcule sur le temps réel, pas sur
    le cumul : vingt requêtes retenues une minute ensemble font vingt minutes
    cumulées pour une minute d'horloge, et la part dépasserait 100 %.
*/
afficherSluicer({
  ...base,
  fonctionne_depuis_secs: 600,
  sluicer: {
    ...base.sluicer,
    compteurs: { ...base.sluicer.compteurs, spreader: 20,
                 total_ms: 1200000, occupe_ms: 60000 },
  },
});
assert.match(cartes.sluicer.innerHTML, /temps à retenir<\/span><span class="val">10 %<\/span>/);
/* Le cumul reste affiché, il dit autre chose : 20 minutes d'attente subies. */
assert.match(cartes.sluicer.innerHTML, /20 min 0 s au total/);
/* Sa propre ligne : ici le portillon n'a rien retenu, c'est le spreader. */
assert.match(cartes.sluicer.innerHTML, /requêtes retenues<\/span><span class="val">0<\/span>/);

/*
13 octies. La journée : un quota journalier épuisé ne se rattrape pas, la
    ligne doit passer en avertissement bien avant.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [
      { modele: "openweight-large", requetes: 850, jetons: 900000, rpd: 1000, tpd: 1280000 },
      { modele: "deepseek-v4-flash", requetes: 665, jetons: 4293940, rpd: null, tpd: null },
      { modele: "openweight-small", requetes: 0, jetons: 0, rpd: null, tpd: null },
    ],
    journee_relevee_il_y_a_secs: 42,
  },
});
/*
`\s` et non l'espace : toLocaleString sépare les milliers par une espace
insécable étroite.
La clé nomme le modèle, le suffixe la grandeur : 850 tout seul ne dit rien.
*/
assert.match(cartes.compte.innerHTML, /openweight-large<\/span><span class="val">850\s\/\s1\s000<\/span>/);
assert.match(cartes.compte.innerHTML, /requêtes, 900\s000\s\/\s1\s280\s000 jetons/);
/* "du jour" ne se répète plus par modèle : il est dans la bulle de la clé. */
assert.match(cartes.compte.innerHTML, /title="Depuis le reset UTC de minuit"/);
/* 85 % du quota : la ligne alerte. */
assert.match(cartes.compte.innerHTML, /niv warn[^>]*>🗓/);
/* Sans quota connu, le compte s'affiche seul, sans barre de fraction. */
assert.match(cartes.compte.innerHTML, /<span class="val">665<\/span>/);
/* Le relevé a eu lieu : le compte vaut pour toute la clé, pas seulement ce proxy. */
assert.ok(!cartes.compte.innerHTML.includes("compté ici seulement"));
/* Un modèle qui n'a rien consommé n'occupe pas de ligne. */
assert.ok(!cartes.compte.innerHTML.includes("openweight-small"));
/* Ces lignes ont quitté le régulateur, qui ne dit plus que ce qu'il retient. */
assert.ok(!cartes.sluicer.innerHTML.includes("Depuis le reset UTC"));

/*
13 octies bis. Les lignes du jour restent dépliées, quel qu'en soit le
nombre : c'est ce qui bouge, et un modèle près de son quota doit se voir.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [
      { modele: "presse", requetes: 900, jetons: 10, rpd: 1000, tpd: null },
      { modele: "a", requetes: 1, jetons: 10, rpd: null, tpd: null },
      { modele: "b", requetes: 2, jetons: 10, rpd: null, tpd: null },
      { modele: "c", requetes: 3, jetons: 10, rpd: null, tpd: null },
      { modele: "d", requetes: 4, jetons: 10, rpd: null, tpd: null },
    ],
    journee_relevee_il_y_a_secs: 1,
  },
});
assert.ok(!cartes.compte.innerHTML.includes('data-cle="journee"'));
assert.match(cartes.compte.innerHTML, /niv warn[^>]*>🗓<\/span><span class="cle"[^>]*>presse/);

/* 13 nonies. Sans relevé, le compte ne vaut que pour ce proxy et le dit. */
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [{ modele: "m", requetes: 3, jetons: 900, rpd: null, tpd: null }],
    journee_relevee_il_y_a_secs: null,
  },
});
assert.match(cartes.compte.innerHTML, /compté ici seulement/);
/* Le plafond TPM inconnu reste affiché : c'est un avertissement. */
assert.match(cartes.compte.innerHTML, /plafond TPM<\/span><span class="val">inconnu<\/span>/);

/* 13 quater. Rien en attente : la carte le dit au lieu de rester vide. */
afficherSluicer(base);
assert.match(cartes.sluicer.innerHTML, /aucune retenue/);
assert.match(cartes.sluicer.innerHTML, /les requêtes partent sans délai/);
/* La valeur reste vide : le rafraîchissement dit déjà que c'est l'instant. */
assert.match(cartes.sluicer.innerHTML, /aucune retenue<\/span><span class="val"><\/span>/);
assert.match(cartes["note-sluicer"].textContent, /Aucune conversation suivie/);
/* Les compteurs cumulent depuis le démarrage, ce que leur complément dit. */
for (const libelle of ["requêtes retenues", "reprises retardées", "reprises sur panne", "réponses retenues"]) {
  assert.ok(cartes.sluicer.innerHTML.includes(libelle), "compteur absent : " + libelle);
}
assert.strictEqual((cartes.sluicer.innerHTML.match(/depuis le démarrage/g) || []).length, 4);
assert.match(cartes.sluicer.innerHTML, /depuis le démarrage, [^<]+ au total/);

/*
13 sexies. Une attente de panne ne se lit pas comme une attente de quota :
    la reprise sur panne ne s'arrête pas d'elle-même, "reprise en cours"
    laisserait croire à une saturation passagère.
*/
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{
      modele: "openweight-large", nature: "panne",
      depuis_secs: 120, reste_secs: 42,
    }],
  },
});
assert.match(cartes.sluicer.innerHTML, /Albert injoignable/);
assert.match(cartes.sluicer.innerHTML, /title="panne"/);
assert.doesNotMatch(cartes.sluicer.innerHTML, /reprise en cours/);
/*
Le modèle va seul au complément : ni "requête," du portillon, ni "réponse,"
du spreader. Un `||` sur un complément vide y remettait "requête,".
*/
assert.match(cartes.sluicer.innerHTML, /<span class="suffixe">openweight-large</);

/*
13 septies. Un 502 vient du frontal : il touche tout Albert et mérite sa
    ligne, en tête de la carte, même sans requête en vol.
*/
afficherSluicer({
  ...base,
  backend: { panne: { statut: 502, motif: "Bad Gateway", depuis_secs: 360, tentatives: 7, tout_albert: true } },
});
assert.match(cartes.sluicer.innerHTML, /Albert injoignable/);
assert.match(cartes.sluicer.innerHTML, /statut 502, 7 tentative\(s\)/);
assert.match(cartes.sluicer.innerHTML, /6 min/);
/* La panne passe avant l'état des retenues. */
assert.ok(
  cartes.sluicer.innerHTML.indexOf("Albert injoignable")
    < cartes.sluicer.innerHTML.indexOf("aucune retenue"),
  "la ligne de panne devrait ouvrir la carte"
);

/* 13 octies. Albert debout : aucune ligne de panne ne s'invite. */
afficherSluicer({ ...base, backend: { panne: null } });
assert.doesNotMatch(cartes.sluicer.innerHTML, /Albert injoignable/);

/*
13 quinquies. Les plafonds : source abrégée dans le complément, libellé
    complet au survol, le modèle en tête pour le RPM.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: {
      tpm: { valeur: 246000, source: "relevé sur le compte", depuis_secs: 3720 },
      rpm: [{ modele: "deepseek-v4-flash", valeur: 50, source: "cité par un refus", depuis_secs: 1740 }],
    },
  },
});
assert.match(cartes.compte.innerHTML, /compte il y a 1 h 2 min/);
assert.match(cartes.compte.innerHTML, /title="relevé sur le compte"/);
/* Le modèle est la clé de la ligne, la source son suffixe. */
assert.match(cartes.compte.innerHTML, /class="cle"[^>]*>deepseek-v4-flash<\/span><span class="val">50</);
assert.match(cartes.compte.innerHTML, /req\/min, <span[^>]*>refus il y a 29 min/);
assert.match(cartes.compte.innerHTML, /title="cité par un refus"/);
/*
Les plafonds sont sous un pli, TPM compris : ils ne bougent pas d'un jour à
l'autre, là où la consommation change à chaque appel.
*/
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : TPM 246\s000 pour tous, 1 RPM<\/summary>/);

/*
14 ter. Rattachés à leur modèle, les plafonds de jetons se lisent comme ceux
de requêtes, et le plafond commun n'a plus lieu d'être affiché.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: {
      tpm: { valeur: 128000, source: "plus bas plafond du compte", depuis_secs: 10 },
      compte_aligne: true,
      tpm_modeles: [
        { modele: "deepseek-v4-flash", valeur: 246000, source: "relevé sur le compte", depuis_secs: 10 },
        { modele: "openweight-medium", valeur: 128000, source: "relevé sur le compte", depuis_secs: 10 },
      ],
      rpm: [{ modele: "deepseek-v4-flash", valeur: 50, source: "relevé sur le compte", depuis_secs: 10 }],
      rpd: [], tpd: [],
    },
  },
});
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : 2 TPM, 1 RPM<\/summary>/);
assert.match(cartes.compte.innerHTML, /deepseek-v4-flash<\/span><span class="val">246\s000<\/span><span class="suffixe">jetons\/min/);
/* Le commun ne paraît plus : chaque modèle a le sien. */
assert.ok(!cartes.compte.innerHTML.includes("plafond TPM commun"));

/* 14 quater. Sans rattachement, le plus bas plafond revient, pour tous. */
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: {
      tpm: { valeur: 128000, source: "plus bas plafond du compte", depuis_secs: 10 },
      compte_aligne: false, tpm_modeles: [], rpm: [], rpd: [], tpd: [],
    },
  },
});
assert.match(cartes.compte.innerHTML, /plafond TPM commun<\/span><span class="val">128\s000<\/span>/);
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : TPM 128\s000 pour tous<\/summary>/);

/*
14 bis. Les attentes du portillon ont quitté cette carte pour celle du
    sluicer, toujours visible : sans 429 ni abandon, retry se retire.
*/
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-retry"].hidden, true);

/* 15. La traduction revient dès la première passe. */
afficherTraduction({
  ...base, passes_traduction: 2, fidelite_pct: 100,
  expansion_messages_pct: null, stop_reasons: [], pertes_traduction: [],
});
assert.strictEqual(cartes["carte-traduction"].hidden, false);

/*
16. Un modèle qui a essuyé des 429 sans jamais abandonner n'a pas de ligne
    de throttle : elle affichait "jamais · dernier abandon", une bonne
    nouvelle écrite comme un avertissement.
*/
afficherRetry({
  ...base, reprises_coupees: 0,
  refus_429: [{ nom: "TPM", total: 4, derniere_il_y_a_secs: 63 }],
  throttle: [{
    modele: "openweight-code", cooldown_restant_secs: null,
    dernier_429_il_y_a_secs: 63, dernier_abandon_il_y_a_secs: null,
  }],
});
assert.match(cartes.retry.innerHTML, /429 \[TPM\]/);
assert.doesNotMatch(cartes.retry.innerHTML, /dernier abandon/);

/* 17. Un cooldown armé, lui, se voit toujours. */
afficherRetry({
  ...base, reprises_coupees: 0, refus_429: [],
  throttle: [{
    modele: "openweight-code", cooldown_restant_secs: 42,
    dernier_429_il_y_a_secs: 5, dernier_abandon_il_y_a_secs: 5,
  }],
});
assert.match(cartes.retry.innerHTML, /🛑/);
assert.strictEqual(cartes["carte-retry"].hidden, false);

/* 18. Trop peu d'appels dans la minute pour parler d'irrégularité. */
const rare = modele("openweight-rare", 30, 32, 4);
rare.requetes_minute = 2;
afficherModeles([rare]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/*
19. Chaque modèle déplie ses autres noms, et le pli ouvert par l'utilisateur
    survit au relevé suivant, qui réécrit pourtant la carte entière.
*/
const fenetres = [
  { modele: "openweight-code", fenetre: 262144, conversation: true,
    autres_noms: ["Qwen/Qwen3-Coder-30B-A3B-Instruct", "qwen3-coder-30b-A3b-instruct"] },
  { modele: "openweight-large", fenetre: 131072, autres_noms: ["openai/gpt-oss-120b"], conversation: true },
  { modele: "openweight-medium", fenetre: 128000, autres_noms: ["mistral-small"], conversation: true },
  { modele: "openweight-small", fenetre: 262144, autres_noms: ["ministral-3-8b"], conversation: true, vision: true },
  { modele: "openweight-ocr", fenetre: 16384, autres_noms: ["lightonocr-2-1b"], conversation: true },
  { modele: "openweight-embeddings", fenetre: 8192, autres_noms: ["bge-m3"], conversation: false },
  { modele: "sans-autre-nom", fenetre: 4096, autres_noms: [], conversation: true },
];

afficherFenetres(fenetres);
assert.match(cartes.fenetres.innerHTML, /data-cle="openweight-code"/);
assert.match(cartes.fenetres.innerHTML, /Qwen\/Qwen3-Coder-30B-A3B-Instruct/);
/* Un modèle sans autre nom n'ouvre pas un pli vide. */
assert.doesNotMatch(cartes.fenetres.innerHTML, /data-cle="sans-autre-nom"/);
/* Au-delà des cinq premiers, le reste est lui-même dans un pli. */
assert.match(cartes.fenetres.innerHTML, /data-cle="reste"/);
/* Un modèle qui ne converse pas reste listé, atténué et marqué. */
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="attenue"/g) || []).length, 1,
  "le modèle hors conversation devrait être le seul atténué"
);
assert.match(cartes.fenetres.innerHTML, /openweight-embeddings/);
assert.match(cartes.fenetres.innerHTML, /hors conversation/);
/*
Seul le modèle multimodal porte la pastille, la capacité ne se devinant pas
au nom.
*/
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="badge">vision</g) || []).length, 1,
  "seul le modèle vision devrait porter la pastille"
);

/*
L'état d'un modèle est celui que le proxy a constaté en l'appelant : rouge
s'il refuse, vert s'il a répondu, et rien du tout s'il n'a jamais été
appelé. Le troisième cas compte : "inconnu" n'est pas "sain".
*/
afficherFenetres([
  { modele: "openweight-large", fenetre: 131072, autres_noms: [], conversation: true,
    panne: { statut: 503, motif: "Model is temporarily unavailable", depuis_secs: 90, tentatives: 3, tout_albert: false } },
  { modele: "openweight-code", fenetre: 262144, autres_noms: [], conversation: true,
    online: { depuis_secs: 12 } },
  { modele: "openweight-medium", fenetre: 128000, autres_noms: [], conversation: true },
]);
assert.match(cartes.fenetres.innerHTML, /class="badge down"[^>]*>down</);
assert.match(cartes.fenetres.innerHTML, /class="badge online"[^>]*>online</);
assert.match(cartes.fenetres.innerHTML, /title="Model is temporarily unavailable"/);
assert.match(cartes.fenetres.innerHTML, /indisponible depuis 1 min 30 s/);
assert.match(cartes.fenetres.innerHTML, /a répondu il y a 12 s/);
/* Une seule de chaque : le modèle jamais appelé n'en porte aucune. */
for (const [classe, attendu] of [["badge down", 1], ["badge online", 1]]) {
  assert.strictEqual(
    (cartes.fenetres.innerHTML.match(new RegExp('class="' + classe + '"', "g")) || []).length,
    attendu, "mauvais nombre de pastilles " + classe
  );
}

/*
La panne prime sur le vert : un modèle qui a répondu puis est tombé passe
en rouge, sinon la page annoncerait sain un modèle qui refuse.
*/
afficherFenetres([
  { modele: "openweight-large", fenetre: 131072, autres_noms: [], conversation: true,
    online: { depuis_secs: 300 },
    panne: { statut: 502, motif: "Bad Gateway", depuis_secs: 30, tentatives: 2, tout_albert: true } },
]);
assert.match(cartes.fenetres.innerHTML, /class="badge down"/);
assert.doesNotMatch(cartes.fenetres.innerHTML, /class="badge online"/);

/*
Une fenêtre servie qui n'est pas celle annoncée passe en rouge, avec la
valeur annoncée à côté. Vaut pour n'importe quel modèle, pas seulement celui
où l'écart a été constaté.
*/
afficherFenetres([
  { modele: "openweight-medium", fenetre: 32768, declaree: 128000, autres_noms: [], conversation: true },
  { modele: "openweight-large", fenetre: 131072, declaree: 131072, autres_noms: [], conversation: true },
]);
/* Les séparateurs de milliers sont des espaces insécables : `\s` les couvre. */
assert.match(cartes.fenetres.innerHTML, /class="ecart"[^>]*>32\s768</);
assert.match(cartes.fenetres.innerHTML, /annoncé 128\s000/);
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="ecart"/g) || []).length, 1,
  "seul le modèle en écart devrait passer en rouge"
);
afficherFenetres(fenetres);

function pli(cle) {
  return cartes.fenetres.querySelectorAll("details")
    .find(function (candidat) { return candidat.dataset.cle === cle; });
}
pli("openweight-code").open = true;
pli("reste").open = true;

afficherFenetres(fenetres);
assert.strictEqual(pli("openweight-code").open, true, "le pli du modèle s'est refermé");
assert.strictEqual(pli("reste").open, true, "le pli de fin de liste s'est refermé");
assert.strictEqual(pli("openweight-large").open, false, "un pli fermé s'est ouvert seul");

/*
--- Courbe du quota --------------------------------------------------------
Elle est le seul endroit de la page qui garde un état d'un relevé à l'autre.
Trois choses doivent tenir : la cadence d'un point toutes les 30 s, l'échelle
rapportée au plafond, et le plafonnement du tampon.
*/
const PLAFOND_TEST = 100000;
let horloge = 1000000;
const releve = (jetons) => {
  horloge += 30000;
  releverQuota([{ jetons_entree_minute: jetons }], horloge);
  afficherCourbeQuota(PLAFOND_TEST);
};
/* Une barre par relevé : sa hauteur en pourcentage, sa classe pour la tranche. */
const BARRE = /<span class="([a-e]?)" style="height:(\d+)%">/g;
function barres() {
  const trouvees = [...cartes["trace-quota"].innerHTML.matchAll(BARRE)];
  return trouvees.map(function (barre) {
    return { tranche: barre[1], hauteur: +barre[2] };
  });
}

releve(0);
assert.strictEqual(cartes["courbe-quota"].hidden, true, "un relevé seul ne fait pas un histogramme");

/*
Un relevé arrivé 5 s après le précédent ne doit pas créer de barre : la
mesure porte sur une fenêtre de 60 s, six barres par minute la redessinent.
*/
releverQuota([{ jetons_entree_minute: 50000 }], horloge + 5000);
afficherCourbeQuota(PLAFOND_TEST);
assert.strictEqual(cartes["courbe-quota"].hidden, true, "un relevé trop rapproché a créé une barre");

releve(50000);
assert.strictEqual(cartes["courbe-quota"].hidden, false);
assert.strictEqual(barres().length, 2);
/* La moitié du plafond fait une barre à mi-hauteur, tranche C. */
assert.strictEqual(barres()[1].hauteur, 50, "l'échelle ne suit pas le plafond");
assert.strictEqual(barres()[1].tranche, "c");
/*
Un relevé à zéro garde un trait de base : une barre absente se lirait comme
un trou dans la mesure, alors que c'est une minute sans appel.
*/
assert.strictEqual(barres()[0].hauteur, 2, "le relevé à zéro ne laisse pas de trace");
assert.strictEqual(barres()[0].tranche, "", "le repos devrait être en tranche A");
/*
Les emplacements vides sont à gauche : le relevé le plus récent reste collé
au bord droit, au même endroit d'un relevé à l'autre.
*/
assert.strictEqual(
  cartes["trace-quota"].innerHTML.indexOf('class="vide"') <
    cartes["trace-quota"].innerHTML.indexOf('style="height:'),
  true,
  "l'histogramme se remplit vers la droite au lieu d'y rester collé"
);
/*
Le séparateur de milliers de fr-FR est une espace fine insécable, pas une
espace ordinaire : le motif ne s'y attache pas.
*/
assert.match(cartes["legende-quota"].textContent, /pic 50.000 jetons\/min \(50 % du plafond\)/);

/* Au-delà du plafond, la barre est écrêtée à 100 % plutôt que de déborder. */
releve(300000);
assert.strictEqual(barres()[2].hauteur, 100, "un dépassement déborde du cadre");
assert.strictEqual(barres()[2].tranche, "e");

/*
Sans plafond, la hauteur suit le pic observé mais la couleur se tait : une
barre haute ne dirait alors que "le plus chargé", pas "près de la limite".
*/
afficherCourbeQuota(null);
assert.strictEqual(barres()[2].hauteur, 100);
assert.strictEqual(barres()[2].tranche, "", "la couleur ment sans plafond connu");
afficherCourbeQuota(PLAFOND_TEST);

/*
L'historique survit au passage sur une autre page locale : sans cela, un
aller-retour sur le journal effaçait la demi-heure observée. Les constantes
du script ne sortent pas de son eval, d'où les valeurs en clair : un point
toutes les 30 s, soixante points.
*/
const repris = quotaRelevesStockes(horloge + 1000);
assert.deepStrictEqual(repris.v, [0, 50000, 300000], "l'historique n'a pas été rangé");

/*
Passé la fenêtre affichée, les relevés décrivent une autre session : les
reprendre daterait de trente minutes une charge vieille de trois heures.
*/
assert.strictEqual(
  quotaRelevesStockes(horloge + 30000 * 60 + 1000), null,
  "un historique périmé a été repris"
);

/*
Stockage indisponible, en navigation privée par exemple : la courbe repart
de zéro au lieu de faire échouer la page.
*/
const rangement = globalThis.localStorage;
globalThis.localStorage = null;
assert.strictEqual(quotaRelevesStockes(horloge), null, "un stockage absent devrait être toléré");
releve(1000); /* ne doit pas jeter */
globalThis.localStorage = rangement;

/* Le tampon garde une demi-heure et pas davantage. */
for (let i = 0; i < 80; i += 1) { releve(1000); }
assert.strictEqual(barres().length, 60, "le tampon de l'histogramme n'est pas borné");
/* 60 relevés espacés de 30 s couvrent 29 min 30, arrondies à la minute. */
assert.match(cartes["legende-quota"].textContent, /^30 min · /);

/* --- Empreinte et part du compte ----------------------------------------- */

/* 42. Aucune empreinte jointe : la carte le dit au lieu d'afficher un zéro. */
afficherEmpreinte({ ...base, modeles: [], appels_avec_empreinte: 0,
                    empreinte_kwh: 0, empreinte_kgco2: 0 });
assert.match(cartes.empreinte.innerHTML, /Albert n'a joint aucune empreinte/);

/*
43. Cumul partiel : la note dit sur combien d'appels il porte, faute de quoi
    il se lirait comme une mesure complète.
*/
afficherEmpreinte({
  ...base,
  modeles: [{ modele: "openweight-code", requetes: 40 }],
  appels_avec_empreinte: 30,
  empreinte_kwh: 0.045,
  empreinte_kgco2: 0.0027,
});
assert.match(cartes.empreinte.innerHTML, /45 Wh/);
assert.match(cartes.empreinte.innerHTML, /2,7 gCO2eq/);
assert.match(cartes["note-empreinte"].textContent, /sur 30 des 40 appels aboutis/);

/*
44. Sous le millième, l'arrondi à l'entier donnerait zéro : la décimale reste,
    et sous le dixième c'est le seuil qui s'affiche, jamais un "0,0".
*/
assert.strictEqual(petiteUnite(0.0034, "kWh", "Wh"), "3,4 Wh");
assert.strictEqual(petiteUnite(2.5, "kWh", "Wh"), "2,50 kWh");
/* Le seuil s'écrit en toutes lettres : `ligne` n'échappe pas la valeur. */
assert.strictEqual(petiteUnite(3.9e-7, "kWh", "Wh"), "sous 0,1 Wh");

/*
45. Part du proxy dans le trafic de la clé. Page pleine : la fenêtre est
    tronquée, aucun pourcentage n'est avancé.
*/
assert.match(partCompte(20, 100), /non calculable/);
/* Fenêtre complète : la part se calcule, et le reste du quota est signalé. */
assert.match(partCompte(10, 50), /pèse 20 % des 50 appel\(s\)/);
assert.match(partCompte(10, 50), /le reste du quota part ailleurs/);
/* Albert enregistre en retard : le proxy peut compter plus que la clé ne montre. */
assert.match(partCompte(60, 50), /pèse 100 %/);
assert.doesNotMatch(partCompte(60, 50), /part ailleurs/);
/* Rien à rapporter tant que la clé ne montre aucun appel. */
assert.strictEqual(partCompte(3, 0), "");

/*
46. La pastille "outils" vient des compteurs par modèle, pas d'une
    déclaration.
*/
afficherFenetres(
  [
    { modele: "openweight-code", fenetre: 262144, autres_noms: [], conversation: true },
    { modele: "openweight-medium", fenetre: 128000, autres_noms: [], conversation: true },
  ],
  [
    { modele: "openweight-code", reponses_outils: 3 },
    { modele: "openweight-medium", reponses_outils: 0 },
  ]
);
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/>tools</g) || []).length, 1,
  "seul le modèle ayant servi des outils devrait porter la pastille"
);
/* Sans compteurs, aucune pastille : un proxy qui démarre ne sait rien encore. */
afficherFenetres([{ modele: "openweight-code", fenetre: 262144, autres_noms: [], conversation: true }]);
assert.doesNotMatch(cartes.fenetres.innerHTML, />tools</);

/* 47. La bascule de thème tourne sur trois états et revient au système. */
const ecouteurs = {};
document.addEventListener = (type, f) => { (ecouteurs[type] = ecouteurs[type] || []).push(f); };
document.documentElement = { style: {} };
eval(fs.readFileSync(path.join(__dirname, "..", "src", "http", "etat", "bandeau.js"), "utf8"));

function cliquerBascule() {
  ecouteurs.click.forEach((f) => f({ target: { id: "bascule" } }));
  return document.documentElement.style.colorScheme;
}

/* Sans choix mémorisé, la page suit le système et le bouton l'annonce. */
assert.strictEqual(document.documentElement.style.colorScheme, "");
assert.strictEqual(cartes.bascule.textContent, "◐");
/* Système, puis clair, puis sombre, puis retour au système. */
assert.strictEqual(cliquerBascule(), "light");
assert.strictEqual(localStorage.theme, "light");
assert.strictEqual(cliquerBascule(), "dark");
assert.strictEqual(cliquerBascule(), "");
/* Retour au système : le choix mémorisé disparaît. */
assert.strictEqual(localStorage.theme, undefined);

/* 22. Carte config : l'écoute passe en tête, et ce qui est coupé se replie. */
afficherConfig(
  {
    ecoute: "127.0.0.1:8080", flux: true, prefixe_modeles: true, passthrough: false,
    jeton_api: false, repli_defaut: "openweight-medium", raisonnement: "defaut",
    timeout_secs: 300, lissage: 25, spreader: true, reprise_panne_secs: 60,
    fichier: "~/.env",
  },
  { retry_actif: true },
);
/* Écoute locale : pas de ligne, la barre d'adresse le dit déjà. */
assert.ok(!cartes.config.innerHTML.includes("écoute"));
/* Un seul réglage coupé, le passthrough : il passe sous le pli. */
assert.match(cartes.config.innerHTML, /<summary>1 réglage coupé<\/summary>/);
assert.match(cartes.config.innerHTML, /puis toutes les 60 s sur panne/);

/*
22 bis. Hors de la boucle locale et sans jeton, l'écoute est un
avertissement : c'est la clé Albert qui est servie à qui atteint le port.
*/
afficherConfig(
  {
    ecoute: "0.0.0.0:8080", flux: false, prefixe_modeles: false, passthrough: false,
    jeton_api: false, repli_defaut: "openweight-medium", raisonnement: "defaut",
    timeout_secs: 300, lissage: 0, spreader: false, reprise_panne_secs: 60,
  },
  { retry_actif: false },
);
/*
Hors boucle locale et sans jeton, la ligne passe en tête, en avertissement :
la page est servie sur la boucle locale, elle seule peut le signaler.
*/
assert.match(cartes.config.innerHTML, /^<div class="ligne"><span class="niv warn[^>]*>🌐/);
assert.match(cartes.config.innerHTML, /ouvert sur le réseau, la clé Albert avec/);
assert.match(cartes.config.innerHTML, /<summary>5 réglages coupés<\/summary>/);

/*
22 ter. Même adresse, jeton exigé : une installation correcte, pas une
alerte. Ce qui déclenche l'avertissement, c'est la clé Albert sans garde.
*/
afficherConfig(
  {
    ecoute: "0.0.0.0:8080", flux: true, prefixe_modeles: true, passthrough: false,
    jeton_api: true, repli_defaut: "openweight-medium", raisonnement: "defaut",
    timeout_secs: 300, lissage: 25, spreader: true, reprise_panne_secs: 60,
  },
  { retry_actif: true },
);
assert.match(cartes.config.innerHTML, /niv info[^>]*>🌐/);
assert.match(cartes.config.innerHTML, /réseau, jeton exigé/);
/* PROXY_HOST=localhost vaut la boucle locale : pas de ligne du tout. */
afficherConfig(
  {
    ecoute: "localhost:8080", jeton_api: false, repli_defaut: "m", raisonnement: "defaut",
    timeout_secs: 300, lissage: 0, spreader: false, flux: true, prefixe_modeles: true,
    passthrough: false, reprise_panne_secs: 60,
  },
  { retry_actif: true },
);
assert.ok(!cartes.config.innerHTML.includes("écoute"));

console.log("page d'état : " + verifications + " vérifications passées");
