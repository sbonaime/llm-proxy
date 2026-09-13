/* La courbe du quota : relevé, mémoire de session, tracé. */

/* Historique du quota, tenu dans la page et nulle part ailleurs : le proxy ne
   garde qu'un instantané, l'historique relevant de l'export OTLP.

   Un point toutes les 30 s, 60 points, soit une demi-heure. Le relevé arrive
   chaque seconde mais la mesure porte sur une fenêtre glissante de 60 s. */
const QUOTA_PAS_MS = 30000;
const QUOTA_POINTS = 60;
/* Un point par relevé : les jetons `v`, la part du plafond `p`, le modèle `m`
   et l'heure `h`. La part importe autant que les jetons, deux modèles n'ayant
   pas le même plafond : 200 000 jetons valent 81 % chez deepseek-v4-flash pour
   100 % ailleurs. Elle est nulle quand le plafond était inconnu. */
const quotaPoints = [];
let quotaDernierPoint = 0;

/* L'heure d'un point, en heures et minutes : la seconde n'apporte rien sur un
   pas de trente secondes. */
function heureCourte(maintenant) {
  const date = new Date(maintenant);
  return String(date.getHours()).padStart(2, "0") + ":"
    + String(date.getMinutes()).padStart(2, "0");
}

/* Le modèle le plus chargé, celui que le verdict commente déjà : c'est lui qui
   touchera le quota en premier. Le quota d'Albert se comptant par modèle, le
   plus chargé est celui qui occupe la plus grande part de son propre plafond.
   Rend vrai quand un point a été ajouté : l'appelant sait alors qu'il y a
   quelque chose de neuf à dessiner. */
function releverQuota(modeles, maintenant) {
  if (maintenant - quotaDernierPoint < QUOTA_PAS_MS) {
    return false;
  }
  quotaDernierPoint = maintenant;

  let pic = { jetons: 0, part: null, modele: "" };
  modeles.forEach(function (modele) {
    const plafond = plafondDe(modele.modele);
    const part = plafond
      ? Math.round((modele.jetons_minute / plafond) * 100)
      : null;
    /* À part connue, elle décide ; sinon on retombe sur les jetons bruts. */
    const gagne = pic.part === null || part === null
      ? modele.jetons_minute > pic.jetons
      : part > pic.part;
    if (gagne) {
      pic = { jetons: modele.jetons_minute, part: part, modele: modele.modele };
    }
  });

  quotaPoints.push({
    v: pic.jetons, p: pic.part, m: pic.modele, h: heureCourte(maintenant),
  });
  if (quotaPoints.length > QUOTA_POINTS) {
    quotaPoints.shift();
  }
  quotaSauver();
  return true;
}

/* L'historique survit à la navigation entre les trois pages et au rechargement
   de l'onglet : sans cela, un aller-retour sur le journal effaçait la
   demi-heure observée. Le stockage peut manquer, d'où le try/catch. */
const QUOTA_CLE = "quota-historique";

function quotaSauver() {
  try {
    localStorage[QUOTA_CLE] = JSON.stringify({
      t: quotaDernierPoint, points: quotaPoints,
    });
  } catch (erreur) {
    /* Stockage indisponible : l'historique ne survivra pas au rechargement. */
  }
}

/* Ce que le stockage rend pour cette session, sinon null. Séparé de la
   restauration elle-même : la décision se vérifie, la mutation non. */
function quotaRelevesStockes(maintenant) {
  try {
    const brut = JSON.parse(localStorage[QUOTA_CLE] || "null");
    /* Un enregistrement d'avant les points est abandonné : il périme en trente
       minutes de toute façon. */
    if (!brut || !Array.isArray(brut.points)) {
      return null;
    }
    /* Passé la fenêtre affichée, ces relevés décrivent une autre session. */
    if (maintenant - brut.t > QUOTA_PAS_MS * QUOTA_POINTS) {
      return null;
    }
    return { t: brut.t, points: brut.points.slice(-QUOTA_POINTS) };
  } catch (erreur) {
    /* Entrée illisible : on repart d'un historique vide. */
    return null;
  }
}

function quotaRestaurer(maintenant) {
  const repris = quotaRelevesStockes(maintenant);
  if (!repris) {
    return;
  }
  quotaPoints.push.apply(quotaPoints, repris.points);
  quotaDernierPoint = repris.t;
}

/* Ce qu'une barre dit au survol : quand, qui, combien. Un point d'avant
   l'enregistrement des noms se contente des jetons. */
function titreBarre(point, partConnue) {
  const morceaux = [];
  if (point.h) {
    morceaux.push(point.h);
  }
  if (point.m) {
    morceaux.push(point.m);
  }
  morceaux.push(nombre(point.v) + " jetons"
                + (partConnue ? " (" + point.p + " %)" : ""));
  return morceaux.join(" · ");
}

