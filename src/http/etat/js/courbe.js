/* La courbe du quota : relevé, mémoire de session, tracé. */

/* Historique du quota, tenu dans la page et nulle part ailleurs : le proxy ne
   garde qu'un instantané, l'historique relevant de l'export OTLP.

   Un point toutes les 30 s, 60 points, soit une demi-heure. Le relevé arrive
   toutes les 5 s mais la mesure porte sur une fenêtre glissante de 60 s. */
const QUOTA_PAS_MS = 30000;
const QUOTA_POINTS = 60;
const quotaHistorique = [];
let quotaDernierPoint = 0;

/* Le modèle le plus chargé, celui que le verdict commente déjà : c'est lui qui
   touchera le quota en premier, et le quota d'Albert se compte par modèle. */
function releverQuota(modeles, maintenant) {
  if (maintenant - quotaDernierPoint < QUOTA_PAS_MS) { return; }
  quotaDernierPoint = maintenant;
  const pics = modeles.map(function (modele) { return modele.jetons_entree_minute; });
  quotaHistorique.push(pics.length ? Math.max.apply(null, pics) : 0);
  if (quotaHistorique.length > QUOTA_POINTS) { quotaHistorique.shift(); }
  quotaSauver();
}

/* L'historique survit à la navigation entre les trois pages et au rechargement
   de l'onglet : sans cela, un aller-retour sur le journal effaçait la
   demi-heure observée. Le stockage peut manquer, d'où le try/catch. */
const QUOTA_CLE = "quota-historique";

function quotaSauver() {
  try {
    localStorage[QUOTA_CLE] = JSON.stringify({ t: quotaDernierPoint, v: quotaHistorique });
  } catch (e) { /* stockage indisponible */ }
}

/* Ce que le stockage rend pour cette session, ou null. Séparé de la
   restauration elle-même : la décision se vérifie, la mutation non. */
function quotaRelevesStockes(maintenant) {
  try {
    const brut = JSON.parse(localStorage[QUOTA_CLE] || "null");
    if (!brut || !Array.isArray(brut.v)) { return null; }
    /* Passé la fenêtre affichée, ces relevés décrivent une autre session. */
    if (maintenant - brut.t > QUOTA_PAS_MS * QUOTA_POINTS) { return null; }
    return { t: brut.t, v: brut.v.slice(-QUOTA_POINTS) };
  } catch (e) { return null; /* entrée illisible */ }
}

function quotaRestaurer(maintenant) {
  const repris = quotaRelevesStockes(maintenant);
  if (!repris) { return; }
  quotaHistorique.push.apply(quotaHistorique, repris.v);
  quotaDernierPoint = repris.t;
}

/* Cinq tranches de vingt points, de A au repos à E contre le plafond. Les
   seuils 60 et 85 de la carte ne servent pas ici : l'oeil compte des barres
   rouges, il ne lit pas un chiffre. */
function quotaTranche(part) {
  if (part >= 80) { return "e"; }
  if (part >= 60) { return "d"; }
  if (part >= 40) { return "c"; }
  if (part >= 20) { return "b"; }
  return "";
}

/*
Une barre par relevé. Sans plafond la couleur mentirait : une barre haute ne
dirait alors que "le plus chargé des relevés", pas "près de la limite".
*/
function barresQuota(echelle, plafond) {
  return quotaHistorique.map(function (jetons) {
    const part = Math.min(100, Math.round((jetons / echelle) * 100));
    const tranche = plafond ? quotaTranche(part) : "";
    return '<span class="' + tranche + '" style="height:' + Math.max(2, part) + '%"></span>';
  });
}

/* Le plafond est passé plutôt que lu dans le global : la fonction devient
   vérifiable sans monter toute la page. */
function afficherCourbeQuota(plafond) {
  const figure = document.getElementById("courbe-quota");
  const trace = document.getElementById("trace-quota");
  const legende = document.getElementById("legende-quota");

  /* Deux points sont le minimum pour une ligne : en dessous, rien à montrer. */
  if (quotaHistorique.length < 2) { figure.hidden = true; return; }
  figure.hidden = false;

  const pic = Math.max.apply(null, quotaHistorique);
  /* Sans plafond connu, l'échelle suit le pic observé : la forme reste
     lisible, seule la hauteur perd son sens absolu. */
  const echelle = plafond || pic || 1;
  const remplies = barresQuota(echelle, plafond);

  /*
  Les emplacements non relevés sont rendus vides plutôt qu'omis, et posés à
  gauche : le relevé le plus récent reste ainsi collé au bord droit, toujours
  au même endroit, et la zone vide se lit comme le temps d'avant la mesure.
  */
  const vides = new Array(QUOTA_POINTS - remplies.length)
    .fill('<span class="vide"></span>').join("");
  trace.innerHTML = vides + remplies.join("");

  const partPic = Math.round((pic / echelle) * 100);
  const minutes = Math.round((quotaHistorique.length - 1) * QUOTA_PAS_MS / 60000);
  legende.textContent = (minutes < 1 ? "moins d'une minute" : minutes + " min")
    + " · pic " + nombre(pic) + " jetons/min"
    + (plafond ? " (" + partPic + " % du plafond)" : "");
}
