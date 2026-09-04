/* Carte du quota par minute : ce qui reste avant le prochain 429. */

/* Le palier d'alerte d'une part de plafond et l'étiquette qui l'accompagne. */
function paliersQuota(part) {
  if (part >= 85) {
    return ["err", "ERROR"];
  }
  if (part >= 60) {
    return ["warn", "WARN"];
  }
  return ["info", "INFO"];
}

/* La fenêtre d'un modèle, à zéro s'il n'a rien envoyé dans la minute. */
function fenetreDe(fenetres, modele) {
  const trouvee = fenetres.find(function (fenetre) {
    return fenetre.modele === modele;
  });
  return trouvee || { modele: modele, jetons_minute: 0, requetes_minute: 0 };
}

/*
Les modèles à montrer : ceux dont on connaît le plafond et qui ont déjà servi
depuis le démarrage. Ils gardent leur ligne à zéro, sans quoi la carte se
vidait au premier silence et le TPM ne se lisait plus nulle part.
*/
function modelesSuivis(fenetres, modeles) {
  return modeles
    .filter(function (modele) { return plafondDe(modele.modele); })
    .map(function (modele) { return fenetreDe(fenetres, modele.modele); });
}

/* La part du plafond qu'un modèle occupe, 0 quand son plafond est inconnu. */
function partQuota(modele) {
  const plafond = plafondDe(modele.modele);
  if (!plafond) {
    return 0;
  }
  return Math.round((modele.jetons_minute / plafond) * 100);
}

/* Quand la fenêtre se desserre : la plus ancienne entrée sort des 60 s et rend
   ses jetons. Les secondes descendent au rythme des relevés, sans minuterie. */
function ligneLiberation(plusCharge) {
  const plafond = plafondDe(plusCharge.modele);
  if (!plafond || !plusCharge.jetons_liberes || plusCharge.liberation_secs === null) {
    return "";
  }

  const marge = Math.max(0, plafond - plusCharge.jetons_minute);
  const taille = plusCharge.requetes_minute > 0
    ? Math.round(plusCharge.jetons_minute / plusCharge.requetes_minute)
    : 0;
  const appels = taille > 0
    ? ", de quoi passer " + Math.floor((marge + plusCharge.jetons_liberes) / taille)
      + " appel(s) de la taille courante"
    : "";

  return ligne("info", "⏳", "dans " + duree(plusCharge.liberation_secs, true),
               nombre(plusCharge.jetons_liberes),
               "jetons se libèrent" + appels,
               "La plus ancienne requête sort de la fenêtre de 60 s");
}

/* Ce qui reste avant le plafond, en jetons puis en appels de la taille de ceux
   qui viennent de passer. C'est ce que cette carte a en propre. */
function resteQuota(plusCharge, plafond) {
  const marge = Math.max(0, plafond - plusCharge.jetons_minute);
  const taille = plusCharge.requetes_minute > 0
    ? Math.round(plusCharge.jetons_minute / plusCharge.requetes_minute)
    : 0;
  if (taille === 0) {
    return "reste " + nombre(marge) + " jetons.";
  }
  return "reste " + nombre(marge) + " jetons ≈ "
    + Math.floor(marge / taille) + " appels de cette taille.";
}

/* Verdict porté par le modèle le plus chargé, celui qui touchera le quota en
   premier. La carte n'a plus de ligne : tout se dit ici. */
function verdictQuota(plusCharge) {
  const plafond = plafondDe(plusCharge.modele);
  if (!plafond) {
    return "Aucun plafond connu : le compte n'en déclare pas encore.";
  }

  const part = Math.round((plusCharge.jetons_minute / plafond) * 100);
  const situation = texte(plusCharge.modele) + " à " + part + " % du plafond de "
    + nombre(plafond) + " jetons/min : " + resteQuota(plusCharge, plafond);

  if (part >= 85) {
    return '<span class="niv err">🛑</span> ' + situation
      + " La prochaine requête de taille comparable franchit le quota :"
      + " Albert répondra 429.";
  }
  if (part >= 60) {
    return '<span class="niv warn">⚠️</span> ' + situation
      + " Au rythme actuel, la marge se referme avant la fin de la minute.";
  }
  return situation;
}

/* Carte de tête : le modèle le plus sollicité de la dernière minute, celui
   qui décide si la session va au mur. */
function afficherQuota(fenetres, modeles) {
  const entete = document.getElementById("entete-quota");
  const corps = document.getElementById("quota");
  const verdict = document.getElementById("verdict");

  /* Avant le tri : une minute sans appel est un point à zéro, pas un trou dans
     la courbe. */
  releverQuota(fenetres, Date.now());
  afficherCourbeQuota(PLAFOND);

  /* Le tri porte sur la part du plafond, pas sur les jetons : c'est le plus
     près de sa limite qui la touchera en premier, pas le plus bavard. À part
     égale, l'ordre alphabétique évite que la ligne danse. */
  const suivis = modelesSuivis(fenetres, modeles);
  suivis.sort(function (gauche, droite) {
    return partQuota(droite) - partQuota(gauche)
      || gauche.modele.localeCompare(droite.modele);
  });

  /* Plus aucune ligne de modèle : le pli "minute" de la carte compte les porte
     toutes. Restent la courbe, le compte à rebours et le verdict, qui disent ce
     qui va se passer. */
  corps.innerHTML = "";
  const liberation = document.getElementById("liberation");
  liberation.innerHTML = "";

  const tete = suivis[0];
  if (!tete) {
    entete.innerHTML = "<b>quota</b>: fenêtre glissante de 60 s, jetons d'entrée";
    verdict.textContent = "Aucun modèle appelé depuis le démarrage.";
    return;
  }

  entete.innerHTML = "<b>quota</b>{" + texte(tete.modele)
    + "}: fenêtre glissante de 60 s, jetons d'entrée";

  /* Le repos se dit dans le verdict, pas par une ligne qui disparaît. */
  if (tete.jetons_minute === 0) {
    verdict.textContent =
      "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
    return;
  }

  liberation.innerHTML = ligneLiberation(tete);
  verdict.innerHTML = verdictQuota(tete);
}
