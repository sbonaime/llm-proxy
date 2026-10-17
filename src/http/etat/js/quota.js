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

/* La part du plafond qu'un modèle occupe, 0 quand son plafond est inconnu. */
function partQuota(modele) {
  const plafond = plafondDe(modele.modele);
  if (!plafond) {
    return 0;
  }
  return Math.round((modele.jetons_minute / plafond) * 100);
}

/* Ce qui reste avant le plafond et la taille moyenne des appels de la minute,
   les deux chiffres dont vivent le verdict et le compte à rebours. */
function margeEtTaille(fenetre, plafond) {
  return {
    marge: Math.max(0, plafond - fenetre.jetons_minute),
    taille: fenetre.requetes_minute > 0
      ? Math.round(fenetre.jetons_minute / fenetre.requetes_minute)
      : 0,
  };
}

/* Quand la fenêtre se desserre : la plus ancienne entrée sort des 60 s et rend
   ses jetons. Les secondes descendent au rythme des relevés, sans minuterie. */
function ligneLiberation(plusCharge) {
  const plafond = plafondDe(plusCharge.modele);
  /* Sur la présence des champs, pas sur leur valeur : une entrée confirmée à
     zéro jeton, qu'un usage tronqué produit, a quand même sa place à rendre. */
  if (!plafond || plusCharge.jetons_liberes == null
      || plusCharge.liberation_secs == null) {
    return "";
  }

  /* La marge n'est pas bornée à zéro ici : au-dessus du plafond, ce qui se
     libère commence par combler le dépassement. */
  const { taille } = margeEtTaille(plusCharge, plafond);
  const apres = Math.max(
    0, plafond - plusCharge.jetons_minute + plusCharge.jetons_liberes);
  const appels = taille > 0
    ? ", de quoi passer " + Math.floor(apres / taille)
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
  const { marge, taille } = margeEtTaille(plusCharge, plafond);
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

  const [niveau] = paliersQuota(part);
  if (niveau === "err") {
    return '<span class="niv err">🛑</span> ' + situation
      + " La prochaine requête de taille comparable franchit le quota :"
      + " Albert répondra 429.";
  }
  if (niveau === "warn") {
    return '<span class="niv warn">⚠️</span> ' + situation
      + " Au rythme actuel, la marge se referme avant la fin de la minute.";
  }
  return situation;
}

/* Le tri porte sur la part du plafond, pas sur les jetons : c'est le plus
   près de sa limite qui la touchera en premier, pas le plus bavard. Les
   jetons départagent avant le nom, deux parts arrondies pareil pouvant
   couvrir une fenêtre vide et une fenêtre chargée. */
function suivisParPartDuQuota(fenetres, modeles) {
  const suivis = fenetresSuivies(fenetres, modeles);
  suivis.sort(function (gauche, droite) {
    return partQuota(droite) - partQuota(gauche)
      || droite.jetons_minute - gauche.jetons_minute
      || gauche.modele.localeCompare(droite.modele);
  });
  return suivis;
}

/* Carte de tête : le modèle le plus sollicité de la dernière minute, celui
   qui décide si la session va au mur. */
function afficherQuota(fenetres, modeles) {
  const entete = document.getElementById("entete-quota");

  /* Avant le tri : une minute sans appel est un point à zéro, pas un trou dans
     la courbe. La courbe n'est redessinée que sur un point neuf, sans quoi le
     relevé de chaque seconde efface l'infobulle sous le curseur. */
  if (releverQuota(fenetres, Date.now())) {
    afficherCourbeQuota(PLAFOND);
  }

  const suivis = suivisParPartDuQuota(fenetres, modeles);

  /* Plus aucune ligne de modèle : le pli "minute" de la carte compte les porte
     toutes. Restent la courbe, le compte à rebours et le verdict, qui disent ce
     qui va se passer. */
  const tete = suivis[0];
  const actif = tete && tete.jetons_minute > 0;
  ecrire(document.getElementById("liberation"), "innerHTML", actif ? ligneLiberation(tete) : "");

  /* L'en-tête décrit la carte, pas un modèle : la courbe couvre trente minutes
     et ses points changent de modèle. Le verdict et la légende les nomment. */
  ecrire(entete, "innerHTML", "<b>quota</b>: fenêtre d'une minute");
  ecrireVerdictQuota(tete, actif);
}

function ecrireVerdictQuota(tete, actif) {
  const verdict = document.getElementById("verdict");
  if (!tete) {
    ecrire(verdict, "textContent", phrase("Aucun modèle appelé " + libelleDepuis));
    return;
  }

  /* Le repos se dit dans le verdict, pas par une ligne qui disparaît. */
  if (!actif) {
    ecrire(verdict, "textContent",
      "Quota reconstitué : aucun appel dans la dernière minute.");
    return;
  }

  ecrire(verdict, "innerHTML", verdictQuota(tete));
}
