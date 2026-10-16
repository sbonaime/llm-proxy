/* La consommation du jour sur la carte du compte, puis les pannes d'Albert sur
   celle du régulateur. */

const { assert, cartes, base } = require("./commun");

/*
13 octies. La journée : un quota journalier épuisé ne se rattrape pas, la
    ligne doit passer en avertissement bien avant.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [
      { modele: "openweight-large", requetes: 850, jetons: 900000, rpd: 1000, tpd: 1280000 },
      { modele: "deepseek-v4-flash", requetes: 665, jetons: 4293940, rpd: null, tpd: null },
      { modele: "openweight-small", requetes: 0, jetons: 0, rpd: null, tpd: null },
    ],
    journee_relevee_il_y_a_secs: 42,
  },
});
/*
`\s` et non l'espace : toLocaleString sépare les milliers par une espace
insécable étroite.
La clé nomme le modèle, le suffixe la grandeur : 850 tout seul ne dit rien.
*/
assert.match(cartes.compte.innerHTML, /openweight-large<\/span><span class="val">850\s\/\s1\s000<\/span>/);
/* Le pourcentage est coloré comme sur la carte quota : chaud à 85 %. */
assert.match(cartes.compte.innerHTML,
             /requêtes, RPD <span class="saturation chaud">85 %<\/span>, 900\s000\s\/\s1\s280\s000 jetons, TPD <span class="saturation tiede">70 %<\/span>/);
/* Et le niveau de la ligne suit les mêmes paliers. */
assert.match(cartes.compte.innerHTML, /niv err[^>]*>🗓<\/span><span class="cle"[^>]*>openweight-large/);
/* Compte non rattaché : le quota manquant se dit inconnu, pas absent. */
assert.match(cartes.compte.innerHTML, /deepseek-v4-flash<\/span>.*?RPD inconnu/);
/* "du jour" ne se répète plus par modèle : il est dans la bulle de la clé. */
assert.match(cartes.compte.innerHTML,
             /title="RPD et TPD : quotas du jour relevés sur le compte, reset UTC à minuit"/);
/* 85 % du quota : la ligne passe en erreur, comme sur la carte quota. */
assert.match(cartes.compte.innerHTML, /niv err[^>]*>🗓/);
/* Sans quota connu, le compte s'affiche seul, sans barre de fraction. */
assert.match(cartes.compte.innerHTML, /<span class="val">665<\/span>/);
/* Le relevé a eu lieu : le compte vaut pour toute la clé, pas seulement ce proxy. */
assert.ok(!cartes.compte.innerHTML.includes("compté ici seulement"));
/* Un modèle qui n'a rien consommé n'occupe pas de ligne. */
assert.ok(!cartes.compte.innerHTML.includes("openweight-small"));
/* Ces lignes ont quitté le régulateur, qui ne dit plus que ce qu'il retient. */
assert.ok(!cartes.sluicer.innerHTML.includes("Depuis le reset UTC"));

/*
13 octies bis. Les lignes du jour restent dépliées, quel qu'en soit le
nombre : c'est ce qui bouge et un modèle près de son quota doit se voir.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [
      { modele: "presse", requetes: 900, jetons: 10, rpd: 1000, tpd: null },
      { modele: "a", requetes: 1, jetons: 10, rpd: null, tpd: null },
      { modele: "b", requetes: 2, jetons: 10, rpd: null, tpd: null },
      { modele: "c", requetes: 3, jetons: 10, rpd: null, tpd: null },
      { modele: "d", requetes: 4, jetons: 10, rpd: null, tpd: null },
    ],
    journee_relevee_il_y_a_secs: 1,
  },
});
assert.ok(!cartes.compte.innerHTML.includes('data-cle="journee"'));
assert.match(cartes.compte.innerHTML, /niv err[^>]*>🗓<\/span><span class="cle"[^>]*>presse/);

/* 13 nonies. Sans relevé, le compte ne vaut que pour ce proxy et le dit. */
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [{ modele: "m", requetes: 3, jetons: 900, rpd: null, tpd: null }],
    journee_relevee_il_y_a_secs: null,
  },
});
assert.match(cartes.compte.innerHTML, /compté ici seulement/);
/* Le plafond TPM inconnu reste affiché : c'est un avertissement. */
assert.match(cartes.compte.innerHTML, /plafond TPM<\/span><span class="val">inconnu<\/span>/);

