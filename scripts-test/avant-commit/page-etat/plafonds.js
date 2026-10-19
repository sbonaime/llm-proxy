/* Les plafonds du compte : par modèle quand le rang les a rattachés, communs
   sinon. */

const { assert, cartes, base } = require("./commun");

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
      compte_aligne: false, tpm_modeles: [],
      rpm: [{ modele: "deepseek-v4-flash", valeur: 50, source: "cité par un refus", depuis_secs: 1740 }],
      rpd: [], tpd: [],
    },
  },
});
/* Le plafond commun reste hors du pli : il vaut pour tous les modèles. */
assert.match(cartes.compte.innerHTML, /plafond TPM commun<\/span><span class="val">246\s000</);
assert.match(cartes.compte.innerHTML, /compte il y a 1 h 2 min/);
/* Une ligne par modèle, ses quatre grandeurs en suffixe. Le TPM reprend le
   repli commun, qui est ce que le régulateur applique ; sans rattachement, un
   quota absent se dit "inconnu" et non "illimité". */
assert.match(cartes.compte.innerHTML,
             /class="cle"[^>]*>deepseek-v4-flash<\/span><span class="val"><\/span><span class="suffixe">RPM 50 · TPM 246\s000 · RPD inconnu · TPD inconnu/);
/* Un plafond appris d'un refus garde sa provenance dans l'infobulle. */
assert.match(cartes.compte.innerHTML, /title="Plafonds du compte, cité par un refus"/);
/*
Les plafonds sont sous un pli : ils ne bougent pas d'un jour à l'autre, là où
la consommation change à chaque appel. Seul leur âge mérite le résumé.
*/
/* La provenance est celle du premier plafond de la liste, ici un refus : le
   résumé ne peut pas annoncer le compte sans le contredire au survol. */
assert.match(cartes.compte.innerHTML,
             /<summary>plafonds du compte : 1 modèle\(s\), refus il y a 29 min<\/summary>/);

/*
14 ter. Rattachés à leur modèle, les plafonds de jetons se lisent comme ceux
de requêtes et le plafond commun n'a plus lieu d'être affiché.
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
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : 2 modèle\(s\)/);
assert.match(cartes.compte.innerHTML,
             /deepseek-v4-flash<\/span><span class="val"><\/span><span class="suffixe">RPM 50 · TPM 246\s000/);
/* Le modèle sans RPM le dit, au lieu de laisser un trou. */
assert.match(cartes.compte.innerHTML,
             /openweight-medium<\/span><span class="val"><\/span><span class="suffixe">RPM illimité · TPM 128\s000/);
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
/* Aucun plafond par modèle : pas de pli des plafonds, la ligne commune suffit. */
assert.ok(!cartes.compte.innerHTML.includes('data-cle="plafonds"'));

/*
14 quinquies. Clé refusée : la carte le dit et ne montre plus rien d'autre.
Un compte vide et un proxy qui vient de démarrer se ressemblaient trait pour
trait, c'est le seul cas où la carte doit accuser la configuration.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: {
      ...base.sluicer.plafonds,
      cle_refusee: { code: 403, depuis_secs: 125 },
    },
  },
});
assert.match(cartes.compte.innerHTML, /clé Albert refusée<\/span><span class="val">HTTP 403<\/span>/);
assert.match(cartes.compte.innerHTML, /aucun modèle ni plafond ne sera relevé/);
/* Le pli des plafonds n'a plus lieu d'être : il n'y a rien dedans. */
assert.ok(!cartes.compte.innerHTML.includes("plafonds TPM"));

/*
14 bis. Les attentes du portillon ont quitté cette carte pour celle du
    sluicer, toujours visible : sans 429 ni abandon, retry se retire.
*/
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-retry"].hidden, true);

/* Pendant une retenue, la rangée qui retient marque le bloc qui sortira et le
   vide au rythme du compte à rebours. Chaque rangée se lit [pleins, sortants
   encore allumés, éteints]. */
const plafondsSortie = {
  tpm: { valeur: 246000, source: "relevé sur le compte", depuis_secs: 10 },
  compte_aligne: false, tpm_modeles: [], rpd: [], tpd: [],
  rpm: [{ modele: "deepseek-v4-flash", valeur: 100, source: "relevé sur le compte", depuis_secs: 10 }],
};
const fenetreSortie = {
  modele: "deepseek-v4-flash", jetons_minute: 186000, requetes_minute: 20,
  liberation_secs: 30, jetons_liberes: 30000,
};
/* Les deux barres de la minute sont continues : la part remplie de chacune, en
   pourcentage, puis son HTML. */
function rangees(html) {
  const [, tpm, rpm] = html.split('<div class="jauge');
  const part = function (jauge) {
    return Math.round(100 - Number(jauge.match(/inset\(0 ([\d.]+)% 0 0\)/)[1]));
  };
  return { tpm: part(tpm), rpm: part(rpm), tpmHtml: tpm, rpmHtml: rpm };
}
function portillon(cause, depuis, reste) {
  return { modele: "deepseek-v4-flash", nature: "portillon", cause: cause,
           depuis_secs: depuis, reste_secs: reste };
}

