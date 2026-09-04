/* Ce que le compte Albert autorise et ce qu'on en a consommé aujourd'hui.
   Séparée du régulateur : ces lignes grandissent avec le nombre de modèles, là
   où les siennes sont fixes. */

/* D'où vient un plafond et depuis quand, en abrégé : le libellé complet ne
   tenait pas dans une colonne de trois cartes et se coupait sur l'ancienneté,
   qui dit pourtant si le chiffre est frais. Il reste au survol. */
const SOURCE_COURTE = {
  "relevé sur le compte": "compte",
  "cité par un refus": "refus",
  "accepté par Albert": "accepté",
  "plus bas plafond du compte": "le plus bas",
  "posé en configuration": "configuré",
};

function provenance(plafond) {
  const courte = SOURCE_COURTE[plafond.source] || plafond.source;
  return '<span title="' + texte(plafond.source) + '">'
    + texte(courte) + " " + anciennete(plafond.depuis_secs) + "</span>";
}

/* Part du quota journalier au-delà de laquelle la ligne passe en avertissement.
   Le quota épuisé ne se rattrape pas, il faut le voir venir de loin. */
const SEUIL_QUOTA_JOUR = 80;

/* Écrit le contenu d'une carte sans refermer ce qui est déplié : le relevé
   réécrit la carte entière toutes les cinq secondes. Les plis sont repérés par
   `data-cle` et non par leur position, qui suit le tri des fenêtres. */
function rendreEnGardantLesPlis(cible, html) {
  const ouverts = new Set();
  cible.querySelectorAll("details[open]").forEach(function (pli) {
    ouverts.add(pli.dataset.cle);
  });
  cible.innerHTML = html;
  cible.querySelectorAll("details").forEach(function (pli) {
    pli.open = ouverts.has(pli.dataset.cle);
  });
}

/* Combien de plafonds d'une grandeur, au singulier ou au pluriel. */
function comptePlafonds(combien, grandeur) {
  const pluriel = combien > 1 ? "plafonds" : "plafond";
  return combien + " " + pluriel + " " + grandeur;
}

/* Le résumé du pli des plafonds : ce qu'on vient y chercher sans l'ouvrir. */
function resumePlafonds(plafonds) {
  const parties = [];
  if (plafonds.compte_aligne) {
    parties.push(comptePlafonds(plafonds.tpm_modeles.length, "TPM"));
  } else if (plafonds.tpm !== null) {
    parties.push("TPM " + nombre(plafonds.tpm.valeur) + " pour tous");
  }
  if (plafonds.rpm.length > 0) {
    parties.push(comptePlafonds(plafonds.rpm.length, "RPM"));
  }
  if (plafonds.rpd.length > 0) {
    parties.push(comptePlafonds(plafonds.rpd.length, "RPD"));
  }
  if (plafonds.tpd.length > 0) {
    parties.push(comptePlafonds(plafonds.tpd.length, "TPD"));
  }
  return parties.join(" - ");
}

/* Vingt segments de 5 %, quatre par tranche de couleur. La teinte vient du rang
   du segment, pas de la consommation. */
const TRANCHES = ["a", "a", "a", "a", "b", "b", "b", "b", "c", "c",
                  "c", "c", "d", "d", "d", "d", "e", "e", "e", "e"];

/* Rangée de segments sous une ligne de plafond. Rien à rendre sans plafond
   connu. Le premier segment reste allumé, même à zéro : une rangée éteinte se
   confondrait avec un filet de séparation. */
function segments(consomme, plafond) {
  if (!plafond) {
    return "";
  }
  const part = (consomme / plafond) * 100;
  const allumes = Math.max(1, Math.min(20, Math.ceil(part / 5)));

  const rangee = TRANCHES.map(function (tranche, rang) {
    const etat = rang < allumes ? " allume" : "";
    return '<span class="' + tranche + etat + '"></span>';
  }).join("");
  return '<span class="segments">' + rangee + "</span>";
}

/* Ce qu'un modèle a consommé dans la minute écoulée, 0 s'il n'a rien envoyé. */
function fenetreDe(fenetres, modele) {
  const trouvee = (fenetres || []).find(function (fenetre) {
    return fenetre.modele === modele;
  });
  return trouvee || { jetons_minute: 0, requetes_minute: 0 };
}

/* Les quotas du jour d'une grandeur, une ligne par modèle. */
function lignesQuotaJour(quotas, grandeur, infobulle) {
  return quotas.map(function (plafond) {
    return ligne("ok", "🗓", plafond.modele, nombre(plafond.valeur),
                 grandeur + ", " + provenance(plafond), infobulle);
  }).join("");
}

/* Les plafonds sous un pli fermé : ils ne bougent pas d'un jour à l'autre, là
   où la consommation change à chaque appel. Un plafond TPM inconnu est un
   avertissement, lui reste dehors. */