/* 13 quater. Rien en attente : la carte le dit au lieu de rester vide. */
afficherSluicer(base);
assert.match(cartes.sluicer.innerHTML, /régulation<\/span><span class="val">au repos<\/span>/);
assert.ok(!cartes.sluicer.innerHTML.includes("partent sans délai"));
/* Une rangée même au repos : sans elle, la carte saute quand une attente arrive. */
assert.match(cartes.sluicer.innerHTML, /aucune retenue<\/span><span class="val"><\/span>/);
const rangeesAuRepos = cartes.sluicer.innerHTML.split('class="ligne"').length;
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{ modele: "m", nature: "spreader", cause: "lissage", depuis_secs: 1, reste_secs: 5 }],
  },
});
assert.strictEqual(cartes.sluicer.innerHTML.split('class="ligne"').length, rangeesAuRepos);
afficherSluicer(base);
assert.match(cartes["note-sluicer"].textContent, /Aucune conversation suivie/);
/* Les compteurs cumulent depuis le démarrage, ce qu'un seul intertitre dit. */
for (const libelle of ["requêtes retenues", "reprises après 429", "reprises sur panne", "réponses différées"]) {
  assert.ok(cartes.sluicer.innerHTML.includes(libelle), "compteur absent : " + libelle);
}
assert.strictEqual((cartes.sluicer.innerHTML.match(/depuis le démarrage/g) || []).length, 1);
assert.match(cartes.sluicer.innerHTML, /requêtes retenues<\/span><span class="val">0<\/span><span class="suffixe">[^<]+ au total</);

/*
13 sexies. Une attente de panne ne se lit pas comme une attente de quota :
    la reprise sur panne ne s'arrête pas d'elle-même, "reprise en cours"
    laisserait croire à une saturation passagère.
*/
afficherSluicer({
  ...base,
  sluicer: {
    ...base.sluicer,
    en_cours: [{
      modele: "openweight-large", nature: "panne",
      depuis_secs: 120, reste_secs: 42,
    }],
  },
});
assert.match(cartes.sluicer.innerHTML, /Albert injoignable/);
assert.match(cartes.sluicer.innerHTML, /title="panne"/);
assert.doesNotMatch(cartes.sluicer.innerHTML, /reprise en cours/);
/*
Le modèle va seul au complément : ni "requête," du portillon ni "réponse,"
du spreader. Un `||` sur un complément vide y remettait "requête,".
*/
assert.match(cartes.sluicer.innerHTML, /<span class="suffixe">openweight-large</);

/*
13 septies. Un 502 vient du frontal : il touche tout Albert et mérite sa
    ligne, en tête de la carte, même sans requête en vol.
*/
afficherSluicer({
  ...base,
  backend: { panne: { statut: 502, motif: "Bad Gateway", depuis_secs: 360, tentatives: 7, tout_albert: true } },
});
assert.match(cartes.sluicer.innerHTML, /Albert injoignable/);
assert.match(cartes.sluicer.innerHTML, /statut 502, 7 tentative\(s\)/);
assert.match(cartes.sluicer.innerHTML, /6 min/);
/* La panne passe avant l'état des retenues. */
assert.ok(
  cartes.sluicer.innerHTML.indexOf("Albert injoignable")
    < cartes.sluicer.innerHTML.indexOf("régulation"),
  "la ligne de panne devrait ouvrir la carte"
);

/* 13 octies. Albert debout : aucune ligne de panne ne s'invite. */
afficherSluicer({ ...base, backend: { panne: null } });
assert.doesNotMatch(cartes.sluicer.innerHTML, /Albert injoignable/);

/*
Compte rattaché et modèle sans quota du jour : "sans RPD" et non "inconnu".
Les deux se ressemblaient et n'appellent pas la même correction.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: { ...base.sluicer.plafonds, compte_aligne: true },
    journee: [{ modele: "deepseek-v4-flash", requetes: 12, jetons: 900, rpd: null, tpd: null }],
  },
});
assert.match(cartes.compte.innerHTML, /requêtes, RPD illimité/);
assert.match(cartes.compte.innerHTML, /900 jetons, TPD illimité/);

/*
Les quotas du jour paraissent aussi dans le pli des plafonds : un modèle sans
trafic aujourd'hui n'a pas de ligne du jour, c'est là qu'on voit son quota.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      rpd: [{ modele: "openweight-large", valeur: 5000, source: "relevé sur le compte", depuis_secs: 30 }],
    },
  },
});
/* Jamais appelé : le modèle n'a de ligne que dans le pli des plafonds, où ses
   quatre grandeurs se lisent. */