/* Retenue ou non, les deux barres suivent l'allure : 123 000 sur 246 000 et
   50 sur 100, la moitié chacune. */
function spreader(cause, depuis, reste) {
  return { modele: "deepseek-v4-flash", nature: "spreader", cause: cause,
           depuis_secs: depuis, reste_secs: reste };
}
function barresApresInertie(retenue) {
  oublierAffiche();
  let html = "";
  for (let releve = 0; releve < 16; releve += 1) {
    html = ligneMinute({ ...fenetreSortie, allure_minute: 123000, allure_requetes: 50 },
                       plafondsSortie, false, retenue);
  }
  return rangees(html);
}
for (const retenue of [null, portillon("TPM", 10, 20), portillon("RPM", 0, 20)]) {
  const barres = barresApresInertie(retenue);
  assert.strictEqual(barres.tpm, 50);
  assert.strictEqual(barres.rpm, 50);
  /* L'infobulle ne parle pas de la retenue : elle est la même dans les trois cas. */
  assert.ok(!(barres.tpmHtml + barres.rpmHtml).includes("retenue"));
}
/* Petit plafond : la barre avance d'au moins un par relevé, elle ne reste pas
   un cran sous le réel. */
valeurAffichee("m", "essai", 0, 10);
assert.deepStrictEqual([5, 5, 5, 5, 5].map(function (reel) {
  return valeurAffichee("m", "essai", reel, 10);
}), [1, 2, 3, 4, 5]);
oublierAffiche();
/* Un trait marque le total réel de la minute, celui que compte Albert : 186 000
   jetons sur 246 000, 20 requêtes sur 100. La barre, elle, suit l'allure. */
const reels = barresApresInertie(null);
assert.match(reels.tpmHtml,
             /class="reel" data-modele="deepseek-v4-flash:TPM:reel" style="left:75\.6%"/);
assert.match(reels.rpmHtml,
             /class="reel" data-modele="deepseek-v4-flash:RPM:reel" style="left:20\.0%"/);
/* Rien dans la minute : pas de trait. */
assert.ok(!ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 0, requetes_minute: 0 },
                       plafondsSortie, false, null).includes('class="reel"'));
/* Un point devant le modèle, le feu quand le régulateur le retient. Le titre
   des barres ne change plus de couleur. */
function icone(retenue) {
  const html = ligneMinute({ ...fenetreSortie, allure_minute: 123000, allure_requetes: 50 },
                           plafondsSortie, false, retenue);
  assert.ok(!html.includes("regule"));
  return html.match(/<span class="niv ([a-z]+) icone moyen">([^<]+)</).slice(1, 3);
}
assert.deepStrictEqual(icone(null), ["calme", "●"]);
assert.deepStrictEqual(icone(portillon("TPM", 10, 20)), ["warn", "🚦"]);
assert.deepStrictEqual(icone(portillon("RPM", 0, 20)), ["warn", "🚦"]);
assert.deepStrictEqual(icone({ cause: "lissage", depuis_secs: 1, reste_secs: 5 }), ["warn", "🚦"]);
/* Le seuil de lissage se lit sur la barre TPM, pas sur celle des requêtes. */
const avecSeuil = rangees(ligneMinute({ ...fenetreSortie, allure_minute: 123000, allure_requetes: 50 },
                                      plafondsSortie, false, null, 25));
/* Le seuil est un repère sur la piste, la couleur ne le porte plus. */
assert.match(avecSeuil.tpmHtml, /<span class="seuil" style="left:25%"><\/span>/);
assert.ok(!avecSeuil.tpmHtml.includes("piste lisse"));
/* La barre a une seule couleur, mélange des deux paliers qui encadrent la part. */
assert.match(avecSeuil.tpmHtml, /background-color:color-mix\(in oklab, var\(--quota-/);
assert.strictEqual(couleurAllure(0), "color-mix(in oklab, var(--quota-a), var(--quota-b) 0%)");
assert.strictEqual(couleurAllure(37.5), "color-mix(in oklab, var(--quota-b), var(--quota-c) 50%)");
assert.strictEqual(couleurAllure(90), "color-mix(in oklab, var(--quota-e), var(--quota-e) 0%)");
assert.strictEqual(couleurAllure(140), "color-mix(in oklab, var(--quota-e), var(--quota-e) 100%)");
assert.match(avecSeuil.tpmHtml, /lissage au-delà de 25 %/);
assert.ok(!avecSeuil.rpmHtml.includes("seuil"));
/* Lissage coupé : pas de repère. */
assert.ok(!barresApresInertie(null).tpmHtml.includes("seuil"));
/* Anciennes barres en segments, sur le total de la minute (fenetreSortie).
   TPM : 16 allumés, dont 3 sortants pendant une retenue TPM de 30 000 jetons.
   RPM : 4 allumés, dont 1 sortant pendant une retenue RPM, avec l'infobulle
   "retenue RPM : 20 s, 1 requête sort". Lissage : 2 segments gagnés sur la
   place du tour suivant. Leurs tests sont sur la branche feat/deux-cadrans. */

/* Portillon et spreader retiennent tous deux ; un autre modèle ne compte pas,
   une cause inconnue du spreader non plus. */
assert.ok(retenueDuModele([portillon("TPM", 2, 8)], "deepseek-v4-flash"));
assert.ok(retenueDuModele([spreader("fenêtre RPM pleine", 3, 9)], "deepseek-v4-flash"));
assert.ok(!retenueDuModele([portillon("TPM", 2, 8)], "autre"));
assert.ok(!retenueDuModele([spreader("", 1, 5)], "deepseek-v4-flash"));

/* La barre TPM suit l'allure : elle part de zéro, monte d'un quart de l'écart
   par relevé et descend sans délai. Sa part remplie, sur 246 000. */
oublierAffiche();
function segmentsTpm(allure) {
  return rangees(ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 200000,
                               allure_minute: allure, requetes_minute: 20 },
                             plafondsSortie, false, null)).tpm;
}
assert.deepStrictEqual([200000, 200000, 200000, 50000].map(segmentsTpm), [20, 36, 47, 20]);
/* Graduée en part du plafond seulement, allure et plafond en K dans le titre,
   pleine au-delà. */
