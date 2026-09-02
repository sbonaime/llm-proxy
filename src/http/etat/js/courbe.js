/* La courbe du quota : relevé, mémoire de session, tracé. */

/* Historique du quota, tenu dans la page et nulle part ailleurs : le proxy ne
   garde qu'un instantané, l'historique relevant de l'export OTLP.

   Un point toutes les 30 s, 60 points, soit une demi-heure. Le relevé arrive
   toutes les 5 s mais la mesure porte sur une fenêtre glissante de 60 s. */
const QUOTA_PAS_MS = 30000;
const QUOTA_POINTS = 60;
const quotaHistorique = [];
/* La part du plafond de chaque point, `null` quand le plafond était inconnu.
   Les jetons seuls ne suffisent pas : deux modèles n'ont pas le même plafond,
   et 200 000 jetons valent 81 % chez deepseek-v4-flash pour 100 % ailleurs. */
const quotaParts = [];
let quotaDernierPoint = 0;

/* Le modèle le plus chargé, celui que le verdict commente déjà : c'est lui qui
   touchera le quota en premier. Le quota d'Albert se comptant par modèle, le
   plus chargé est celui qui occupe la plus grande part de son propre plafond. */
function releverQuota(modeles, maintenant) {
  if (maintenant - quotaDernierPoint < QUOTA_PAS_MS) { return; }
  quotaDernierPoint = maintenant;

  let pic = { jetons: 0, part: null };
  modeles.forEach(function (modele) {
    const plafond = plafondDe(modele.modele);
    const part = plafond
      ? Math.round((modele.jetons_entree_minute / plafond) * 100)
      : null;
    /* À part connue, elle décide ; sinon on retombe sur les jetons bruts. */
    const gagne = pic.part === null || part === null
      ? modele.jetons_entree_minute > pic.jetons
      : part > pic.part;
    if (gagne) {
      pic = { jetons: modele.jetons_entree_minute, part: part };
    }
  });

  quotaHistorique.push(pic.jetons);
  quotaParts.push(pic.part);
  if (quotaHistorique.length > QUOTA_POINTS) {
    quotaHistorique.shift();
    quotaParts.shift();
  }
  quotaSauver();
}

/* L'historique survit à la navigation entre les trois pages et au rechargement
   de l'onglet : sans cela, un aller-retour sur le journal effaçait la
   demi-heure observée. Le stockage peut manquer, d'où le try/catch. */
const QUOTA_CLE = "quota-historique";

function quotaSauver() {
  try {
    localStorage[QUOTA_CLE] = JSON.stringify({
      t: quotaDernierPoint, v: quotaHistorique, p: quotaParts,
    });
  } catch (e) { /* stockage indisponible */ }
}

/* Ce que le stockage rend pour cette session, sinon null. Séparé de la
   restauration elle-même : la décision se vérifie, la mutation non. */
function quotaRelevesStockes(maintenant) {
  try {
    const brut = JSON.parse(localStorage[QUOTA_CLE] || "null");
    if (!brut || !Array.isArray(brut.v)) { return null; }
    /* Passé la fenêtre affichée, ces relevés décrivent une autre session. */
    if (maintenant - brut.t > QUOTA_PAS_MS * QUOTA_POINTS) { return null; }
    const v = brut.v.slice(-QUOTA_POINTS);
    /* Un historique d'avant les parts n'en porte pas : ces points-là gardent
       une part inconnue plutôt qu'une part inventée. */
    const p = Array.isArray(brut.p) ? brut.p.slice(-QUOTA_POINTS) : [];
    while (p.length < v.length) { p.push(null); }
    return { t: brut.t, v: v, p: p };
  } catch (e) { return null; /* entrée illisible */ }
}

function quotaRestaurer(maintenant) {
  const repris = quotaRelevesStockes(maintenant);
  if (!repris) { return; }
  quotaHistorique.push.apply(quotaHistorique, repris.v);
  quotaParts.push.apply(quotaParts, repris.p);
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
Une barre par relevé, à la part de son propre plafond. Sans plafond connu la
hauteur suit le pic observé et la couleur se tait : une barre haute ne dirait
alors que "le plus chargé des relevés", pas "près de la limite".
*/
function barresQuota(echelle, plafond) {
  return quotaHistorique.map(function (jetons, rang) {
    const connue = quotaParts[rang] !== null && quotaParts[rang] !== undefined;
    const part = connue
      ? Math.min(100, quotaParts[rang])
      : Math.min(100, Math.round((jetons / echelle) * 100));
    /* La couleur demande un dénominateur réel : celui du point ou, à défaut,
       le plafond commun passé à la courbe. */
    const tranche = connue || plafond ? quotaTranche(part) : "";
    return '<span class="' + tranche + '" style="height:' + Math.max(2, part) + '%"></span>';
  });
}

/* Le plafond est passé plutôt que lu dans le global : la fonction devient
   vérifiable sans monter toute la page. Il ne sert plus que d'échelle de
   secours, chaque point portant la part de son propre modèle. */
function afficherCourbeQuota(plafond) {
  const figure = document.getElementById("courbe-quota");
  const trace = document.getElementById("trace-quota");
  const legende = document.getElementById("legende-quota");

  /* Deux points sont le minimum pour une ligne : en dessous, rien à montrer. */
  if (quotaHistorique.length < 2) { figure.hidden = true; return; }
  figure.hidden = false;

  const pic = picQuota();
  /* Sans plafond connu, l'échelle suit le pic observé : la forme reste
     lisible, seule la hauteur perd son sens absolu. */
  const echelle = plafond || Math.max.apply(null, quotaHistorique) || 1;
  const remplies = barresQuota(echelle, plafond);

  /*
  Les emplacements non relevés sont rendus vides plutôt qu'omis, puis posés à
  gauche : le relevé le plus récent reste ainsi collé au bord droit, toujours
  au même endroit, la zone vide se lisant comme le temps d'avant la mesure.
  */
  const vides = new Array(QUOTA_POINTS - remplies.length)
    .fill('<span class="vide"></span>').join("");
  trace.innerHTML = vides + remplies.join("");

  const partPic = pic.part === null && plafond
    ? Math.round((pic.jetons / echelle) * 100)
    : pic.part;
  const minutes = Math.round((quotaHistorique.length - 1) * QUOTA_PAS_MS / 60000);
  legende.textContent = (minutes < 1 ? "moins d'une minute" : minutes + " min")
    + " · pic " + nombre(pic.jetons) + " jetons/min"
    + (partPic === null ? "" : " (" + partPic + " % du plafond)");
}

/*
Le point de plus forte charge et les jetons qui vont avec. La part prime sur
les jetons : le relevé le plus bavard n'est pas le plus près de sa limite quand
deux modèles n'ont pas le même plafond.
*/
function picQuota() {
  let pic = { jetons: 0, part: null };
  quotaHistorique.forEach(function (jetons, rang) {
    const part = quotaParts[rang] === undefined ? null : quotaParts[rang];
    const gagne = pic.part === null || part === null
      ? jetons > pic.jetons
      : part > pic.part;
    if (gagne) {
      pic = { jetons: jetons, part: part };
    }
  });
  return pic;
}
