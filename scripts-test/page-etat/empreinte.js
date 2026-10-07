/* Empreinte, part du proxy dans le trafic de la clé, pastille "outils". */

const { assert, cartes, base } = require("./commun");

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
45. Part du proxy dans le trafic de la clé. Albert rend un seau par jour : les
    appels s'additionnent. Période plus longue qu'une page ou refus : zéro.
*/
assert.strictEqual(appelsDeLaCle({ total: 2, data: [{ requests: 29 }, { requests: 172 }] }), 201);
assert.strictEqual(appelsDeLaCle({ total: 120, data: [{ requests: 29 }] }), 0);
assert.strictEqual(appelsDeLaCle({ detail: [{ type: "missing" }] }), 0);
/* La part se calcule et le reste du quota est signalé. */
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