let jauge = "";
for (let releve = 0; releve < 16; releve += 1) {
  jauge = ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 200000,
                        allure_minute: 300000, requetes_minute: 20 },
                      plafondsSortie, false, null);
}
for (const repere of ["0 %", "25 %", "50 %", "75 %", "100 %"]) {
  assert.ok(jauge.includes(">" + repere + "</span>"), "repère " + repere);
}
assert.ok(!jauge.includes(">50K</span>"));
assert.match(jauge, /class="grandeur">TPM<\/span><span class="mesure">300K \/ 246K</);
/* Une seule échelle pour les deux barres, entre elles : titre TPM, barre TPM,
   échelle, barre RPM, titre RPM. */
assert.match(jauge, /class="titre.*class="piste".*class="reperes".*class="piste".*class="titre/);
assert.strictEqual((jauge.match(/class="reperes"/g) || []).length, 1);
assert.strictEqual((jauge.match(/class="titre/g) || []).length, 2);
assert.match(jauge, /inset\(0 0\.0% 0 0\)/);
/* Le texte garde le total de la minute. */
assert.match(ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 200000,
                           requetes_minute: 20 }, plafondsSortie, false, null),
             /200\s000 jetons/);
/* Un modèle qui n'est plus dessiné est oublié : il repart de zéro. */
oublierAffiche(["autre"]);
assert.strictEqual(segmentsTpm(200000), 20);
oublierAffiche();

/* La barre RPM fait de même sur les requêtes : elle part de zéro, monte d'un
   quart de l'écart par relevé, descend sans délai. Sa part, sur 100. */
oublierAffiche();
function partRpm(allure) {
  return rangees(ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 100000,
                               requetes_minute: 20, allure_requetes: allure },
                             plafondsSortie, false, null)).rpm;
}
assert.deepStrictEqual([80, 80, 80, 8].map(partRpm), [20, 35, 46, 8]);
/* Allure et plafond à côté du sigle, sous la barre. */
const jaugeRpm = barresApresInertie(null).rpmHtml;
assert.ok(!jaugeRpm.includes(">20</span>"));
assert.match(jaugeRpm, /class="piste".*class="titre/);
assert.match(jaugeRpm, /class="grandeur">RPM<\/span><span class="mesure">50 \/ 100</);
assert.match(jaugeRpm, /aria-label="RPM de deepseek-v4-flash : 50 requêtes par minute, plafond 100, 20 dans la minute"/);
/* Sans plafond RPM, une seule barre ; et plus aucun cadran. Leurs tests sont
   sur la branche feat/deux-cadrans. */
const sansRpm = ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 100000,
                              requetes_minute: 20, allure_requetes: 50 },
                            { ...plafondsSortie, rpm: [] }, false, null);
assert.strictEqual((sansRpm.match(/class="jauge"/g) || []).length, 1);
assert.ok(!barresApresInertie(null).tpmHtml.includes("<svg"));
/* Fenêtre vidée depuis une minute : la ligne reste et garde l'allure de la
   liste, au lieu de tomber à zéro. */
minutesTriees({
  sluicer: { fenetres: [{ modele: "openweight-code", jetons_minute: 90000, requetes_minute: 2 }] },
  modeles: [],
}, plafondsSortie);
const sansFenetre = minutesTriees({
  sluicer: {
    fenetres: [],
    allures: [{ modele: "openweight-code", allure_minute: 28000, allure_requetes: 3 }],
  },
  modeles: [{ modele: "openweight-code" }],
}, plafondsSortie);
assert.strictEqual(sansFenetre[0].allure_minute, 28000);
assert.strictEqual(sansFenetre[0].allure_requetes, 3);
const rpm128 = [{ modele: "deepseek-v4-flash", valeur: 128 }];
assert.ok(!ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 0, requetes_minute: 1 },
                       { ...plafondsSortie, rpm: rpm128 }, false, null).includes(">120</span>"));
oublierAffiche();
