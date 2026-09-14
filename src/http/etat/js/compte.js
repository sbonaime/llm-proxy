/* Ce que le compte Albert autorise et ce qu'on en a consommé aujourd'hui.
   Séparée du régulateur : ces lignes grandissent avec le nombre de modèles, là
   où les siennes sont fixes. */

/* Ce qui passe avant les plis : la clé refusée, puis le plafond TPM commun
   quand les plafonds ne sont pas rattachés à leurs modèles. */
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

/* Part d'un plafond occupée, -1 quand il n'y en a pas : les modèles sans limite
   se trient à part au lieu de se mêler à ceux qui approchent la leur. */
function part(consomme, quota) {
  return quota ? Math.round((consomme / quota) * 100) : -1;
}

/* La charge d'une ligne : la plus occupée de ses deux limites. Le niveau, le
   tri et le pourcentage affiché la partagent, sinon un modèle à 48 sur 50 RPM
   passait pour tranquille parce que ses jetons, eux, étaient bas. */
function partMinute(fenetre, plafonds) {
  return Math.max(
    part(fenetre.jetons_minute, tpmDuModele(plafonds, fenetre.modele)),
    part(fenetre.requetes_minute, valeurDuModele(plafonds.rpm, fenetre.modele)));
}

function partJour(conso) {
  return Math.max(part(conso.requetes, conso.rpd), part(conso.jetons, conso.tpd));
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
function segmentsDuJour(consomme, quota, aligne, grandeur, liberes, infobulle) {
  if (quota) {
    return segments(consomme, quota, liberes, infobulle);
  }
  return aligne ? segmentsLibres(grandeur) : "";
}

/* Des rangées étiquetées, une par limite. `limites` donne le sigle, ce qui est
   consommé et le plafond, nul quand le compte n'en déclare pas. Le bout de la
   rangée porte le plafond : le remplissage dit déjà la part occupée. */
function rangeesLimites(limites, aligne) {
  return limites.map(function (limite) {
    const rangee = segmentsDuJour(limite[1], limite[2], aligne, limite[0], limite[3], limite[4]);
    if (!rangee) {
      return "";
    }
    return '<span class="limite"><span class="grandeur">' + limite[0]
      + "</span>" + rangee + '<span class="valeur">'
      + (limite[2] ? nombreCourt(limite[2]) : "illimité") + "</span></span>";
  }).join("");
}

/* La ligne de la minute : ce que le modèle occupe de ses deux plafonds à la
   minute, sur la fenêtre du régulateur. */
function ligneMinute(fenetre, plafonds, aligne) {
  const tpm = tpmDuModele(plafonds, fenetre.modele);
  const rpm = valeurDuModele(plafonds.rpm, fenetre.modele);
  const occupee = partMinute(fenetre, plafonds);
  const [niveau] = occupee < 0 ? ["info"] : paliersQuota(occupee);

  /* La fenêtre ne descend que par blocs : la rangée TPM marque ce qui sort au
     prochain relâchement. */
  const sortie = fenetre.jetons_liberes > 0 && fenetre.liberation_secs != null;
  const liberes = sortie ? fenetre.jetons_liberes : 0;
  const infobulle = sortie
    ? nombre(liberes) + " jetons sortent dans " + duree(fenetre.liberation_secs, true)
    : "";

  /* Aucun pourcentage : les deux barres le disent. Le niveau, lui, suit la
     plus chargée des deux limites, c'est ce qui attire l'oeil sur le modèle
     en danger. */
  return ligne(niveau, "⏱", fenetre.modele, "",
               nombre(fenetre.jetons_minute) + " jetons · "
                 + nombre(fenetre.requetes_minute) + " appel(s)",
               "Fenêtre glissante de 60 s")
    + rangeesLimites([
      ["TPM", fenetre.jetons_minute, tpm, liberes, infobulle],
      ["RPM", fenetre.requetes_minute, rpm],
    ], aligne);
}

/* La ligne du jour d'un modèle. Le modèle en clé : c'est lui le sujet, "du
   jour" se répétait autant de fois qu'il y a de modèles. */
function ligneJournee(conso, releve, aligne) {
  const parRequetes = part(conso.requetes, conso.rpd);
  const parJetons = part(conso.jetons, conso.tpd);
  const jetons = nombre(conso.jetons)
    + (conso.tpd ? " / " + nombre(conso.tpd) : "") + " jetons";
  /* Sans relevé, le compte ne porte que ce qui est passé par ce proxy. */
  const source = releve === null ? ", compté ici seulement" : "";
  /* Les mêmes paliers que la carte quota, mais l'icône reste : elle distingue
     la ligne du jour de celle de la minute. */
  const [niveau] = paliersQuota(partJour(conso));

  const details = [
    "requêtes, " + partDuJour(parRequetes, aligne, "RPD"),
    jetons + ", " + partDuJour(parJetons, aligne, "TPD") + source,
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
   modèle entre au premier appel et sa ligne redescend à zéro ; c'est
   `fenetresActives` qui décide quand elle s'en va. */
function fenetresSuivies(fenetres, modeles) {
  const noms = new Set(fenetres.map(function (fenetre) {
    return fenetre.modele;
  }));
  modeles.forEach(function (modele) {
    noms.add(modele.modele);
  });

  return Array.from(noms).map(function (nom) {
    return fenetreDe(fenetres, nom);
  });
}

/* Un modèle quitte la carte après ce temps sans rien consommer : sa ligne à
   zéro n'apprend plus rien. */
const OUBLI_MODELE_MS = 5 * 60 * 1000;

/* Dernier instant où chaque modèle a consommé quelque chose. En mémoire et non
   en localStorage : au rechargement, la carte repart comme au lancement, avec
   les seuls modèles qui travaillent. */
const derniereActivite = new Map();

/* Les modèles assez récents pour garder leur ligne. */
function fenetresActives(fenetres, maintenant) {
  return fenetres.filter(function (fenetre) {
    if (fenetre.jetons_minute > 0 || fenetre.requetes_minute > 0) {
      derniereActivite.set(fenetre.modele, maintenant);
      return true;
    }
    const vue = derniereActivite.get(fenetre.modele);
    return vue !== undefined && maintenant - vue < OUBLI_MODELE_MS;
  });
}

/* Le résumé d'un pli : combien de modèles, rien de plus. Le plus chargé est la
   première ligne juste en dessous, le nommer ici le répétait. */
function resumeCharge(titre, lignes) {
  if (lignes.length === 0) {
    return titre + " : aucun modèle";
  }
  return titre + " : " + lignes.length + " modèle(s)";
}

/* La minute : tout modèle qui a travaillé récemment, le plus chargé en
   tête. Les jetons départagent avant le nom, deux parts arrondies pareil
   pouvant couvrir une fenêtre vide et une fenêtre chargée. */
function minutesTriees(etat, plafonds) {
  const minutes = fenetresActives(
    fenetresSuivies(etat.sluicer.fenetres || [], etat.modeles || []), Date.now());
  minutes.sort(function (premiere, seconde) {
    return partMinute(seconde, plafonds) - partMinute(premiere, plafonds)
      || seconde.jetons_minute - premiere.jetons_minute
      || premiere.modele.localeCompare(seconde.modele);
  });
  return minutes;
}

/* Le jour : tout modèle qui a consommé depuis minuit UTC, celui qui menace
   son quota en tête. */
function consommationsTriees(journee) {
  const consommes = journee.filter(function (conso) {
    return conso.requetes > 0 || conso.jetons > 0;
  });
  consommes.sort(function (premier, second) {
    return partJour(second) - partJour(premier);
  });
  return consommes;
}

/* Les alertes, puis les trois plis : la minute, le jour, les plafonds. */
function contenuCompte(etat) {
  const sluicer = etat.sluicer;
  const plafonds = sluicer.plafonds;
  const aligne = plafonds.compte_aligne;
  const minutes = minutesTriees(etat, plafonds);
  const consommes = consommationsTriees(sluicer.journee);

  return alertesCompte(plafonds)
    + pli("minute",
          resumeCharge("minute", minutes),
          minutes.map(function (fenetre) {
            return ligneMinute(fenetre, plafonds, aligne);
          }).join(""))
    + pli("jour",
          resumeCharge("jour", consommes),
          consommes.map(function (conso) {
            return ligneJournee(conso, sluicer.journee_relevee_il_y_a_secs, aligne);
          }).join(""))
    + pliPlafonds(plafonds);
}

function afficherCompte(etat) {
  const html = contenuCompte(etat);

  /* Le relevé réécrit la carte dès qu'elle change : le pli doit survivre.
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
