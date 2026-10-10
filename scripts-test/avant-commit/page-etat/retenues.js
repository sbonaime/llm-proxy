/* La carte du régulateur : ce qui est retenu à l'instant et les cumuls. */

const { assert, cartes, base } = require("./commun");

/*
13 ter. La carte du régulateur : le décompte occupe la colonne des valeurs,
    qui ne rétrécit pas, la clé tient sans troncature, le modèle va au
    complément, qui se coupe proprement.
*/
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{
      modele: "deepseek-v4-flash", nature: "spreader",
      cause: "lissage", depuis_secs: 31, reste_secs: 9,
    }],
  },
});
/* Le décompte n'est que sur la ligne de régulation, pas sur celle de l'attente. */
assert.match(cartes.sluicer.innerHTML, /réponse différée<\/span><span class="val"><\/span>/);
assert.strictEqual((cartes.sluicer.innerHTML.match(/9 s/g) || []).length, 1);
assert.match(cartes.sluicer.innerHTML, /réponse différée</);
/* La cause précède le modèle : sans elle on ne sait pas si le proxy étale la
   cadence ou évite un refus. */
assert.match(cartes.sluicer.innerHTML, /lissage, deepseek-v4-flash/);
/* Le temps déjà écoulé n'est plus affiché : seul le décompte compte. */
assert.ok(!cartes.sluicer.innerHTML.includes("31 s"));
/* Le mot technique reste consultable sans occuper la ligne. */
assert.match(cartes.sluicer.innerHTML, /title="spreader"/);
/* La ligne de régulation ouvre la carte : feu orange et décompte quand elle
   retient. La barre n'est plus dessinée, ses tests sont dans le commit 19303f2. */
assert.match(cartes.sluicer.innerHTML,
             /^<div class="ligne"><span class="niv warn icone moyen">🚦<\/span><span class="cle"[^>]*>régulation<\/span><span class="val">9 s<\/span>/);
assert.ok(!cartes.sluicer.innerHTML.includes('class="piste"'));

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
assert.match(cartes.sluicer.innerHTML, /24 requêtes en attente/);
/* La clé dit déjà "requêtes" : le complément ne le répète pas. */
assert.match(cartes.sluicer.innerHTML, /<span class="suffixe">deepseek-v4-flash<\/span>/);
/* Un seul décompte, celui de la plus longue, sur la ligne de régulation. */
assert.match(cartes.sluicer.innerHTML, /24 requêtes en attente<\/span><span class="val"><\/span>/);
assert.match(cartes.sluicer.innerHTML, /régulation<\/span><span class="val">1 min 3 s<\/span>/);
/* Une seule ligne, pas vingt-quatre. */
assert.strictEqual((cartes.sluicer.innerHTML.match(/24 requêtes en attente/g) || []).length, 1);

/* Rien de retenu ou seulement une panne sans fin connue : feu vert, au repos. */
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{ modele: "m", nature: "panne", depuis_secs: 5, reste_secs: 30 }],
  },
});
assert.match(cartes.sluicer.innerHTML, /<span class="niv ok icone moyen">🚦<\/span><span class="cle"[^>]*>régulation<\/span><span class="val">au repos<\/span>/);

/* Une retenue à peine ouverte et presque finie compte quand même : la ligne ne
   dit pas "au repos" au-dessus d'une attente. */
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{ modele: "m", nature: "spreader", cause: "lissage", depuis_secs: 0, reste_secs: 0 }],
  },
});
assert.match(cartes.sluicer.innerHTML, /niv warn icone moyen">🚦<\/span><span class="cle"[^>]*>régulation<\/span><span class="val">0 s<\/span>/);

/* Elle dit aussi ce que le régulateur a fait : ses interventions depuis le
   démarrage et les 429 tombés derrière. */
function bilanRegulation(compteurs) {
  afficherSluicer({
    ...base,
    sluicer: { ...base.sluicer, compteurs: { ...base.sluicer.compteurs, ...compteurs } },
  });
  return cartes.sluicer.innerHTML.match(/au repos<\/span><span class="suffixe">([^<]*)</)[1];
}
assert.strictEqual(bilanRegulation({}), "aucune intervention");
const seize = { portillon: 4, portillon_rpm: 0, portillon_tpm: 4, spreader: 12 };
assert.strictEqual(bilanRegulation(seize), "16 fois, aucun 429");
assert.strictEqual(bilanRegulation({ ...seize, refus_apres_retenue: 2 }), "16 fois, 2 refus 429");

/*
13 sexies bis. Le portillon dit quel plafond freine et deux causes ne se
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
assert.match(cartes.sluicer.innerHTML, /plafond RPM, openweight-large/);
assert.match(cartes.sluicer.innerHTML, /plafond TPM, openweight-large/);
/* Deux lignes, pas une : les deux plafonds ne se rejoignent pas. */
assert.strictEqual((cartes.sluicer.innerHTML.match(/requête en attente/g) || []).length, 2);
/* La retenue de réponse ne dit jamais "plafond" : sa cause n'en est pas un. */
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{ modele: "m", nature: "spreader", cause: "fenêtre pleine",
                 depuis_secs: 1, reste_secs: 3 }],
  },
});
assert.ok(!cartes.sluicer.innerHTML.includes("plafond"));
assert.match(cartes.sluicer.innerHTML, /fenêtre pleine, m/);
/* Sans cause, le complément se réduit au modèle. */
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{ modele: "m", nature: "spreader", cause: "", depuis_secs: 1, reste_secs: 3 }],
  },
});
assert.match(cartes.sluicer.innerHTML, /<span class="suffixe">m<\/span>/);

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
assert.match(cartes.sluicer.innerHTML, /au total, 28 RPM, 2 TPM/);
afficherSluicer(base);
assert.ok(!cartes.sluicer.innerHTML.includes(" RPM,"));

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
assert.match(cartes.sluicer.innerHTML, /3 requêtes en attente/);
/* Le groupe d'une seule attente garde le libellé au singulier. */
assert.match(cartes.sluicer.innerHTML, /requête en attente<\/span><span class="val"><\/span>/);
assert.match(cartes.sluicer.innerHTML, /<span class="suffixe">openweight-large<\/span>/);

/*
13 decies. La part de temps en retenue se calcule sur le temps réel, pas sur
    le cumul : vingt requêtes retenues une minute ensemble font vingt minutes
    cumulées pour une minute d'horloge, la part dépassant alors 100 %.
*/
afficherSluicer({
  ...base,
  fonctionnement_cumule_secs: 600,
  sluicer: {
    ...base.sluicer,
    compteurs: { ...base.sluicer.compteurs, spreader: 20,
                 total_ms: 1200000, occupe_ms: 60000 },
  },
});
assert.match(cartes.sluicer.innerHTML, /temps en retenue<\/span><span class="val">10 %<\/span>/);
/* Le cumul reste affiché, il dit autre chose : 20 minutes d'attente subies. */
assert.match(cartes.sluicer.innerHTML, /20 min 0 s au total/);
/* Sa propre ligne : ici le portillon n'a rien retenu, c'est le spreader. */
assert.match(cartes.sluicer.innerHTML, /requêtes retenues<\/span><span class="val">0<\/span>/);