assert.match(cartes.compte.innerHTML, /<summary>minute : aucun modèle<\/summary>/);
assert.match(cartes.compte.innerHTML, /<summary>jour : aucun modèle<\/summary>/);
assert.match(cartes.compte.innerHTML,
             /openweight-large<\/span><span class="val"><\/span><span class="suffixe">RPM illimité · TPM illimité · RPD 5\s000 · TPD illimité</);
/* La provenance en abrégé, comme sur chaque ligne de plafond : elle n'est pas
   toujours le compte, un refus ou ALBERT_RPM peuvent l'avoir posée. */
assert.match(cartes.compte.innerHTML, /<summary>plafonds du compte : 1 modèle\(s\), compte il y a moins d'une minute/);

/*
Les segments sous une ligne de plafond : la part consommée allume les rangs,
à zéro, la rangée reste grise.
*/
function allumes(html) {
  const rangee = html.match(/<span class="segments">.*?<\/span><\/span>/);
  return rangee ? (rangee[0].match(/allume/g) || []).length : 0;
}

afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: { ...base.sluicer.plafonds, compte_aligne: true },
    /* Quelques jetons pour que la ligne existe : un modèle sans rien consommé
       n'en a pas. Le quota de requêtes, lui, est à zéro. */
    journee: [{ modele: "m", requetes: 0, jetons: 5, rpd: 1000, tpd: null }],
  },
});
assert.strictEqual(allumes(cartes.compte.innerHTML), 0, "zéro ne doit allumer aucun segment");

afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [{ modele: "m", requetes: 20, jetons: 0, rpd: 1000, tpd: null }],
  },
});
assert.strictEqual(allumes(cartes.compte.innerHTML), 1, "2 % tient dans le premier segment");

afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [{ modele: "m", requetes: 850, jetons: 0, rpd: 1000, tpd: null }],
  },
});
assert.strictEqual(allumes(cartes.compte.innerHTML), 17, "85 % allume dix-sept segments");

/* Quota dépassé : tout est allumé, rien ne déborde. */
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [{ modele: "m", requetes: 1200, jetons: 0, rpd: 1000, tpd: null }],
  },
});
assert.strictEqual(allumes(cartes.compte.innerHTML), 20, "120 % allume toute la rangée");

/* Sans quota, pas de rangée : il n'y a rien à situer. */
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    journee: [{ modele: "m", requetes: 12, jetons: 900, rpd: null, tpd: null }],
  },
});
assert.ok(!cartes.compte.innerHTML.includes('class="segments"'));

/*
Compte rattaché et modèle sans quota : la rangée reste, éteinte. Une ligne
sans rangée au milieu de cinq qui en ont se lisait comme un oubli.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: { ...base.sluicer.plafonds, compte_aligne: true },
    journee: [{ modele: "deepseek-v4-flash", requetes: 12, jetons: 900, rpd: null, tpd: null }],
  },
});
const rangeeLibre = cartes.compte.innerHTML
  .match(/<span class="segments libre" title="[^"]*">.*?<\/span><\/span>/);
assert.ok(rangeeLibre, "la rangée libre devrait être rendue");
/* L'infobulle nomme la limite absente, pas "le quota du jour" pour toutes. */
assert.match(rangeeLibre[0], /title="RPD illimité sur ce modèle"/);
assert.strictEqual((rangeeLibre[0].match(/allume/g) || []).length, 0,
                   "une rangée libre n'allume rien");
assert.strictEqual((rangeeLibre[0].match(/<span class="[abcde]"/g) || []).length, 20,
                   "elle garde ses vingt segments");

/* Quota inconnu : rien n'est su, donc rien à montrer. */
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: { ...base.sluicer.plafonds, compte_aligne: false },
    journee: [{ modele: "deepseek-v4-flash", requetes: 12, jetons: 900, rpd: null, tpd: null }],
  },
});
assert.ok(!cartes.compte.innerHTML.includes('class="segments'));

/*
Les lignes du jour se lisent par urgence : le modèle le plus près de son quota
ouvre la carte, ceux qui n'en ont pas ferment la marche.
*/
afficherCompte({
  ...base,
  sluicer: {
    ...base.sluicer,
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      rpd: [{ modele: "presse", valeur: 1000, source: "relevé sur le compte", depuis_secs: 5 }],
    },
    journee: [
      { modele: "tranquille", requetes: 20, jetons: 10, rpd: 1000, tpd: null },
      { modele: "sans-quota", requetes: 900, jetons: 10, rpd: null, tpd: null },
      { modele: "presse", requetes: 850, jetons: 10, rpd: 1000, tpd: null },
    ],
    journee_relevee_il_y_a_secs: 5,
  },
});
const ordre = ["presse", "tranquille", "sans-quota"].map(function (modele) {
  return cartes.compte.innerHTML.indexOf(">" + modele + "<");
});
assert.ok(ordre[0] < ordre[1] && ordre[1] < ordre[2], "les lignes du jour sont mal triées");
/* Le résumé du pli nomme le modèle le plus près de son quota. */
assert.match(cartes.compte.innerHTML, /<summary>jour : 3 modèle\(s\)<\/summary>/);
/* Les trois plis, dans l'ordre. */
const cles = [...cartes.compte.innerHTML.matchAll(/data-cle="([a-z]+)"/g)]
  .map(function (trouve) { return trouve[1]; });
