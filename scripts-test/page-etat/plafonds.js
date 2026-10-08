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
function rangees(html) {
  const [, tpm, rpm] = html.split('<span class="limite">');
  const compter = function (rangee) {
    return [(rangee.match(/ allume"/g) || []).length,
            (rangee.match(/ allume (sort|gagne)"/g) || []).length,
            (rangee.match(/class="[a-e]"/g) || []).length];
  };
  return { tpm: compter(tpm), rpm: compter(rpm), tpmHtml: tpm, rpmHtml: rpm };
}
function portillon(cause, depuis, reste) {
  return { modele: "deepseek-v4-flash", nature: "portillon", cause: cause,
           depuis_secs: depuis, reste_secs: reste };
}

/* Retenue TPM depuis 10 s, 20 s restantes. 186 000 sur 246 000 : 16 allumés ;
   30 000 qui sortent : ceil(2,44) = 3 segments ; progression 1/3 : 1 vidé.
   13 pleins, 2 sortants, 5 éteints dont le vidé. La RPM, 20 sur 100, reste à 4. */
const retenueTpm = rangees(ligneMinute(fenetreSortie, plafondsSortie, false,
                                       portillon("TPM", 10, 20)));
assert.deepStrictEqual(retenueTpm.tpm, [13, 2, 5]);
assert.deepStrictEqual(retenueTpm.rpm, [4, 0, 16]);
assert.match(retenueTpm.tpmHtml, /title="retenue TPM : 20 s, 30\s000 jetons sortent"/);
assert.ok(!retenueTpm.rpmHtml.includes("title="));

/* Retenue RPM qui commence : 1 appel sur 100, ceil(0,2) = 1 segment, rien de
   vidé. La TPM reste sans marque. */
const retenueRpm = rangees(ligneMinute(fenetreSortie, plafondsSortie, false,
                                       portillon("RPM", 0, 20)));
assert.deepStrictEqual(retenueRpm.rpm, [3, 1, 16]);
assert.deepStrictEqual(retenueRpm.tpm, [16, 0, 4]);
assert.match(retenueRpm.rpmHtml, /title="retenue RPM : 20 s, 1 requête sort"/);
assert.ok(!retenueRpm.tpmHtml.includes("title="));

/* Sans retenue : la rangée de master, sans marque ni infobulle. */
const calme = rangees(ligneMinute(fenetreSortie, plafondsSortie, false, null));
assert.deepStrictEqual(calme.tpm, [16, 0, 4]);
assert.deepStrictEqual(calme.rpm, [4, 0, 16]);
assert.ok(!(calme.tpmHtml + calme.rpmHtml).includes("retenue"));

/* Le spreader sur fenêtre pleine marque comme le portillon. */
function spreader(cause, depuis, reste) {
  return { modele: "deepseek-v4-flash", nature: "spreader", cause: cause,
           depuis_secs: depuis, reste_secs: reste };
}
const fenetrePleine = rangees(ligneMinute(fenetreSortie, plafondsSortie, false,
  retenueDuModele([spreader("fenêtre TPM pleine", 10, 20)], "deepseek-v4-flash")));
assert.deepStrictEqual(fenetrePleine.tpm, [13, 2, 5]);
assert.deepStrictEqual(fenetrePleine.rpm, [4, 0, 16]);
assert.match(fenetrePleine.tpmHtml, /title="retenue TPM : 20 s/);

/* Lissage, cas relevé sur 8080 : 133 880 sur 246 000, 11 allumés ; retenue de
   20 s, budget 112 120, plus ancienne entrée à 24 s plus les 8 s écoulées :
   tour suivant estimé à 20 × 112 120 / 32 = 70 075 jetons, ceil(5,70) = 6
   segments ; progression 0,4 : 2 gagnés. 11 pleins, 2 gagnés, 7 éteints. */
const fenetreLissage = {
  modele: "deepseek-v4-flash", jetons_minute: 133880, requetes_minute: 2,
  liberation_secs: 24, jetons_liberes: 66884,
};
const lissage = rangees(ligneMinute(fenetreLissage, plafondsSortie, false,
  retenueDuModele([spreader("lissage", 8, 12)], "deepseek-v4-flash")));
assert.deepStrictEqual(lissage.tpm, [11, 2, 7]);
assert.strictEqual((lissage.tpmHtml.match(/ allume gagne"/g) || []).length, 2);
assert.match(lissage.tpmHtml, /title="lissage : 12 s, tour suivant estimé à 70\s075 jetons"/);
assert.deepStrictEqual(lissage.rpm, [1, 0, 19]);
assert.ok(!lissage.rpmHtml.includes("title="));
/* Sans liberation_secs, rien à estimer : aucune marque. */
const { liberation_secs: _, ...sansLiberation } = fenetreLissage;
const lissageAveugle = rangees(ligneMinute(sansLiberation, plafondsSortie, false,
  retenueDuModele([spreader("lissage", 8, 12)], "deepseek-v4-flash")));
assert.deepStrictEqual(lissageAveugle.tpm, [11, 0, 9]);
assert.ok(!lissageAveugle.tpmHtml.includes("title="));

/* Portillon et spreader sont ramenés au même objet, la plus ancienne attente
   d'abord ; un autre modèle ne compte pas. */
assert.deepStrictEqual(retenueDuModele([
  spreader("lissage", 1, 5),
  portillon("TPM", 2, 8),
], "deepseek-v4-flash"), { cause: "lissage", depuis_secs: 1, reste_secs: 5 });
assert.deepStrictEqual(retenueDuModele([spreader("fenêtre RPM pleine", 3, 9)], "deepseek-v4-flash"),
                       { cause: "RPM", depuis_secs: 3, reste_secs: 9 });
assert.strictEqual(retenueDuModele([portillon("TPM", 2, 8)], "autre"), null);

/* Inertie à la montée, un quart de l'écart par relevé, sur 246 000 (un
   segment = 12 300). De 100 000 (9 segments) à 200 000 (17) en huit relevés.
   Descente à 50 000 : 5 tout de suite. */
oublierAffiche();
function segmentsTpm(jetons) {
  return rangees(ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: jetons,
                               requetes_minute: 20 }, plafondsSortie, false, null)).tpm[0];
}
assert.deepStrictEqual(
  [100000, 200000, 200000, 200000, 200000, 200000, 200000, 200000, 200000, 50000]
    .map(segmentsTpm),
  [9, 11, 12, 13, 14, 15, 15, 16, 17, 5]);
/* Le texte garde le réel. */
assert.match(ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 200000,
                           requetes_minute: 20 }, plafondsSortie, false, null),
             /200\s000 jetons/);
/* Un modèle qui n'est plus dessiné est oublié : il repart sans inertie. */
segmentsTpm(50000);
oublierAffiche(["autre"]);
assert.strictEqual(segmentsTpm(200000), 17);
oublierAffiche();

/* Le cadran de l'allure : l'aiguille part de -90° à l'arrêt, atteint +90° au
   plafond et y reste en butée. Gradué de 0 au plafond, par pas ronds. */
function cadran(allure, retenue, plafonds) {
  oublierAffiche();
  /* Seize relevés : l'inertie de montée est passée. */
  let html = "";
  for (let releve = 0; releve < 16; releve += 1) {
    html = ligneMinute({ modele: "openweight-code", jetons_minute: 200000,
                         allure_minute: allure, requetes_minute: 1 },
                       plafonds || plafondsSortie, false, retenue || null);
  }
  return html;
}
function angle(allure) {
  return Number(cadran(allure).match(/rotate\((-?[\d.]+)deg\)/)[1]);
}
assert.deepStrictEqual([0, 123000, 246000, 400000].map(angle), [-90, 0, 90, 90]);
assert.deepStrictEqual(
  cadran(0).match(/class="grade"[^>]*>[^<]+/g).map(function (grade) {
    return grade.replace(/.*>/, "");
  }),
  ["0", "50K", "100K", "150K", "200K", "246K"]);
/* Seconde échelle, en part du plafond. */
assert.deepStrictEqual(
  cadran(0).match(/class="part"[^>]*>[^<]+/g).map(function (part) {
    return part.replace(/.*>/, "");
  }),
  ["0 %", "25 %", "50 %", "75 %", "100 %"]);
assert.match(cadran(123000),
             /aria-label="TPM de openweight-code : 123\s000 jetons par minute, plafond 246\s000/);
/* La mesure est en K comme les graduations. À l'arrêt l'aiguille est à zéro,
   même fenêtre pleine. */
assert.match(cadran(123000), />123K jetons\/min</);
assert.match(cadran(236158), />236,2K jetons\/min</);
assert.match(cadran(400000), />400K jetons\/min</);
assert.match(cadran(0), />0 jetons\/min</);
/* Sans plafond TPM connu, rien à graduer : pas de cadran. */
assert.ok(!cadran(1000, null, { ...plafondsSortie, tpm: null }).includes("cadran"));
/* Le témoin du régulateur : en veille au repos, allumé pendant une retenue. */
assert.match(cadran(123000), /class="cadran".*régulateur en veille/);
assert.match(cadran(240000, portillon("TPM", 10, 20)),
             /class="cadran regule".*régulateur actif : TPM, 20 s/);
/* La retenue ne force rien : l'aiguille suit l'allure que donne le serveur. */
assert.match(cadran(200000, portillon("TPM", 20, 0)), />200K jetons\/min</);
/* Second cadran, celui des appels, quand le modèle a un plafond RPM. Une
   retenue RPM allume le sien, pas celui des jetons. */
function paire(retenue) {
  oublierAffiche();
  let html = "";
  for (let releve = 0; releve < 16; releve += 1) {
    html = ligneMinute({ modele: "deepseek-v4-flash", jetons_minute: 100000, requetes_minute: 20,
                         allure_minute: 123000, allure_requetes: 50 },
                       plafondsSortie, false, retenue);
  }
  return html.split("<svg").slice(1);
}
const [cadranJetons, cadranAppels] = paire(null);
assert.match(cadranJetons, />123K jetons\/min</);
assert.match(cadranAppels, />50 requêtes\/min</);
assert.match(cadranAppels, /rotate\(0deg\)/);
assert.match(cadranAppels, /aria-label="RPM de deepseek-v4-flash : 50 requêtes par minute, plafond 100/);
const [jetonsRetenus, appelsRetenus] = paire(portillon("RPM", 1, 9));
assert.match(jetonsRetenus, /régulateur en veille/);
assert.match(appelsRetenus, /class="cadran regule".*régulateur actif : RPM, 9 s/);
/* La montée a l'inertie des barres, un quart de l'écart par relevé ; la
   descente est immédiate. */
oublierAffiche();
function mesure(allure) {
  return ligneMinute({ modele: "openweight-code", jetons_minute: 200000,
                       allure_minute: allure, requetes_minute: 1 },
                     plafondsSortie, false, null).match(/class="mesure"[^>]*>([^ ]+)/)[1];
}
assert.deepStrictEqual([0, 200000, 200000, 200000, 20000].map(mesure),
                       ["0", "50K", "87,5K", "115,6K", "20K"]);
/* Un cadran qui apparaît part de zéro, sans saut. */
oublierAffiche();
assert.strictEqual(mesure(200000), "50K");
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
/* Un plafond qui ne tombe pas rond : le dernier pas trop près du bout saute. */
assert.strictEqual(pasDuCadran(246000), 50000);
assert.strictEqual(pasDuCadran(1000000), 200000);
assert.ok(!cadran(0, null, { ...plafondsSortie, tpm: { valeur: 256000 } }).includes(">250K<"));
oublierAffiche();
