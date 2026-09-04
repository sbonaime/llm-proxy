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

/* Les quatre tables du relevé avec leur sigle, dans l'ordre d'affichage. */
function listesPlafonds(plafonds) {
  return [
    ["RPM", plafonds.rpm],
    ["TPM", plafonds.tpm_modeles],
    ["RPD", plafonds.rpd],
    ["TPD", plafonds.tpd],
  ];
}

/* Les modèles du relevé, dans l'ordre alphabétique : chacun donne une ligne. */
function modelesPlafonnes(plafonds) {
  const noms = new Set();
  listesPlafonds(plafonds).forEach(function (entree) {
    entree[1].forEach(function (plafond) { noms.add(plafond.modele); });
  });
  return Array.from(noms).sort();
}

/* Les quatre plafonds d'un modèle. "illimité" quand le compte n'en déclare
   pas : c'est une réponse, pas un trou. Un modèle jamais appelé n'a de ligne
   nulle part ailleurs, c'est ici que son quota se lit. */
function suffixePlafonds(plafonds, modele) {
  return listesPlafonds(plafonds).map(function (entree) {
    const pose = plafondDuModele(entree[1], modele);
    return entree[0] + " " + (pose ? nombre(pose.valeur) : "illimité");
  }).join(" · ");
}

/* La provenance d'un modèle : celle du relevé, sauf quand un refus a corrigé
   l'une de ses grandeurs. */
