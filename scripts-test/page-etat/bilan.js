/* Le verdict du bilan : ce qu'un branchement direct aurait coûté. */

const { assert, cartes, base } = require("./commun");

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