assert.deepStrictEqual(cles, ["minute", "jour", "plafonds"]);

/*
Les quatre limites d'un modèle sous sa ligne du jour, étiquetées et dans
l'ordre. Les numérateurs de la minute viennent de la fenêtre du régulateur.
*/
const quatreLimites = {
  ...base,
  sluicer: {
    ...base.sluicer,
    fenetres: [{ modele: "m", jetons_minute: 123000, requetes_minute: 25 }],
    allures: [{ modele: "m", allure_minute: 123000, allure_requetes: 25 }],
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      tpm_modeles: [{ modele: "m", valeur: 246000, source: "relevé sur le compte", depuis_secs: 5 }],
      rpm: [{ modele: "m", valeur: 50, source: "relevé sur le compte", depuis_secs: 5 }],
    },
    journee: [{ modele: "m", requetes: 100, jetons: 1000, rpd: 1000, tpd: 20000 }],
  },
};
/* Seize relevés : la barre TPM suit l'allure, son inertie est passée. */
for (let releve = 0; releve < 16; releve += 1) {
  afficherCompte(quatreLimites);
}
const etiquettes = [...cartes.compte.innerHTML.matchAll(/class="grandeur">([A-Z]{3})</g)]
  .map(function (trouve) { return trouve[1]; });
assert.deepStrictEqual(etiquettes, ["TPM", "RPM", "RPD", "TPD"]);
/* 123 000 sur 246 000 : la barre TPM est à moitié pleine. */
assert.match(cartes.compte.innerHTML, /inset\(0 50\.0% 0 0\)/);

/* Modèle sans TPM ni quota du jour : les trois rangées restent, éteintes. */
afficherCompte({
  ...base,
  modeles: [{ modele: "m" }],
  sluicer: {
    ...base.sluicer,
    fenetres: [],
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      rpm: [{ modele: "m", valeur: 50, source: "relevé sur le compte", depuis_secs: 5 }],
    },
    journee: [{ modele: "m", requetes: 100, jetons: 1000, rpd: null, tpd: null }],
  },
});
assert.strictEqual((cartes.compte.innerHTML.match(/segments libre/g) || []).length, 3);

/*
Au premier rendu, seule la minute s'ouvre : c'est ce qui bouge. Ensuite c'est
le choix de l'utilisateur qui vaut, y compris s'il la referme.
*/
function pliDe(cle) {
  return cartes.compte.querySelectorAll("details")
    .find(function (candidat) { return candidat.dataset.cle === cle; });
}

cartes.compte.innerHTML = "";
const etatCompte = {
  ...base,
  modeles: [{ modele: "m" }],
  sluicer: {
    ...base.sluicer,
    fenetres: [{ modele: "m", jetons_minute: 10, requetes_minute: 1 }],
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      tpm_modeles: [{ modele: "m", valeur: 100, source: "relevé sur le compte", depuis_secs: 5 }],
    },
    journee: [{ modele: "m", requetes: 3, jetons: 10, rpd: 100, tpd: null }],
  },
};
afficherCompte(etatCompte);
assert.strictEqual(pliDe("minute").open, true, "la minute devrait s'ouvrir");
assert.strictEqual(pliDe("jour").open, false, "le jour devrait rester fermé");
assert.strictEqual(pliDe("plafonds").open, false, "les plafonds devraient rester fermés");

/* Le choix de l'utilisateur survit au relevé suivant. */
pliDe("minute").open = false;
pliDe("plafonds").open = true;
afficherCompte(etatCompte);
assert.strictEqual(pliDe("minute").open, false, "le pli refermé s'est rouvert");
assert.strictEqual(pliDe("plafonds").open, true, "le pli ouvert s'est refermé");

/* Au rechargement, les plis gardés l'emportent sur la minute ouverte d'office,
   liste vide comprise. Un autre relevé à chaque fois : un contenu inchangé
   n'est pas réécrit. */
