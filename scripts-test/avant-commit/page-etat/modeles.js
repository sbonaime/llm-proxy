/* Signalement des modèles ralentis et carte des clients. */

const { assert, cartes, modele, dispo } = require("./commun");

/* Le résumé d'une ligne, sans son pli : ce que la carte montre repliée. */
function resume() {
  return cartes.modeles.innerHTML.split("</summary>")[0];
}

/* Les ✔ et les ✘ du pli, comptés : un critère qui disparaît se voit ici. */
function combien(html, signe) {
  return (html.match(new RegExp(signe, "g")) || []).length;
}

/* 5. Débit effondré face à l'ordinaire du modèle : signalé et nommé. */
afficherModeles([modele("openweight-code", 2, 22), modele("openweight-medium", 45, 47)]);
assert.match(cartes["note-modeles"].textContent, /openweight-code débite 2 jetons\/s contre 22/);
/* La comparaison reste dans la note, pas sur la ligne, qui n'a pas la place. */
assert.doesNotMatch(cartes.modeles.innerHTML, /au lieu de/);
assert.doesNotMatch(cartes["note-modeles"].textContent, /openweight-medium/);
/* La tortue suit le nom du modèle, elle n'ouvre plus la ligne. */
assert.match(cartes.modeles.innerHTML, /class="cle">openweight-code 🐢</);
assert.doesNotMatch(cartes.modeles.innerHTML, /class="niv[^>]*>🐢/);

/*
6. Un modèle lent par nature n'est pas un modèle ralenti : la comparaison
   porte sur son propre ordinaire, jamais sur un seuil absolu.
*/
afficherModeles([modele("openweight-lent", 3, 4)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/* 7. Sans ordinaire connu (trop peu d'appels), aucun verdict. */
afficherModeles([modele("openweight-neuf", 2, null)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/*
8. Moyenne flatteuse, creux profond : irrégulier, pas ralenti. C'est le cas
   que la moyenne seule laissait passer.
*/
afficherModeles([modele("openweight-code", 30, 32, 4)]);
assert.match(cartes["note-modeles"].textContent, /irrégulier, jusqu'à 4 jetons\/s/);
assert.match(cartes.modeles.innerHTML, /〰️/);
assert.doesNotMatch(cartes.modeles.innerHTML, /🐢/);

/* 9. Ralenti et creux à la fois : un seul signe, le plus grave. */
afficherModeles([modele("openweight-code", 2, 40, 1)]);
assert.match(cartes.modeles.innerHTML, /🐢/);
assert.doesNotMatch(cartes.modeles.innerHTML, /〰️/);

/*
10. Sous un jeton par seconde, la division entière donne zéro : l'afficher
    tel quel laissait croire à un modèle muet.
*/
afficherModeles([modele("openweight-code", 0, 5, 0)]);
assert.match(cartes.modeles.innerHTML, /moins de 1 j\/s/);
assert.doesNotMatch(cartes.modeles.innerHTML, /\b0 j\/s/);
assert.match(cartes["note-modeles"].textContent, /moins de 1 jeton\/s contre 5 d'ordinaire/);

/*
10 bis. Tous les critères satisfaits : la ligne repliée ne porte aucun signe,
    le pli porte six verdicts et la disponibilité à 100 % reste dans le pli
    plutôt que de prendre la place du nom du modèle.
*/
const sain = modele("openweight-large", 38, 40);
sain.latence_p95_ms = 4200;
sain.pic_contexte_pct = 41;
sain.dispo = dispo(100, 0, 2, 310);
afficherModeles([sain]);
assert.match(cartes.modeles.innerHTML, /data-cle="openweight-large"/);
assert.strictEqual(combien(cartes.modeles.innerHTML, "✔"), 6);
assert.doesNotMatch(cartes.modeles.innerHTML, /✘|🔴|⚠️/);
assert.doesNotMatch(resume(), /24 h/);
assert.match(cartes.modeles.innerHTML, /24 h 100 % · 7 j 100 %/);

/*
10 ter. Disponibilité tombée sous le seuil : la ligne passe au rouge et porte
    le taux, seul chiffre du pli qui remonte sur la ligne. Le creux à 4 j/s
    pour 9 j/s de moyenne n'est pas une irrégularité : le modèle est lent
    partout, ce que "débit conforme" dit déjà.
*/
const tombe = modele("deepseek-v4-flash", 9, 40, 4);
tombe.latence_p95_ms = 14500;
tombe.pic_contexte_pct = 94;
tombe.dispo = dispo(88, 6, 9, 44);
afficherModeles([tombe]);
assert.match(resume(), /🔴/);
assert.match(resume(), /24 h 88 %/);
assert.strictEqual(combien(cartes.modeles.innerHTML, "✘"), 5);
assert.strictEqual(combien(cartes.modeles.innerHTML, "✔"), 1);
assert.match(cartes.modeles.innerHTML, /6 requête\(s\) touchée\(s\)/);

/*
10 quater. Un seul critère hors seuil, sans que le débit y soit pour rien :
    le signe générique, faute de glyphe qui nomme le contexte.
*/
const contexte = modele("openweight-medium", 40, 41);
contexte.latence_p95_ms = 3000;
contexte.pic_contexte_pct = 94;
contexte.dispo = dispo(100, 0, 0, 80);
afficherModeles([contexte]);
assert.match(resume(), /⚠️/);
assert.doesNotMatch(resume(), /🐢|🔴/);

/*
10 quinquies. Modèle au repos : aucun verdict n'est affirmé. Le proxy ne sonde
    pas Albert, gris n'est pas vert.
*/
afficherModeles([modele("openweight-code", null, null)]);
assert.match(cartes.modeles.innerHTML, /sans mesure/);
assert.doesNotMatch(cartes.modeles.innerHTML, /✔|✘|🔴|⚠️/);
assert.match(cartes.modeles.innerHTML, /aucune requête sur les 24 dernières heures/);

/*
10 sexies. Un pli ouvert survit au relevé suivant : sans cela, la carte se
    refermait sous le curseur chaque seconde.
*/
afficherModeles([sain, tombe]);
const plis = cartes.modeles.querySelectorAll("details");
plis.find(function (pli) { return pli.dataset.cle === "openweight-large"; }).open = true;
sain.requetes = 13;
afficherModeles([sain, tombe]);
const rouvert = cartes.modeles.querySelectorAll("details")
  .find(function (pli) { return pli.dataset.cle === "openweight-large"; });
assert.strictEqual(rouvert.open, true);

/*
10 septies. L'histogramme du pli : vingt-quatre barres quelle que soit la
    période couverte, vides là où le proxy n'a rien enregistré. Dix heures
    machine éteinte laissent donc dix trous, jamais dix heures calmes, et
    l'heure de la panne est nommée dans la légende.
*/
const coupe = modele("openweight-large", 38, 40);
coupe.dispo = dispo(94, 2, 0, 30);
coupe.dispo.heures = [
  { rang: 0, appels: 12, pannes: 0 },
  { rang: 13, appels: 8, pannes: 2 },
  { rang: 23, appels: 12, pannes: 0 },
];
afficherModeles([coupe]);
const barres = cartes.modeles.innerHTML.split('class="barres"')[1].split("</div>")[0];
assert.strictEqual(combien(barres, "<span"), 24);
assert.strictEqual(combien(barres, 'class="vide"'), 21);
assert.strictEqual(combien(barres, 'class="panne"'), 1);
assert.match(barres, /rien d'enregistré, trafic nul ou proxy arrêté/);
assert.match(cartes.modeles.innerHTML, /pannes : (hier )?\d\d h/);
/* La barre la plus haute est à cent pour cent, les autres à l'échelle. */
assert.match(barres, /height:100%/);
assert.match(barres, /height:67%/);

/* 10 octies. Sans aucune heure relevée, pas de cadre vide : rien du tout. */
afficherModeles([modele("openweight-code", 30, 31)]);
assert.doesNotMatch(cartes.modeles.innerHTML, /class="barres"/);

/*
10 nonies. Session d'appels d'outils, cas de deepseek le 2026-09-23 : Albert ne
    compte aucun jeton de sortie, donc pas de débit en jetons. Le repli en
    caractères garde le verdict, dans son unité.
*/
const outils = modele("deepseek-v4-flash", null, null);
outils.debit_caracteres_minute = 40;
outils.debit_caracteres_habituel = 300;
afficherModeles([outils]);
assert.match(cartes.modeles.innerHTML, /40 c\/s/);
assert.match(cartes.modeles.innerHTML, /🐢/);
assert.match(cartes.modeles.innerHTML, /débit conforme à l'habitude/);
assert.match(cartes.modeles.innerHTML, /40 c\/s contre 300/);
assert.match(cartes["note-modeles"].textContent, /débite 40 caractères\/s contre 300 d'ordinaire/);
/* Le creux reste en jetons : il se mesure appel par appel, ce que les
   caractères ne font pas. */
assert.doesNotMatch(cartes.modeles.innerHTML, /creux/);

/*
10 decies. Le journal des pannes : un pli sous les modèles, la plus récente en
    tête, rien du tout tant qu'Albert n'est pas tombé.
*/
/* L'heure d'un incident ou d'un échange : "12 oct. 14 h 02". */
const MOMENT = String.raw`\d{1,2}\s\S+ \d{2} h \d{2}`;
afficherModeles([sain]);
assert.doesNotMatch(cartes.modeles.innerHTML, /data-cle="incidents"/);
const pannes = [
  { modele: "openweight-large", statut: 502, motif: "Bad Gateway",
    debut_unix: 1760270520, duree_secs: 200, tentatives: 12 },
  { modele: "<b>m</b>", statut: 503, motif: 'modèle "en" panne',
    debut_unix: 1760184000, duree_secs: 0, tentatives: 1 },
];
afficherModeles([sain], pannes);
assert.match(cartes.modeles.innerHTML,
             new RegExp(`<summary>pannes vues : 2, dernière le ${MOMENT}</summary>`));
/* Un 502 vient du frontal : la ligne nomme tout Albert, pas le modèle appelé. */
assert.match(cartes.modeles.innerHTML,
             /<span class="val">3 min 20 s<\/span><span class="suffixe">tout Albert · 502</);
assert.match(cartes.modeles.innerHTML, /title="Bad Gateway · 12 tentative\(s\)"/);
/* Un refus seul n'a pas de durée. Le nom vient du client : il est échappé,
   comme le motif de l'infobulle. */
assert.match(cartes.modeles.innerHTML,
             /<span class="val"><\/span><span class="suffixe">&lt;b&gt;m&lt;\/b&gt; · 503</);
assert.match(cartes.modeles.innerHTML, /title="modèle &quot;en&quot; panne · 1 tentative\(s\)"/);
/* Sans aucun modèle appelé, le journal reste lisible. */
afficherModeles([], pannes);
assert.match(cartes.modeles.innerHTML, /Aucun appel.*data-cle="incidents"/);

/*
10 undecies. Le ruban du pli : une pastille par échange, cinquante places, les
    libres à gauche. La légende ne compte que ce qui a mal tourné. L'infobulle
    donne l'heure de l'échange.
*/
function echanges(...issues) {
  return issues.map(function (issue) { return { issue: issue, unix: 1760270520 }; });
}
const rubane = modele("openweight-large", 38, 40);
rubane.ruban = echanges("abouti", "refus", "abouti", "panne", "coupe", "abouti");
afficherModeles([rubane]);
const ruban = cartes.modeles.innerHTML.split('class="barres ruban"')[1].split("</div>")[0];
assert.strictEqual((ruban.match(/<span/g) || []).length, 50);
assert.strictEqual((ruban.match(/class="vide"/g) || []).length, 44);
assert.match(ruban, new RegExp(`class="c" title="${MOMENT} : refus 429"></span>`
                               + `<span class="" title="${MOMENT} : abouti">`));
assert.match(ruban, new RegExp(`class="panne" title="${MOMENT} : panne"></span>`
                               + `<span class="d" title="${MOMENT} : flux coupé">`));
assert.match(cartes.modeles.innerHTML,
             /échanges récents : 6 · 1 refus 429, 1 panne, 1 flux coupé/);
rubane.ruban = echanges("abouti", "abouti");
afficherModeles([rubane]);
assert.match(cartes.modeles.innerHTML, /échanges récents : 2 · tous aboutis/);
/* Sans échange connu, pas de cadre vide. */
afficherModeles([modele("openweight-code", 30, 31)]);
assert.doesNotMatch(cartes.modeles.innerHTML, /barres ruban/);

/*
10 duodecies. Le temps de réponse par heure : l'heure la plus lente donne
    l'échelle, orange passé dix secondes.
*/
const chrono = modele("openweight-large", 38, 40);
chrono.dispo = dispo(100, 0, 0, 30);
chrono.dispo.heures = [
  { rang: 21, appels: 4, pannes: 0, latence_ms: 2000, latence_max_ms: 9000 },
  { rang: 22, appels: 1, pannes: 1, latence_ms: null, latence_max_ms: null },
  { rang: 23, appels: 6, pannes: 0, latence_ms: 12000, latence_max_ms: 40000 },
];
afficherModeles([chrono]);
const latences = cartes.modeles.innerHTML.split('class="barres latence"')[1].split("</div>")[0];
assert.strictEqual((latences.match(/<span/g) || []).length, 24);
assert.match(latences,
             /class="d" style="height:100%" title="\d\d h : 12\.0 s en moyenne, 40\.0 s au pire"/);
assert.match(latences,
             /class="" style="height:17%" title="\d\d h : 2\.0 s en moyenne, 9\.0 s au pire"/);
/* Une heure de pannes seules n'a pas de durée : sa place reste vide. */
assert.strictEqual((latences.match(/class="vide"/g) || []).length, 22);
assert.match(cartes.modeles.innerHTML,
             /temps de réponse moyen · au plus 12\.0 s à \d\d h/);
/* Sans durée relevée, pas de second histogramme. */
afficherModeles([coupe]);
assert.doesNotMatch(cartes.modeles.innerHTML, /barres latence/);

/*
10 terdecies. Les familles : un intertitre dès que la carte en compte deux, le
    modèle seul de son nom allant sous "autres".
*/
afficherModeles([modele("openweight-large", 38, 40), modele("deepseek-v4-flash", 9, 40),
                 modele("openweight-code", 30, 31)]);
const familles = [...cartes.modeles.innerHTML.matchAll(/<p class="rien">([^<]+)<\/p>|data-cle="([^"]+)"/g)]
  .map(function (trouve) { return trouve[1] || trouve[2]; });
assert.deepStrictEqual(familles, ["openweight", "openweight-large", "openweight-code",
                                  "autres", "deepseek-v4-flash"]);
/* Une seule famille : aucun intertitre. */
afficherModeles([modele("openweight-large", 38, 40), modele("openweight-code", 30, 31)]);
assert.doesNotMatch(cartes.modeles.innerHTML, /class="rien"/);

/*
11. Carte clients : un glyphe par nombre, aucun mot d'unité, le kilojeton
    au-delà de dix mille pour ne pas ronger la ligne.
*/
afficherClients([
  { client: "Charm-Crush/0.88.0", requetes: 412, corrections: 0, jetons_entree_minute: 1840 },
  { client: "claude-cli/1.2.3", requetes: 308, corrections: 212, jetons_entree_minute: 52683 },
]);
assert.match(cartes.clients.innerHTML, /📥 412/);
assert.match(cartes.clients.innerHTML, /🔧 212/);
/*
`\s` et non une espace : toLocaleString sépare les milliers par une espace
fine insécable, invisible à la lecture du fichier.
*/
assert.match(cartes.clients.innerHTML, /1\s840 j\/min/);
assert.match(cartes.clients.innerHTML, /53 kj\/min/);
assert.doesNotMatch(cartes.clients.innerHTML, /correction|appels/);
