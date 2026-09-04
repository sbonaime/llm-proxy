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

/* Le plafond d'un modèle dans une liste du relevé, s'il y figure. */
function plafondDuModele(liste, modele) {
  return liste.find(function (plafond) {
    return plafond.modele === modele;
  });
}

/* Les modèles du relevé, dans l'ordre alphabétique : chacun donne une ligne. */
function modelesPlafonnes(plafonds) {
  const noms = new Set();
  [plafonds.tpm_modeles, plafonds.rpm, plafonds.rpd, plafonds.tpd]
    .forEach(function (liste) {
      liste.forEach(function (plafond) { noms.add(plafond.modele); });
    });
  return Array.from(noms).sort();
}

/* Les deux plafonds à la minute d'un modèle. "libre" quand le compte n'en
   déclare pas : c'est une réponse, pas un trou. Les quotas du jour n'entrent
   pas ici, ils sont déjà le dénominateur de la ligne du jour. */
function suffixePlafonds(plafonds, modele) {
  return ["RPM", "TPM"].map(function (grandeur, rang) {
    const liste = [plafonds.rpm, plafonds.tpm_modeles][rang];
    const pose = plafondDuModele(liste, modele);
    return grandeur + " " + (pose ? nombre(pose.valeur) : "libre");
  }).join(" · ");
}

/* La provenance d'un modèle : celle du relevé, sauf quand un refus a corrigé
   l'une de ses grandeurs. */
function provenanceDuModele(plafonds, modele) {
  const poses = [plafonds.rpm, plafonds.tpm_modeles, plafonds.rpd, plafonds.tpd]
    .map(function (liste) { return plafondDuModele(liste, modele); })
    .filter(Boolean);
  const cite = poses.find(function (pose) { return pose.source !== "relevé sur le compte"; });
  return cite ? texte(cite.source) : "relevé sur le compte";
}

/* Le résumé du pli : les plafonds ne bougent pas, seule leur fraîcheur compte
   et elle vaut pour tout le relevé. */
function resumePlafonds(plafonds, modeles) {
  const premier = plafonds.rpm[0] || plafonds.tpm_modeles[0] || plafonds.rpd[0];
  const age = premier ? ", relevé sur le compte " + anciennete(premier.depuis_secs) : "";
  return "plafonds du compte : " + modeles.length + " modèle(s)" + age;
}

/* Les plafonds sous un pli fermé : ils ne bougent pas d'un jour à l'autre, là
   où la consommation change à chaque appel. Un plafond TPM inconnu est un
   avertissement, lui reste dehors. */
