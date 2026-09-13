/* Le verdict du bilan : ce qu'un branchement direct aurait coûté. */

const { assert, cartes, base } = require("./commun");

/* 1. Aucun trafic : rien à comparer et la carte ne fabrique pas de verdict. */
afficherBilan(base);
assert.match(cartes.bilan.innerHTML, /rien à comparer/);
assert.strictEqual(cartes["note-bilan"].textContent, "");

/* 2. Trafic propre : aucun échec certain évité et la carte le dit, sans rien
   supposer de ce qu'un branchement direct aurait donné. */
afficherBilan({ ...base, requetes_traitees: 500 });
assert.match(cartes["note-bilan"].textContent, /n'a évité aucun échec certain/);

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
aucun 429 derrière. La ligne dit ce qu'elles ont coûté, pas ce qu'elles
auraient évité : sans reprise observée, rien ne dit qu'un 429 serait tombé.
*/
afficherBilan({
  ...base,
  requetes_traitees: 39,
  sluicer: {
    ...base.sluicer,
    /* Les retenues se chevauchent : le cumul dépasse le temps réel d'attente. */
    compteurs: { ...base.sluicer.compteurs, spreader: 30, ms_retenue: 89000,
                 occupe_ms: 52000 },
  },
});
assert.match(cartes.bilan.innerHTML, /retenues<\/span><span class="val">30<\/span>/);
assert.match(cartes.bilan.innerHTML, /1 min 29 s au total, aucun refus derrière/);
/* Aucune reprise : pas de terme de comparaison, donc pas de ligne d'attente. */
assert.ok(!cartes.bilan.innerHTML.includes("attente par requête"));
assert.match(cartes["note-bilan"].textContent,
             /est intervenu 30 fois, 52 s d'attente réelle, sans qu'aucun 429 ne tombe/);
/* Ni "refus évités" ni "temps gagné" : la page ne mesure ni l'un ni l'autre. */
assert.ok(!cartes.bilan.innerHTML.includes("refus évités"));
assert.ok(!cartes.bilan.innerHTML.includes("temps gagné"));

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
                 occupe_ms: 31000, reprise: 3, ms_reprise: 19200,
                 refus_apres_retenue: 2 },
  },
});
assert.match(cartes.bilan.innerHTML, /niv warn[^>]*>🛟/);
assert.match(cartes.bilan.innerHTML, /47 s au total, 2 refus derrière/);
assert.match(cartes["note-bilan"].textContent, /2 ont pris un 429 malgré tout : un plafond est faux/);
/*
Trois reprises ont eu lieu : les deux moyennes sont mesurées, la ligne peut
les mettre en regard sans rien inventer.
*/
assert.match(cartes.bilan.innerHTML,
             /attente par requête<\/span><span class="val">1,0 s<\/span>/);
assert.match(cartes.bilan.innerHTML, /retenue, contre 6,4 s par reprise/);

/*
3 quater. Sans aucune retenue, la ligne reste à zéro et ne prétend rien : la
comparaison disparaît faute de dénominateur.
*/
afficherBilan({ ...base, requetes_traitees: 100 });
assert.match(cartes.bilan.innerHTML, /retenues<\/span><span class="val">0<\/span>/);
assert.match(cartes.bilan.innerHTML, /aucune requête retenue/);
assert.ok(!cartes.bilan.innerHTML.includes("attente par requête"));
assert.doesNotMatch(cartes["note-bilan"].textContent, /Le régulateur/);
assert.ok(!cartes.bilan.innerHTML.includes("servis du cache"));

/* 3 quinquies. Le cache se montre, même sans requête de conversation. */
afficherBilan({ ...base, requetes_traitees: 100, cache_appels: 3, cache_jetons: 1200 });
assert.match(cartes.bilan.innerHTML, /cache<\/span><span class="val">3<\/span>/);
assert.match(cartes.bilan.innerHTML, /appels d'embeddings et de rerank servis du cache, 1.200 jetons épargnés/);
afficherBilan({ ...base, cache_appels: 1, cache_jetons: 5 });
assert.match(cartes.bilan.innerHTML, /rien à comparer/);
assert.match(cartes.bilan.innerHTML, /servis du cache, 5 jetons épargnés/);

/*
3 sexies. Les adaptations au tokenizer Mistral ne sont pas des rejets
certains : mesuré le 2026-09-02, openweight-large et -code les acceptent.
*/
afficherBilan({
  ...base,
  requetes_traitees: 7,
  corrections: [
    { nom: "tour_assistant_insere", total: 7 },
    { nom: "identifiants_conformes", total: 7 },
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
