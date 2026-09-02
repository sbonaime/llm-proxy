/* La carte du régulateur : ce qui est retenu à l'instant, et les cumuls. */

const { assert, cartes, base } = require("./commun");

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