function lignesPlafonds(plafonds) {
  /* La clé refusée passe avant tout le reste : sans elle, un compte vide se
     lit comme un proxy qui vient de démarrer. */
  if (plafonds.cle_refusee) {
    const refus = plafonds.cle_refusee;
    return ligne("err", "🔑", "clé Albert refusée", "HTTP " + refus.code,
                 "depuis " + duree(refus.depuis_secs, true)
                 + ", aucun modèle ni plafond ne sera relevé",
                 "Vérifier ALBERT_API_KEY dans le fichier .env");
  }

  let horsPli = "";
  if (plafonds.tpm === null && !plafonds.compte_aligne) {
    horsPli = ligne("warn", "📉", "plafond TPM", "inconnu", "aucun contrôle appliqué");
  } else if (!plafonds.compte_aligne && plafonds.tpm !== null) {
    horsPli = ligne("ok", "📉", "plafond TPM commun", nombre(plafonds.tpm.valeur),
                    "TPM, " + provenance(plafonds.tpm));
  }

  /* Une ligne par modèle et non par grandeur : le pli répétait chaque modèle
     jusqu'à trois fois. Pas de segments, ce sont des constantes. */
  const modeles = modelesPlafonnes(plafonds);
  if (modeles.length === 0) {
    return horsPli;
  }

  const lignes = modeles.map(function (modele) {
    return ligne("ok", "🎚", modele, "", suffixePlafonds(plafonds, modele),
                 "Plafonds du compte, " + provenanceDuModele(plafonds, modele));
  }).join("");

  return horsPli + '<details data-cle="plafonds"><summary>'
    + resumePlafonds(plafonds, modeles) + "</summary>" + lignes + "</details>";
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

/* La rangée d'une ligne du jour. Sans quota mais le compte rattaché, elle reste
   et s'éteint : on sait qu'il n'y a pas de limite. Quota inconnu, rien à
   montrer. */
function segmentsDuJour(consomme, quota, aligne, grandeur) {
  if (quota) {
    return segments(consomme, quota);
  }
  return aligne ? segmentsLibres(grandeur) : "";
}

/* Les limites connues d'un modèle, une rangée étiquetée chacune. La minute
   vient de la fenêtre du régulateur, le jour du relevé de consommation. */
function limitesDuModele(conso, plafonds, fenetres, aligne) {
  const fenetre = fenetreDe(fenetres, conso.modele);
  const tpm = plafondDuModele(plafonds.tpm_modeles, conso.modele);
  const rpm = plafondDuModele(plafonds.rpm, conso.modele);

  return [
    ["TPM", fenetre.jetons_minute, tpm ? tpm.valeur : null],
    ["RPM", fenetre.requetes_minute, rpm ? rpm.valeur : null],
    ["RPD", conso.requetes, conso.rpd],
    ["TPD", conso.jetons, conso.tpd],
  ].map(function (limite) {
    const rangee = segmentsDuJour(limite[1], limite[2], aligne, limite[0]);
    if (!rangee) {
      return "";
    }
    return '<span class="limite"><span class="grandeur">' + limite[0]
      + "</span>" + rangee + "</span>";
  }).join("");
}

/* La ligne du jour d'un modèle. Le modèle en clé : c'est lui le sujet, "du
   jour" se répétait autant de fois qu'il y a de modèles. */
function ligneJournee(conso, releve, aligne, plafonds, fenetres) {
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
    + limitesDuModele(conso, plafonds, fenetres, aligne);
}

/* Part du quota du jour, -1 sans quota : les modèles sans limite passent en
   dernier plutôt que de se mêler à ceux qui approchent la leur. */
function partRpd(conso) {
  return conso.rpd ? conso.requetes / conso.rpd : -1;
}

/* Les modèles du compte qui n'ont rien envoyé aujourd'hui, sous la forme d'une
   ligne du jour à zéro. Leur quota se lit là, comme celui des autres. */
function journeeSansAppel(plafonds, consommes) {
  const actifs = new Set(consommes.map(function (conso) { return conso.modele; }));

  return modelesPlafonnes(plafonds)
    .filter(function (modele) { return !actifs.has(modele); })
    .map(function (modele) {
      const rpd = plafondDuModele(plafonds.rpd, modele);
      const tpd = plafondDuModele(plafonds.tpd, modele);
      return {
        modele: modele,
        requetes: 0,
        jetons: 0,
        rpd: rpd ? rpd.valeur : null,
        tpd: tpd ? tpd.valeur : null,
      };
    });
}

function afficherCompte(etat) {
  const sluicer = etat.sluicer;

  /* Un modèle qui n'a rien consommé n'a pas de ligne : le compteur local lui
     ouvre une entrée dès le premier appel, que le relevé ramène à zéro. */
  const consommes = sluicer.journee.filter(function (conso) {
    return conso.requetes > 0 || conso.jetons > 0;
  });

  /* Ce qui menace le compte se lit en première ligne. */
  consommes.sort(function (a, b) { return partRpd(b) - partRpd(a); });

  const rendre = function (conso) {
    return ligneJournee(conso, sluicer.journee_relevee_il_y_a_secs,
                        sluicer.plafonds.compte_aligne,
                        sluicer.plafonds, sluicer.fenetres || []);
  };

  /* Dépliées et en tête : c'est ce qui change d'un appel à l'autre. */
  let html = consommes.map(rendre).join("");

  /* Les modèles restés muets aujourd'hui gardent une ligne, mais pliée : leur
     quota se lit quand on le cherche, sans allonger la carte. */
  const muets = journeeSansAppel(sluicer.plafonds, consommes);
  if (muets.length > 0) {
    html += '<details data-cle="muets"><summary>' + muets.length
      + " modèle(s) sans appel aujourd'hui</summary>"
      + muets.map(rendre).join("") + "</details>";
  }

  html += lignesPlafonds(sluicer.plafonds);

  /* Le relevé réécrit la carte toutes les cinq secondes : le pli doit survivre. */
  rendreEnGardantLesPlis(document.getElementById("compte"), html);
}
