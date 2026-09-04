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

/* La ligne d'un modèle actif et sa barre de saturation. */
function ligneQuota(modele) {
  /* Son plafond, pas le repli commun : les deux diffèrent d'un facteur deux
     sur deepseek-v4-flash. */
  const plafond = plafondDe(modele.modele);

  /* Sans plafond connu, la ligne se limite à ce qui est mesuré. */
  if (!plafond) {
    return ligne("info", "INFO", modele.modele,
                 nombre(modele.jetons_minute) + " jetons",
                 nombre(modele.requetes_minute) + " appel(s)", modele.modele);
  }

  const part = partQuota(modele);
  const marge = Math.max(0, plafond - modele.jetons_minute);
  const taille = modele.requetes_minute > 0
    ? Math.round(modele.jetons_minute / modele.requetes_minute)
    : 0;
  const [niveau, etiquette] = paliersQuota(part);

  /* La projection en appels restants est ce que cette carte a en propre : le
     pli "minute" du compte donne déjà la part et les rangées. */
  const details = [nombre(modele.jetons_minute) + " jetons",
                   nombre(modele.requetes_minute) + " appel(s)"];
  if (taille > 0) {
    details.push("reste " + nombre(marge) + " jetons ≈ "
                 + Math.floor(marge / taille) + " appel(s)");
  } else {
    details.push("reste " + nombre(marge) + " jetons");
  }

  return ligne(niveau, etiquette, modele.modele,
               '<span class="saturation ' + chaleur(part) + '">' + part + " %</span>",
               details.join(" · "), modele.modele)
    + segments(modele.jetons_minute, plafond);
}

/* Verdict porté par le modèle le plus chargé, celui qui touchera le quota en
   premier. */
function verdictQuota(plusCharge) {
  const plafond = plafondDe(plusCharge.modele);
  if (!plafond) {
    return "Aucun plafond connu : le compte n'en déclare pas encore.";
  }

  const part = Math.round((plusCharge.jetons_minute / plafond) * 100);
  if (part >= 85) {
    return '<span class="niv err">🛑'
      + "</span> La prochaine requête de taille comparable franchit le quota : Albert répondra 429.";
  }
  if (part >= 60) {
    return '<span class="niv warn">⚠️'
      + "</span> Au rythme actuel, la marge se referme avant la fin de la minute.";
  }
  return "Plafond de " + plusCharge.modele + " relevé sur le compte Albert : "
    + nombre(plafond) + " jetons par minute.";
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

  /* Une seule ligne, celle du modèle le plus chargé : les autres se lisent
     dans le pli "minute" de la carte compte. Ici c'est la projection en appels
     restants qui compte. */
  const tete = suivis[0];
  if (!tete) {
    entete.innerHTML = "<b>quota</b>: fenêtre glissante de 60 s, jetons d'entrée";
    corps.innerHTML = vide("Aucun modèle appelé depuis le démarrage.");
    verdict.textContent = "";
    return;
  }

  entete.innerHTML = "<b>quota</b>{" + texte(tete.modele)
    + "}: fenêtre glissante de 60 s, jetons d'entrée";
  corps.innerHTML = ligneQuota(tete);

  /* Le repos se dit dans le verdict, pas par une ligne qui disparaît. */
  if (tete.jetons_minute === 0) {
    verdict.textContent =
      "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
    return;
  }
  verdict.innerHTML = verdictQuota(tete);
}