function lignesPlafonds(plafonds, fenetres) {
  /* La clé refusée passe avant tout le reste : sans elle, un compte vide se
     lit comme un proxy qui vient de démarrer. */
  if (plafonds.cle_refusee) {
    const refus = plafonds.cle_refusee;
    return ligne("err", "🔑", "clé Albert refusée", "HTTP " + refus.code,
                 "depuis " + duree(refus.depuis_secs, true)
                 + ", aucun modèle ni plafond ne sera relevé",
                 "Vérifier ALBERT_API_KEY dans le fichier .env");
  }

  /* Le modèle en clé : "plafond RPM" onze fois de suite ne disait rien. */
  const lignesRpm = plafonds.rpm.map(function (plafond) {
    return ligne("ok", "🚦", plafond.modele, nombre(plafond.valeur),
                 "RPM, " + provenance(plafond), "Plafond de requêtes par minute")
      + segments(fenetreDe(fenetres, plafond.modele).requetes_minute, plafond.valeur);
  }).join("");

  if (plafonds.tpm === null && !plafonds.compte_aligne) {
    return ligne("warn", "📉", "plafond TPM", "inconnu", "aucun contrôle appliqué")
      + lignesRpm;
  }

  /* Rattachés à leur modèle, les plafonds de jetons se lisent comme ceux de
     requêtes. Le plafond commun ne paraît que si le rattachement a échoué. */
  let lignesTpm = "";
  if (plafonds.compte_aligne) {
    lignesTpm = plafonds.tpm_modeles.map(function (plafond) {
      return ligne("ok", "📉", plafond.modele, nombre(plafond.valeur),
                   "TPM, " + provenance(plafond), "Plafond de jetons par minute")
        + segments(fenetreDe(fenetres, plafond.modele).jetons_minute, plafond.valeur);
    }).join("");
  }

  let commun = "";
  if (!plafonds.compte_aligne && plafonds.tpm !== null) {
    commun = ligne("ok", "📉", "plafond TPM commun", nombre(plafonds.tpm.valeur),
                   "TPM, " + provenance(plafonds.tpm));
  }

  /* Les quotas du jour sous ceux de la minute : un modèle sans trafic
     aujourd'hui n'a pas de ligne du jour, c'est ici qu'on voit son quota. */
  const lignesRpd = lignesQuotaJour(plafonds.rpd, "RPD", "Quota de requêtes par jour");
  const lignesTpd = lignesQuotaJour(plafonds.tpd, "TPD", "Quota de jetons par jour");

  return '<details data-cle="plafonds"><summary>' + resumePlafonds(plafonds)
    + "</summary>" + commun + lignesTpm + lignesRpm + lignesRpd + lignesTpd
    + "</details>";
}

/* Part du quota du jour consommée, ou pourquoi il n'y en a pas. Rattaché sans
   quota se dit "sans", non rattaché se dit "inconnu" : les deux se
   ressemblaient et n'appellent pas la même correction. */
function partDuJour(consomme, quota, aligne, grandeur) {
  if (quota) {
    return grandeur + " " + Math.round((consomme / quota) * 100) + " %";
  }
  return aligne ? "sans " + grandeur : grandeur + " inconnu";
}

/* La ligne du jour d'un modèle. Le modèle en clé : c'est lui le sujet, "du
   jour" se répétait autant de fois qu'il y a de modèles. */
function ligneJournee(conso, releve, aligne) {
  const partRpd = conso.rpd ? Math.round((conso.requetes / conso.rpd) * 100) : 0;
  const partTpd = conso.tpd ? Math.round((conso.jetons / conso.tpd) * 100) : 0;
  const jetons = nombre(conso.jetons)
    + (conso.tpd ? " / " + nombre(conso.tpd) : "") + " jetons";
  /* Sans relevé, le compte ne porte que ce qui est passé par ce proxy. */
  const source = releve === null ? ", compté ici seulement" : "";
  const atteint = Math.max(partRpd, partTpd) >= SEUIL_QUOTA_JOUR;

  const details = [
    "requêtes, " + partDuJour(conso.requetes, conso.rpd, aligne, "RPD"),
    jetons + ", " + partDuJour(conso.jetons, conso.tpd, aligne, "TPD") + source,
  ];

  return ligne(atteint ? "warn" : "ok", "🗓", conso.modele,
               nombre(conso.requetes) + (conso.rpd ? " / " + nombre(conso.rpd) : ""),
               details.join(", "),
               "RPD et TPD : quotas du jour relevés sur le compte, reset UTC à minuit")
    + segments(conso.requetes, conso.rpd)
    + segments(conso.jetons, conso.tpd);
}

function afficherCompte(etat) {
  const sluicer = etat.sluicer;
  let html = lignesPlafonds(sluicer.plafonds, sluicer.fenetres);

  /* Un modèle qui n'a rien consommé n'a pas de ligne : le compteur local lui
     ouvre une entrée dès le premier appel, que le relevé ramène à zéro. */
  const consommes = sluicer.journee.filter(function (conso) {
    return conso.requetes > 0 || conso.jetons > 0;
  });

  /* Dépliées : c'est ce qui change d'un appel à l'autre. */
  html += consommes.map(function (conso) {
    return ligneJournee(conso, sluicer.journee_relevee_il_y_a_secs,
                        sluicer.plafonds.compte_aligne);
  }).join("");

  /* Le relevé réécrit la carte toutes les cinq secondes : le pli doit survivre. */
  rendreEnGardantLesPlis(document.getElementById("compte"), html);
}
