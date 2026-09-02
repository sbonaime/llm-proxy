/* Carte du quota par minute : ce qui reste avant le prochain 429. */

/* Le palier d'alerte d'une part de plafond, et l'étiquette qui l'accompagne. */
function paliersQuota(part) {
  if (part >= 85) {
    return ["err", "ERROR"];
  }
  if (part >= 60) {
    return ["warn", "WARN"];
  }
  return ["info", "INFO"];
}

/*
La carte garde sa structure au repos : réduite à une phrase, elle donnait
l'impression d'une page cassée alors que le silence est l'état normal entre
deux sessions.
*/
function afficherQuotaAuRepos(entete, corps, verdict) {
  entete.innerHTML = "<b>quota</b>: fenêtre glissante de 60 s";
  corps.innerHTML =
    ligne("info", "INFO", "jetons d'entrée consommés", "0", "aucun appel")
    + (PLAFOND
        ? ligne("info", "INFO", "jetons d'entrée disponibles", nombre(PLAFOND),
                "plafond du compte")
        : "");
  verdict.textContent = "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
}

/* La part du plafond qu'un modèle occupe, 0 quand son plafond est inconnu. */
function partQuota(modele) {
  const plafond = plafondDe(modele.modele);
  if (!plafond) {
    return 0;
  }
  return Math.round((modele.jetons_entree_minute / plafond) * 100);
}

/* La ligne d'un modèle actif, et sa barre de saturation. */
function ligneQuota(modele) {
  /* Son plafond, pas le repli commun : les deux diffèrent d'un facteur deux
     sur deepseek-v4-flash. */
  const plafond = plafondDe(modele.modele);

  /* Sans plafond connu, la ligne se limite à ce qui est mesuré. */
  if (!plafond) {
    return ligne("info", "INFO", modele.modele,
                 nombre(modele.jetons_entree_minute) + " jetons",
                 nombre(modele.requetes_minute) + " appel(s)", modele.modele);
  }

  const part = partQuota(modele);
  const marge = Math.max(0, plafond - modele.jetons_entree_minute);
  const taille = modele.requetes_minute > 0
    ? Math.round(modele.jetons_entree_minute / modele.requetes_minute)
    : 0;
  const [niveau, etiquette] = paliersQuota(part);

  /* La projection en appels restants n'a d'intérêt qu'une fois la marge
     entamée : plus bas, elle allonge la ligne pour rien. */
  const details = [nombre(modele.jetons_entree_minute) + " jetons",
                   nombre(modele.requetes_minute) + " appel(s)"];
  if (part >= 60 && taille > 0) {
    details.push("reste " + nombre(marge) + " jetons ≈ "
                 + Math.floor(marge / taille) + " appel(s)");
  } else {
    details.push("reste " + nombre(marge) + " jetons");
  }

  return ligne(niveau, etiquette, modele.modele,
               '<span class="saturation ' + chaleur(part) + '">' + part + " %</span>",
               details.join(" · "), modele.modele)
    + '<span class="barre"><span class="' + chaleur(part)
      + '" style="width:' + Math.min(100, part) + '%"></span></span>';
}

/* Verdict porté par le modèle le plus chargé, celui qui touchera le quota en
   premier. */
function verdictQuota(plusCharge) {
  const plafond = plafondDe(plusCharge.modele);
  if (!plafond) {
    return "Aucun plafond connu : TPM_LIMITES=auto le relève sur le compte Albert.";
  }

  const part = Math.round((plusCharge.jetons_entree_minute / plafond) * 100);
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
function afficherQuota(modeles) {
  const entete = document.getElementById("entete-quota");
  const corps = document.getElementById("quota");
  const verdict = document.getElementById("verdict");

  /* Avant le tri et avant tout retour anticipé : une minute sans appel est un
     point à zéro, pas un trou dans la courbe. */
  releverQuota(modeles, Date.now());
  afficherCourbeQuota(PLAFOND);

  const actifs = modeles.filter(function (modele) {
    return modele.jetons_entree_minute > 0;
  });
  if (actifs.length === 0) {
    afficherQuotaAuRepos(entete, corps, verdict);
    return;
  }

  /* Une ligne par modèle actif : le quota d'Albert se compte par modèle, et
     n'en montrer qu'un masquait le second quand deux tournaient ensemble.
     Le tri porte sur la part du plafond, pas sur les jetons : c'est le plus
     près de sa limite qui la touchera en premier, pas le plus bavard. */
  actifs.sort(function (gauche, droite) {
    return partQuota(droite) - partQuota(gauche);
  });

  entete.innerHTML = "<b>quota</b>"
    + (actifs.length === 1 ? "{" + texte(actifs[0].modele) + "}" : "")
    + ": fenêtre glissante de 60 s, jetons d'entrée";

  corps.innerHTML = actifs.map(ligneQuota).join("");
  verdict.innerHTML = verdictQuota(actifs[0]);
}