cartes.compte.innerHTML = "";
localStorage["plis-compte"] = JSON.stringify(["jour"]);
afficherCompte({
  ...etatCompte,
  sluicer: { ...etatCompte.sluicer, fenetres: [{ modele: "m", jetons_minute: 20, requetes_minute: 2 }] },
});
assert.strictEqual(pliDe("minute").open, false, "la minute s'est ouverte d'office");
assert.strictEqual(pliDe("jour").open, true, "le pli gardé est resté fermé");
cartes.compte.innerHTML = "";
localStorage["plis-compte"] = "[]";
afficherCompte(etatCompte);
assert.strictEqual(pliDe("minute").open, false, "une liste vide doit tout laisser fermé");
delete localStorage["plis-compte"];

/* Appelé depuis le démarrage mais rien consommé aujourd'hui : dans la minute,
   pas dans le jour. */
cartes.compte.innerHTML = "";
afficherCompte({
  ...etatCompte,
  sluicer: { ...etatCompte.sluicer, journee: [] },
});
assert.match(cartes.compte.innerHTML, /<summary>minute : 1 modèle\(s\)/);
assert.match(cartes.compte.innerHTML, /<summary>jour : aucun modèle<\/summary>/);

/*
Le pourcentage de la minute se colore aux mêmes paliers que la carte quota,
et le niveau de la ligne suit : 90 % du TPM passe en rouge.
*/
cartes.compte.innerHTML = "";
oublierAffiche();
const minuteChargee = {
  ...base,
  modeles: [{ modele: "m" }],
  sluicer: {
    ...base.sluicer,
    fenetres: [{ modele: "m", jetons_minute: 90, requetes_minute: 1 }],
    allures: [{ modele: "m", allure_minute: 90, allure_requetes: 1 }],
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      tpm_modeles: [{ modele: "m", valeur: 100, source: "relevé sur le compte", depuis_secs: 5 }],
    },
    journee: [],
  },
};
for (let releve = 0; releve < 16; releve += 1) {
  afficherCompte(minuteChargee);
}
/* La barre porte l'allure : 90 % du TPM une fois l'inertie passée. */
assert.match(cartes.compte.innerHTML, /inset\(0 10\.0% 0 0\)/);
/* Le point reste gris : la barre dit déjà la charge. */
assert.match(cartes.compte.innerHTML, /niv calme[^>]*>●/);

/*
Le pli de la minute garde l'ordre de mise en route : le premier modèle vu
ouvre la liste, même si le suivant est plus chargé.
*/
cartes.compte.innerHTML = "";
afficherCompte({
  ...base,
  modeles: [{ modele: "calme" }, { modele: "charge" }],
  sluicer: {
    ...base.sluicer,
    fenetres: [
      { modele: "calme", jetons_minute: 10000, requetes_minute: 2 },
      { modele: "charge", jetons_minute: 90000, requetes_minute: 3 },
    ],
    plafonds: {
      ...base.sluicer.plafonds,
      compte_aligne: true,
      tpm_modeles: [
        { modele: "calme", valeur: 100000, source: "relevé sur le compte", depuis_secs: 5 },
        { modele: "charge", valeur: 100000, source: "relevé sur le compte", depuis_secs: 5 },
      ],
    },
    journee: [],
  },
});
assert.match(cartes.compte.innerHTML, /<summary>minute : 2 modèle\(s\)<\/summary>/);
assert.ok(cartes.compte.innerHTML.indexOf(">calme<") < cartes.compte.innerHTML.indexOf(">charge<"),
          "le premier modèle mis en route devrait ouvrir le pli");

/*
Un modèle qui ne consomme plus garde sa ligne un moment, puis la perd : la
carte revient à ce qu'elle montre au lancement plutôt que d'accumuler des
lignes à zéro. Le temps est passé en argument, sans quoi il faudrait attendre
cinq minutes pour vérifier l'oubli.
*/
const repos = [{ modele: "parti", jetons_minute: 0, requetes_minute: 0 }];
const actif = [{ modele: "parti", jetons_minute: 500, requetes_minute: 1 }];
const t0 = 1_000_000;

assert.strictEqual(fenetresActives(repos, t0).length, 0,
                   "un modèle jamais vu travailler n'a pas de ligne");
assert.strictEqual(fenetresActives(actif, t0).length, 1);
assert.strictEqual(fenetresActives(repos, t0 + 4 * 60 * 1000).length, 1,
                   "quatre minutes plus tard, la ligne est encore là");
assert.strictEqual(fenetresActives(repos, t0 + 6 * 60 * 1000).length, 0,
                   "au-delà de cinq minutes, elle s'en va");
