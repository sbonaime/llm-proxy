/*
Courbe du quota. Elle est le seul endroit de la page qui garde un état d'un
relevé à l'autre. Trois choses doivent tenir : la cadence d'un point toutes les
30 s, l'échelle rapportée au plafond et le plafonnement du tampon.
*/

const { assert, cartes } = require("./commun");

const PLAFOND_TEST = 100000;
let horloge = 1000000;
const releve = (jetons) => {
  horloge += 30000;
  releverQuota([{ jetons_minute: jetons }], horloge);
  afficherCourbeQuota(PLAFOND_TEST);
};
/* Une barre par relevé : sa hauteur en pourcentage, sa classe pour la tranche,
   son titre pour dire quand, qui et combien. */
const BARRE = /<span class="([a-e]?|zero)" style="height:(\d+)%" title="([^"]*)">/g;
function barres() {
  const trouvees = [...cartes["trace-quota"].innerHTML.matchAll(BARRE)];
  return trouvees.map(function (barre) {
    return { tranche: barre[1], hauteur: +barre[2], titre: barre[3] };
  });
}

releve(0);
assert.strictEqual(cartes["courbe-quota"].hidden, true, "un relevé seul ne fait pas un histogramme");

/*
Un relevé arrivé 5 s après le précédent ne doit pas créer de barre : la
mesure porte sur une fenêtre de 60 s, six barres par minute la redessinent.
*/
releverQuota([{ jetons_minute: 50000 }], horloge + 5000);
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
assert.strictEqual(barres()[0].tranche, "zero", "le repos devrait être gris, pas en tranche A");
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
assert.match(cartes["legende-quota"].textContent,
             /pic 50.000 jetons\/min à \d\d:\d\d \(50 % du plafond\)/);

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
assert.deepStrictEqual(repris.points.map(function (point) { return point.v; }),
                       [0, 50000, 300000], "l'historique n'a pas été rangé");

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

/*
La courbe dit qui a tenu le pic : chaque barre porte l'heure, le modèle et sa
part et la légende classe les modèles par nombre de points.
*/
const releveModele = (nom, jetons) => {
  horloge += 30000;
  releverQuota([{ modele: nom, jetons_minute: jetons, requetes_minute: 1 }], horloge);
  afficherCourbeQuota(PLAFOND_TEST);
};
releveModele("deepseek-v4-flash", 80000);
releveModele("deepseek-v4-flash", 90000);
releveModele("openweight-large", 20000);

/* Sans plafond posé pour ces modèles, le titre se tait sur la part plutôt que
   d'en inventer une. */
const dernieres = barres().slice(-3);
assert.match(dernieres[0].titre, /^\d\d:\d\d · deepseek-v4-flash · 80\s000 jetons$/);
assert.match(dernieres[2].titre, /openweight-large · 20\s000 jetons/);
assert.match(cartes["legende-quota"].textContent,
             /deepseek-v4-flash 2 point\(s\), openweight-large 1 point\(s\)/);

/* Une sauvegarde d'avant les points est abandonnée : elle périme en trente
   minutes de toute façon et la reconstruire coûterait plus qu'elle ne vaut. */
localStorage["quota-historique"] =
  JSON.stringify({ t: horloge, v: [1000, 2000], p: [10, 20] });
assert.strictEqual(quotaRelevesStockes(horloge), null,
                   "un enregistrement d'un ancien format devrait être ignoré");

/* Une consommation sous 1 % a la hauteur du trait de base : elle en prend la
   couleur, l'infobulle garde le compte. */
releve(300);
const minuscule = barres().slice(-1)[0];
assert.strictEqual(minuscule.tranche, "zero", "une barre sous 1 % mouchette la ligne de base");
assert.match(minuscule.titre, /300 jetons/);
