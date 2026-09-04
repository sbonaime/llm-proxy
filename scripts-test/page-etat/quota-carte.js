/*
La carte du quota. Le dénominateur est le plafond du modèle, jamais le repli
commun : les deux diffèrent d'un facteur deux sur deepseek-v4-flash, où la
carte annonçait un 429 certain à 44 % du quota réel.
*/

const { assert, cartes } = require("./commun");

/* Le proxy sert ces deux valeurs séparément, la page les gardait confondues. */
const PAR_MODELE = [
  { modele: "deepseek-v4-flash", valeur: 246000 },
  { modele: "openweight-medium", valeur: 128000 },
];
poserPlafonds(128000, PAR_MODELE);

/* La carte lit la fenêtre du régulateur : `jetons_minute`, pas la métrique. */
function actif(nom, jetons) {
  return { modele: nom, jetons_minute: jetons, requetes_minute: 4 };
}

/* 48. Chaque modèle se mesure à son propre plafond. */
assert.strictEqual(partQuota(actif("deepseek-v4-flash", 108800)), 44);
assert.strictEqual(partQuota(actif("openweight-medium", 108800)), 85);

/* 49. Modèle inconnu du compte : le repli commun sert de dénominateur. */
assert.strictEqual(partQuota(actif("modele-neuf", 64000)), 50);

/*
50. Le verdict rouge annonce un refus certain. Il ne doit pas tomber sur un
modèle à moins de la moitié de son quota, ce que faisait le repli commun.
*/
assert.doesNotMatch(verdictQuota(actif("deepseek-v4-flash", 108800)), /Albert répondra 429/);
assert.match(verdictQuota(actif("deepseek-v4-flash", 108800)), /246\s000 jetons par minute/);
assert.match(verdictQuota(actif("openweight-medium", 108800)), /Albert répondra 429/);

/* 51. La ligne porte la part et la marge du modèle, pas celles du repli. */
const ligneDeepseek = ligneQuota(actif("deepseek-v4-flash", 108800));
assert.match(ligneDeepseek, />44 %</);
assert.match(ligneDeepseek, /reste 137\s200 jetons/);
/* La rangée de segments dit la même part que le chiffre : 44 % en allume 9. */
assert.strictEqual((ligneDeepseek.match(/allume/g) || []).length, 9);

/*
52. Sans aucun plafond connu, la ligne se limite à ce qui est mesuré : ni
part ni marge.
*/
poserPlafonds(null, []);
const ligneNue = ligneQuota(actif("modele-neuf", 64000));
assert.doesNotMatch(ligneNue, /%/);
assert.doesNotMatch(ligneNue, /reste/);
/* Rien à situer sans plafond : pas de rangée non plus. */
assert.ok(!ligneNue.includes('class="segments"'));
assert.match(verdictQuota(actif("modele-neuf", 64000)), /Aucun plafond connu/);

/*
53. Le relevé de la courbe retient le modèle le plus près de SA limite, pas le
plus bavard. deepseek consomme deux fois plus de jetons et occupe deux fois
moins son quota.
*/
poserPlafonds(128000, PAR_MODELE);
const avant = quotaRelevesStockes(Date.now()) || { v: [] };
releverQuota([actif("deepseek-v4-flash", 120000), actif("openweight-medium", 100000)],
             Date.now() + 30000 * 200);
const apres = quotaRelevesStockes(Date.now() + 30000 * 200);
assert.ok(apres.v.length > avant.v.length, "le relevé n'a pas été rangé");
/* 100 000 sur 128 000 vaut 78 %, contre 49 % pour deepseek : c'est lui le pic. */
assert.strictEqual(apres.v[apres.v.length - 1], 100000);
assert.strictEqual(apres.p[apres.p.length - 1], 78);

/*
La carte lit la fenêtre du régulateur, pas les métriques : c'est sur elle que
le proxy retient. Les deux comptages divergent, la fixture les met en
désaccord et c'est la fenêtre qui doit gagner.
*/
poserPlafonds(128000, PAR_MODELE);
const fenetre = { modele: "deepseek-v4-flash", jetons_minute: 108800, requetes_minute: 4 };
const metrique = { modele: "deepseek-v4-flash", jetons_entree_minute: 1, requetes_minute: 1 };
afficherQuota([fenetre], [metrique]);
assert.match(cartes.quota.innerHTML, /108\s800 jetons/);
assert.match(cartes.quota.innerHTML, />44 %</);

/*
Une seule ligne, celle du modèle le plus chargé : les autres se lisent dans le
pli "minute" de la carte compte, la carte quota ne les répète plus.
*/
afficherQuota(
  [fenetre, { modele: "openweight-medium", jetons_minute: 1000, requetes_minute: 1 }],
  [metrique, { modele: "openweight-medium" }]
);
assert.strictEqual((cartes.quota.innerHTML.match(/class="ligne"/g) || []).length, 1);
assert.match(cartes.quota.innerHTML, /deepseek-v4-flash/);
assert.ok(!cartes.quota.innerHTML.includes("openweight-medium"));
/* La projection en appels restants est ce que la carte a en propre. */
assert.match(cartes.quota.innerHTML, /reste 137\s200 jetons ≈ 5 appel\(s\)/);

/*
Au repos, la ligne reste, à zéro : le verdict dit le silence, la carte ne se
vide pas.
*/
afficherQuota([], [metrique, { modele: "openweight-medium" }]);
assert.strictEqual((cartes.quota.innerHTML.match(/class="ligne"/g) || []).length, 1);
assert.match(cartes.quota.innerHTML, />0 %</);
/* Un segment allumé, la rangée doit se voir même à zéro. */
assert.strictEqual((cartes.quota.innerHTML.match(/allume/g) || []).length, 1);
assert.match(cartes.verdict.textContent, /Quota entièrement reconstitué/);