function provenanceDuModele(plafonds, modele) {
  const cite = listesPlafonds(plafonds)
    .map(function (entree) { return plafondDuModele(entree[1], modele); })
    .find(function (pose) { return pose && pose.source !== "relevé sur le compte"; });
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
function alertesCompte(plafonds) {
  /* La clé refusée passe avant tout le reste : sans elle, un compte vide se
     lit comme un proxy qui vient de démarrer. */
  if (plafonds.cle_refusee) {
    const refus = plafonds.cle_refusee;
    return ligne("err", "🔑", "clé Albert refusée", "HTTP " + refus.code,
                 "depuis " + duree(refus.depuis_secs, true)
                 + ", aucun modèle ni plafond ne sera relevé",
                 "Vérifier ALBERT_API_KEY dans le fichier .env");
  }

  if (plafonds.compte_aligne) {
    return "";
  }
  if (plafonds.tpm === null) {
    return ligne("warn", "📉", "plafond TPM", "inconnu", "aucun contrôle appliqué");
  }
  return ligne("ok", "📉", "plafond TPM commun", nombre(plafonds.tpm.valeur),
               "TPM, " + provenance(plafonds.tpm));
}

/* Le pli des plafonds : une ligne par modèle et non par grandeur, il répétait
   chaque modèle jusqu'à trois fois. Pas de segments, ce sont des constantes. */
function pliPlafonds(plafonds) {
  if (plafonds.cle_refusee) {
    return "";
  }
  const modeles = modelesPlafonnes(plafonds);
  if (modeles.length === 0) {
    return "";
  }

  const lignes = modeles.map(function (modele) {
    return ligne("ok", "🎚", modele, "", suffixePlafonds(plafonds, modele),
                 "Plafonds du compte, " + provenanceDuModele(plafonds, modele));
  }).join("");

  return pli("plafonds", resumePlafonds(plafonds, modeles), lignes);
}

/* Part d'un plafond occupée, -1 quand il n'y en a pas : les modèles sans limite
   se trient à part au lieu de se mêler à ceux qui approchent la leur. */
function part(consomme, quota) {
  return quota ? Math.round((consomme / quota) * 100) : -1;
}

/* Ce que la ligne dit d'une limite : la part occupée, ou pourquoi il n'y en a
   pas. Rattaché sans quota se dit "illimité", non rattaché "inconnu" : les deux
   se ressemblaient et n'appellent pas la même correction. */
function partDuJour(occupee, aligne, grandeur) {
  if (occupee < 0) {
    return grandeur + (aligne ? " illimité" : " inconnu");
  }
  return grandeur + ' <span class="saturation ' + chaleur(occupee) + '">'
    + occupee + " %</span>";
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

/* Des rangées étiquetées, une par limite. `limites` donne le sigle, ce qui est
   consommé et le plafond, nul quand le compte n'en déclare pas. */
function rangeesLimites(limites, aligne) {
  return limites.map(function (limite) {
    const rangee = segmentsDuJour(limite[1], limite[2], aligne, limite[0]);
    if (!rangee) {
      return "";
    }
    return '<span class="limite"><span class="grandeur">' + limite[0]
      + "</span>" + rangee + "</span>";
  }).join("");
}

/* La ligne de la minute : ce que le modèle occupe de ses deux plafonds à la
   minute, sur la fenêtre du régulateur. */
function ligneMinute(fenetre, plafonds, aligne) {
  const tpm = plafondDuModele(plafonds.tpm_modeles, fenetre.modele);
  const rpm = plafondDuModele(plafonds.rpm, fenetre.modele);
  const occupee = part(fenetre.jetons_minute, tpm && tpm.valeur);
  const [niveau] = occupee < 0 ? ["info"] : paliersQuota(occupee);

  return ligne(niveau, "⏱", fenetre.modele,
               occupee < 0 ? ""
                 : '<span class="saturation ' + chaleur(occupee) + '">'
                   + occupee + " %</span>",
               nombre(fenetre.jetons_minute) + " jetons · "
                 + nombre(fenetre.requetes_minute) + " appel(s)",
               "Fenêtre glissante de 60 s")
    + rangeesLimites([
      ["TPM", fenetre.jetons_minute, tpm ? tpm.valeur : null],
      ["RPM", fenetre.requetes_minute, rpm ? rpm.valeur : null],
    ], aligne);
}

/* La ligne du jour d'un modèle. Le modèle en clé : c'est lui le sujet, "du
   jour" se répétait autant de fois qu'il y a de modèles. */
function ligneJournee(conso, releve, aligne) {
  const partRpd = part(conso.requetes, conso.rpd);
  const partTpd = part(conso.jetons, conso.tpd);
  const jetons = nombre(conso.jetons)
    + (conso.tpd ? " / " + nombre(conso.tpd) : "") + " jetons";
  /* Sans relevé, le compte ne porte que ce qui est passé par ce proxy. */
  const source = releve === null ? ", compté ici seulement" : "";
  /* Les mêmes paliers que la carte quota, mais l'icône reste : elle distingue
     la ligne du jour de celle de la minute. */
  const [niveau] = paliersQuota(Math.max(partRpd, partTpd));

  const details = [
    "requêtes, " + partDuJour(partRpd, aligne, "RPD"),
    jetons + ", " + partDuJour(partTpd, aligne, "TPD") + source,
  ];

  return ligne(niveau, "🗓", conso.modele,
               nombre(conso.requetes) + (conso.rpd ? " / " + nombre(conso.rpd) : ""),
               details.join(", "),
               "RPD et TPD : quotas du jour relevés sur le compte, reset UTC à minuit")
    + rangeesLimites([
      ["RPD", conso.requetes, conso.rpd],
      ["TPD", conso.jetons, conso.tpd],
    ], aligne);
}

/* Les modèles appelés depuis le démarrage, avec leur fenêtre de la minute. Un
   modèle entre dans la carte au premier appel et n'en sort plus : sa ligne
   redescend à zéro plutôt que de disparaître. */
function fenetresSuivies(fenetres, modeles) {
  const noms = new Set(fenetres.map(function (f) { return f.modele; }));
  modeles.forEach(function (modele) { noms.add(modele.modele); });

  return Array.from(noms).map(function (nom) {
    return fenetreDe(fenetres, nom);
  });
}

/* Le résumé d'un pli : combien de modèles et lequel est le plus chargé. */
function resumeCharge(titre, lignes, occupation, grandeur) {
  if (lignes.length === 0) {
    return titre + " : aucun modèle";
  }
  const tete = occupation(lignes[0]);
  const detail = tete < 0 ? "" : ", " + texte(lignes[0].modele) + " à "
    + tete + " % du " + grandeur;
  return titre + " : " + lignes.length + " modèle(s)" + detail;
}

/* Un pli de la carte, avec sa clé pour que son état survive au rendu suivant. */
function pli(cle, resume, contenu) {
  return '<details data-cle="' + cle + '"><summary>' + resume + "</summary>"
    + contenu + "</details>";
}

function afficherCompte(etat) {
  const sluicer = etat.sluicer;
  const plafonds = sluicer.plafonds;
  const aligne = plafonds.compte_aligne;

  /* Part du TPM et part du RPD : elles trient les deux plis et nourrissent
     leurs résumés. */
  const partMinute = function (fenetre) {
    const tpm = plafondDuModele(plafonds.tpm_modeles, fenetre.modele);
    return part(fenetre.jetons_minute, tpm && tpm.valeur);
  };
  const partJour = function (conso) { return part(conso.requetes, conso.rpd); };

  /* La minute : tout modèle appelé depuis le démarrage, le plus chargé en
     tête. */
  const minutes = fenetresSuivies(sluicer.fenetres || [], etat.modeles || []);
  minutes.sort(function (a, b) {
    return partMinute(b) - partMinute(a) || a.modele.localeCompare(b.modele);
  });

  /* Le jour : tout modèle qui a consommé depuis minuit UTC, celui qui menace
     son quota en tête. */
  const consommes = sluicer.journee.filter(function (conso) {
    return conso.requetes > 0 || conso.jetons > 0;
  });
  consommes.sort(function (a, b) { return partJour(b) - partJour(a); });

  const html =
    alertesCompte(plafonds)
    + pli("minute",
          resumeCharge("minute", minutes, partMinute, "TPM"),
          minutes.map(function (fenetre) {
            return ligneMinute(fenetre, plafonds, aligne);
          }).join(""))
    + pli("jour",
          resumeCharge("jour", consommes, partJour, "RPD"),
          consommes.map(function (conso) {
            return ligneJournee(conso, sluicer.journee_relevee_il_y_a_secs, aligne);
          }).join(""))
    + pliPlafonds(plafonds);

  /* Le relevé réécrit la carte toutes les cinq secondes : le pli doit survivre.
     Au premier rendu, la carte est vide et personne n'a encore choisi : seule
     la minute s'ouvre, c'est ce qui bouge. */
  const cible = document.getElementById("compte");
  const premier = cible.innerHTML === "";
  rendreEnGardantLesPlis(cible, html);
  if (premier) {
    cible.querySelectorAll("details").forEach(function (pli) {
      pli.open = pli.dataset.cle === "minute";
    });
  }
}
