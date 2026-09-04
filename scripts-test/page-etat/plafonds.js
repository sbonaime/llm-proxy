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
      rpm: [{ modele: "deepseek-v4-flash", valeur: 50, source: "cité par un refus", depuis_secs: 1740 }],
    },
  },
});
assert.match(cartes.compte.innerHTML, /compte il y a 1 h 2 min/);
assert.match(cartes.compte.innerHTML, /title="relevé sur le compte"/);
/* Le modèle est la clé de la ligne, la source son suffixe. */
assert.match(cartes.compte.innerHTML, /class="cle"[^>]*>deepseek-v4-flash<\/span><span class="val">50</);
assert.match(cartes.compte.innerHTML, /RPM, <span[^>]*>refus il y a 29 min/);
assert.match(cartes.compte.innerHTML, /title="cité par un refus"/);
/*
Les plafonds sont sous un pli, TPM compris : ils ne bougent pas d'un jour à
l'autre, là où la consommation change à chaque appel.
*/
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : TPM 246\s000 pour tous, 1 pour RPM<\/summary>/);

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
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : 2 pour TPM, 1 pour RPM<\/summary>/);
assert.match(cartes.compte.innerHTML, /deepseek-v4-flash<\/span><span class="val">246\s000<\/span><span class="suffixe">TPM/);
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
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : TPM 128\s000 pour tous<\/summary>/);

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
assert.ok(!cartes.compte.innerHTML.includes("plafonds du compte :"));

/*
14 bis. Les attentes du portillon ont quitté cette carte pour celle du
    sluicer, toujours visible : sans 429 ni abandon, retry se retire.
*/
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-retry"].hidden, true);
