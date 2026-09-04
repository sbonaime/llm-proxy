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
assert.match(verdictQuota(actif("openweight-medium", 108800)), /Albert répondra 429/);

/*
51. Le verdict porte tout ce que la carte a en propre : la part du modèle, son
plafond et la projection en appels de la taille de ceux qui viennent de passer.
*/
const verdictDeepseek = verdictQuota(actif("deepseek-v4-flash", 108800));
assert.match(verdictDeepseek, /deepseek-v4-flash à 44 % du plafond de 246\s000 jetons\/min/);
assert.match(verdictDeepseek, /reste 137\s200 jetons ≈ 5 appels de cette taille/);

/* 52. Sans aucun plafond connu, il n'y a rien à situer et le verdict le dit. */
poserPlafonds(null, []);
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
/* Plus aucune ligne : le pli "minute" de la carte compte les porte toutes. */
assert.strictEqual((cartes.quota.innerHTML.match(/class="ligne"/g) || []).length, 0);
/* Le modèle le plus chargé nomme l'en-tête et porte le verdict. */
assert.match(cartes["entete-quota"].innerHTML, /<\/b>\{deepseek-v4-flash\}/);
assert.match(cartes.verdict.innerHTML, /deepseek-v4-flash à 44 % du plafond/);
assert.match(cartes.verdict.innerHTML, /reste 137\s200 jetons ≈ 5 appels de cette taille/);

/* Le plus chargé, pas le plus bavard : openweight-medium consomme moins mais
   occupe plus de son plafond. */
afficherQuota(
  [fenetre, { modele: "openweight-medium", jetons_minute: 120000, requetes_minute: 1 }],
  [metrique, { modele: "openweight-medium" }]
);
assert.match(cartes["entete-quota"].innerHTML, /<\/b>\{openweight-medium\}/);

/* Au repos, le verdict dit le silence et la carte garde sa courbe. */
afficherQuota([], [metrique, { modele: "openweight-medium" }]);
assert.strictEqual((cartes.quota.innerHTML.match(/class="ligne"/g) || []).length, 0);
assert.match(cartes.verdict.textContent, /Quota entièrement reconstitué/);

/*
Le compte à rebours de la fenêtre : la plus ancienne requête sort des 60 s et
rend ses jetons. La marge plus ces jetons donnent le nombre d'appels.
*/
poserPlafonds(128000, PAR_MODELE);
afficherQuota([{
  modele: "deepseek-v4-flash", jetons_minute: 200000, requetes_minute: 4,
  liberation_secs: 12, jetons_liberes: 48000,
}], [metrique]);
/* Marge 46 000 plus 48 000 libérés, sur des appels de 50 000 : un seul passe. */
assert.match(cartes.liberation.innerHTML, /dans 12 s/);
assert.match(cartes.liberation.innerHTML, /48\s000<\/span><span class="suffixe">jetons se libèrent, de quoi passer 1 appel\(s\)/);

/* Au repos, rien à annoncer. */
afficherQuota([], [metrique]);
assert.strictEqual(cartes.liberation.innerHTML, "");
