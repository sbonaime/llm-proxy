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
la consommation change à chaque appel. Seule leur fraîcheur mérite le résumé.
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

/* La rangée TPM marque les jetons qui sortent au prochain relâchement :
   186 000 sur 246 000, 16 segments allumés dont 8 qui sortent. */
const plafondsSortie = {
  tpm: { valeur: 246000, source: "relevé sur le compte", depuis_secs: 10 },
  compte_aligne: false, tpm_modeles: [], rpm: [], rpd: [], tpd: [],
};
const minute = ligneMinute({
  modele: "deepseek-v4-flash", jetons_minute: 186000, requetes_minute: 2,
  liberation_secs: 12, jetons_liberes: 93000,
}, plafondsSortie, false);
assert.strictEqual((minute.match(/ allume"/g) || []).length, 16);
assert.strictEqual((minute.match(/ sort allume"/g) || []).length, 8);
assert.match(minute, /title="93\s000 jetons sortent dans 12 s"/);
/* Rien ne sort : pas de marque ni d'infobulle. */
const calme = ligneMinute({
  modele: "deepseek-v4-flash", jetons_minute: 186000, requetes_minute: 2,
  liberation_secs: 12, jetons_liberes: 0,
}, plafondsSortie, false);
assert.ok(!calme.includes(" sort "));
assert.ok(!calme.includes("sortent"));