/* Les modèles qui ont tenu le pic, du plus souvent au moins souvent. Au-delà
   de trois la légende s'allonge sans rien apprendre. */
function modelesDeLaCourbe() {
  const comptes = new Map();
  quotaPoints.forEach(function (point) {
    if (point.m) {
      comptes.set(point.m, (comptes.get(point.m) || 0) + 1);
    }
  });

  const classes = Array.from(comptes.entries()).sort(function (premier, second) {
    return second[1] - premier[1] || premier[0].localeCompare(second[0]);
  });
  const tete = classes.slice(0, 3).map(function (entree) {
    return entree[0] + " " + entree[1] + " point(s)";
  });
  if (classes.length > 3) {
    tete.push("+ " + (classes.length - 3) + " autres");
  }
  return tete.join(", ");
}

/*
Une barre par relevé, à la part de son propre plafond. Sans plafond connu la
hauteur suit le pic observé et la couleur se tait : une barre haute ne dirait
alors que "le plus chargé des relevés", pas "près de la limite".
*/
function barresQuota(echelle, plafond) {
  return quotaPoints.map(function (point) {
    const connue = point.p !== null && point.p !== undefined;
    const part = connue
      ? Math.min(100, point.p)
      : Math.min(100, Math.round((point.v / echelle) * 100));
    /* La couleur demande un dénominateur réel : celui du point ou, à défaut,
       le plafond commun passé à la courbe. Les cinq tranches de la page servent
       aussi ici, à raison de vingt points chacune. */
    /* Sous 1 %, la barre a la hauteur du trait de base : même couleur, sinon la
       ligne se mouchette. L'infobulle garde le compte exact. */
    let tranche = "";
    if (part < 1) {
      tranche = "zero";
    } else if (connue || plafond) {
      tranche = TRANCHES[Math.min(19, Math.floor(part / 5))];
    }
    return '<span class="' + tranche + '" style="height:' + Math.max(2, part)
      + '%" title="' + texte(titreBarre(point, connue)) + '"></span>';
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
  if (quotaPoints.length < 2) {
    figure.hidden = true;
    return;
  }
  figure.hidden = false;

  const pic = picQuota();
  /* Sans plafond connu, l'échelle suit la plus grosse barre, pas le pic : ce
     dernier est choisi à la part et peut être plus petit en jetons, ce qui
     écrêtait les barres au-dessus de lui. */
  const echelle = plafond || plusGrosseBarre() || 1;
  const remplies = barresQuota(echelle, plafond);

  /*
  Les emplacements non relevés sont rendus vides plutôt qu'omis, puis posés à
  gauche : le relevé le plus récent reste ainsi collé au bord droit, toujours
  au même endroit, la zone vide se lisant comme le temps d'avant la mesure.
  */
  const vides = new Array(QUOTA_POINTS - remplies.length)
    .fill('<span class="vide"></span>').join("");
  trace.innerHTML = vides + remplies.join("");
  legende.textContent = legendeCourbe(pic, echelle, plafond);
}

/* La légende sous la courbe : durée couverte, pic et modèles qui l'ont tenu. */
function legendeCourbe(pic, echelle, plafond) {
  let partPic = pic.part;
  if (pic.part === null && plafond) {
    partPic = Math.round((pic.jetons / echelle) * 100);
  }
  const minutes = Math.round((quotaPoints.length - 1) * QUOTA_PAS_MS / 60000);

  let legende = minutes < 1 ? "moins d'une minute" : minutes + " min";
  legende += " · pic " + nombre(pic.jetons) + " jetons/min";
  if (pic.heure) {
    legende += " à " + pic.heure;
  }
  if (partPic !== null) {
    legende += " (" + partPic + " % du plafond)";
  }
  const qui = modelesDeLaCourbe();
  if (qui) {
    legende += " · " + qui;
  }
  return legende;
}

/* Les jetons du plus gros relevé : l'échelle de secours quand aucun plafond
   n'est connu, pour qu'aucune barre ne dépasse le haut du cadre. */
function plusGrosseBarre() {
  return quotaPoints.reduce(function (haut, point) {
    return Math.max(haut, point.v);
  }, 0);
}

/*
Le point de plus forte charge et les jetons qui vont avec. La part prime sur
les jetons : le relevé le plus bavard n'est pas le plus près de sa limite quand
deux modèles n'ont pas le même plafond.
*/
function picQuota() {
  let pic = { jetons: 0, part: null, heure: "" };
  quotaPoints.forEach(function (point) {
    const part = point.p === undefined ? null : point.p;
    const gagne = pic.part === null || part === null
      ? point.v > pic.jetons
      : part > pic.part;
    if (gagne) {
      pic = { jetons: point.v, part: part, heure: point.h || "" };
    }
  });
  return pic;
}
