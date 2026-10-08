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

/* Ce que la ligne dit d'une limite : la part occupée ou pourquoi il n'y en a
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
function segmentsDuJour(consomme, quota, aligne, grandeur, marque) {
  if (quota) {
    return segments(consomme, quota, marque);
  }
  return aligne ? segmentsLibres(grandeur) : "";
}

/* Causes du spreader, ramenées au sigle du portillon ou à "lissage". */
const CAUSES_SPREADER = {
  "fenêtre TPM pleine": "TPM", "fenêtre RPM pleine": "RPM", "lissage": "lissage",
};

/* La plus ancienne attente du portillon ou du spreader sur ce modèle (sinon
   null), cause ramenée à TPM, RPM ou lissage. */
function retenueDuModele(enCours, modele) {
  const attente = (enCours || []).find(function (a) {
    return a.modele === modele
      && (a.nature === "portillon" || (a.nature === "spreader" && CAUSES_SPREADER[a.cause]));
  });
  if (!attente) {
    return null;
  }
  return {
    cause: attente.nature === "spreader" ? CAUSES_SPREADER[attente.cause] : attente.cause,
    depuis_secs: attente.depuis_secs,
    reste_secs: attente.reste_secs,
  };
}

/* Le bloc qui sortira à l'admission au bout des allumés et la part que la
   retenue a déjà éteinte. */
function marqueRetenue(retenue, consomme, plafond, sortie, infobulle) {
  if (!plafond) {
    return null;
  }
  const sortants = Math.min(segmentsAllumes(consomme, plafond),
                            Math.ceil((sortie / plafond) * 20));
  return { sortants: sortants, vides: Math.round(sortants * progressionRetenue(retenue)),
           infobulle: infobulle };
}

/* Part écoulée d'une retenue, 0 quand sa durée est nulle. */
function progressionRetenue(retenue) {
  const total = retenue.depuis_secs + retenue.reste_secs;
  return total > 0 ? retenue.depuis_secs / total : 0;
}

/* La place du tour suivant pendant un lissage. Le spreader retient
   delai * predit / budget, avec le délai figé au début de la retenue : on en
   déduit predit. Une retenue bornée par le serveur le sous-estime un peu. */
function marqueLissage(retenue, fenetre, tpm) {
  if (!tpm || !(fenetre.liberation_secs > 0)) {
    return null;
  }
  const allumes = segmentsAllumes(fenetre.jetons_minute, tpm);
  const budget = Math.max(0, tpm - fenetre.jetons_minute);
  const total = retenue.depuis_secs + retenue.reste_secs;
  const delai = fenetre.liberation_secs + retenue.depuis_secs;
  const predit = Math.min(budget, Math.round((total * budget) / delai));
  const zone = predit > 0 ? Math.min(20 - allumes, Math.ceil((predit / tpm) * 20)) : 0;
  return {
    gagnes: Math.round(zone * progressionRetenue(retenue)),
    infobulle: "lissage : " + duree(retenue.reste_secs, true)
      + ", tour suivant estimé à " + nombre(predit) + " jetons",
  };
}

/* Valeurs dessinées au relevé précédent, par modèle : {jetons, requetes}. */
const AFFICHE = {};

/* Ce que la barre montre : à la montée, le quart de l'écart à chaque relevé,
   le réel dès qu'il reste moins d'un segment ; à la descente, le réel. */
function valeurAffichee(modele, champ, reel, plafond) {
  const entree = AFFICHE[modele] || (AFFICHE[modele] = {});
  const avant = entree[champ];
  let affiche = reel;
  if (plafond && avant != null && reel > avant) {
    const milieu = Math.round(avant + (reel - avant) / 4);
    affiche = reel - milieu < plafond / 20 ? reel : milieu;
  }
  entree[champ] = affiche;
  return affiche;
}

/* Oublie les modèles qui ne sont plus dessinés ; sans liste, oublie tout. */
function oublierAffiche(modelesVus) {
  Object.keys(AFFICHE).forEach(function (modele) {
    if (!modelesVus || !modelesVus.includes(modele)) {
      delete AFFICHE[modele];
    }
  });
}

/* Pas rond des graduations : 246 000 donne 50 000. */
function pasDuCadran(plafond) {
  const dizaine = Math.pow(10, Math.floor(Math.log10(plafond / 5)));
  const reste = plafond / 5 / dizaine;
  return dizaine * (reste < 1.5 ? 1 : reste < 3.5 ? 2 : reste < 7.5 ? 5 : 10);
}

/* Les valeurs graduées, de 0 au plafond. Un pas trop près du bout chevaucherait
   le plafond : il saute. */
function gradesDuCadran(plafond) {
  const grades = [];
  for (let valeur = 0; valeur <= plafond * 0.9; valeur += pasDuCadran(plafond)) {
    grades.push(valeur);
  }
  grades.push(plafond);
  return grades;
}

/* Point du demi-cercle à la part `p` du plafond, sur le rayon `r`. */
function pointDuCadran(p, r) {
  const angle = Math.PI * (1 - p);
  return (80 + r * Math.cos(angle)).toFixed(1) + " " + (74 - r * Math.sin(angle)).toFixed(1);
}

/* Les deux grandeurs dont on suit l'allure. */
const CADRAN_TPM = { sigle: "TPM", unite: "jetons" };
const CADRAN_RPM = { sigle: "RPM", unite: "requêtes" };

/* L'allure à afficher : l'inertie des barres à la montée, depuis zéro quand le
   modèle apparaît. */
function allureAffichee(modele, grandeur, allure, plafond) {
  const champ = "allure_" + grandeur.sigle;
  const vue = AFFICHE[modele] || (AFFICHE[modele] = {});
  if (vue[champ] == null) {
    vue[champ] = 0;
  }
  return valeurAffichee(modele, champ, allure, plafond);
}

/* Cadran d'un modèle pour une grandeur : l'aiguille suit l'allure, l'échelle va
   jusqu'au plafond. Le témoin s'allume quand la retenue porte sur elle. */
function cadranAllure(modele, grandeur, allure, tpm, retenue) {
  if (!tpm) {
    return "";
  }
  const zones = [[0, 0.6, "a"], [0.6, 0.85, "c"], [0.85, 1, "e"]].map(function (zone) {
    return '<path class="' + zone[2] + '" d="M ' + pointDuCadran(zone[0], 50)
      + " A 50 50 0 0 1 " + pointDuCadran(zone[1], 50) + '"/>';
  }).join("");

  const echelle = gradesDuCadran(tpm).map(function (valeur) {
    const p = valeur / tpm;
    const [x, y] = pointDuCadran(p, 66).split(" ");
    return '<path class="trait" d="M ' + pointDuCadran(p, 54) + " L " + pointDuCadran(p, 58)
      + '"/><text class="grade" x="' + x + '" y="' + y + '">' + nombreCourt(valeur) + "</text>";
  }).join("");

  /* Échelle en %, dans l'arc. Les deux bouts sont remontés, hors de l'aiguille. */
  const parts = [0, 25, 50, 75, 100].map(function (part) {
    const p = part / 100;
    const [x, y] = pointDuCadran(Math.min(0.94, Math.max(0.06, p)), 36).split(" ");
    return '<path class="trait" d="M ' + pointDuCadran(p, 42) + " L " + pointDuCadran(p, 46)
      + '"/><text class="part" x="' + x + '" y="' + y + '">' + part + " %</text>";
  }).join("");

  const affichee = allureAffichee(modele, grandeur, allure, tpm);
  /* Au-delà du plafond l'aiguille reste en butée, le chiffre dit le réel. */
  const angle = Number((-90 + 180 * Math.min(1, affichee / tpm)).toFixed(1));
  const temoin = retenue
    ? "régulateur actif : " + retenue.cause + ", " + duree(retenue.reste_secs, true)
    : "régulateur en veille";
  return '<svg class="cadran' + (retenue ? " regule" : "") + '" viewBox="0 0 160 104" role="img"'
    + ' aria-label="' + grandeur.sigle + " de " + texte(modele) + " : " + nombre(affichee)
    + " " + grandeur.unite + " par minute, plafond " + nombre(tpm) + ", " + temoin + '">'
    + zones + echelle + parts
    + '<line class="aiguille" data-modele="' + texte(modele) + ":" + grandeur.sigle
    + '" x1="80" y1="74" x2="80" y2="30"'
    + ' style="transform:rotate(' + angle + 'deg)"/><circle class="pivot" cx="80" cy="74" r="3"/>'
    + '<text class="mesure" x="80" y="91">' + nombreCourt(affichee) + " " + grandeur.unite
    + '/min</text><text class="temoin" x="80" y="101">' + temoin + "</text></svg>";
}

/* Un repère d'échelle, placé à sa part de la largeur. */
function repereAllure(part, libelle) {
  return '<span style="left:' + (part * 100).toFixed(1) + '%">' + libelle + "</span>";
}

/* L'échelle en part du plafond, commune aux deux barres d'un modèle. */
function echelleAllure() {
  return '<div class="reperes">' + [0, 25, 50, 75, 100].map(function (part) {
    return repereAllure(part / 100, part + " %");
  }).join("") + "</div>";
}

/* Barre continue de l'allure d'un modèle, avec un trait au total réel de la
   minute (`reel`), celui que compte Albert. Titre sous la barre avec `dessous`.
   `seuil` : seuil du lissage, en %. */
function barreAllure(modele, grandeur, allure, reel, plafond, dessous, seuil) {
  if (!plafond) {
    return "";
  }
  const trait = reel > 0
    ? '<span class="reel" data-modele="' + texte(modele) + ":" + grandeur.sigle
      + ':reel" style="left:' + Math.min(100, (reel / plafond) * 100).toFixed(1) + '%"></span>'
    : "";
  const affichee = allureAffichee(modele, grandeur, allure, plafond);
  /* Au-delà du plafond la barre reste pleine, le chiffre dit le réel. */
  const vide = (100 - Math.min(100, (affichee / plafond) * 100)).toFixed(1);
  /* Repères en valeur, retirés pour gagner une rangée ; ils se plaçaient dans
     un '<div class="reperes">' au-dessus de la piste :
  const valeurs = gradesDuCadran(plafond).map(function (valeur) {
    return repereAllure(valeur / plafond, nombreCourt(valeur));
  }).join(""); */
  const titre = '<div class="titre"><span class="grandeur">'
    + grandeur.sigle + '</span><span class="mesure">' + nombreCourt(affichee) + " / "
    + nombreCourt(plafond) + "</span></div>";
  const lissage = seuil ? "lissage au-delà de " + seuil + " %" : "";
  /* Avec un seuil, la piste gagne une zone avant lui et le repère qui la borne. */
  const piste = '<div class="piste' + (seuil ? ' lisse" style="--seuil:' + seuil + '%' : "")
    + '"><div class="niveau" data-modele="' + texte(modele) + ":"
    + grandeur.sigle + '" style="clip-path:inset(0 ' + vide + '% 0 0)"></div>'
    /* Repère du seuil, retiré pour un essai :
    + (seuil ? '<span class="seuil"></span>' : "") */
    + trait + "</div>";
  return '<div class="jauge' + (dessous ? " dessous" : "") + '" role="img" aria-label="'
    + grandeur.sigle + " de " + texte(modele)
    + " : " + nombre(affichee) + " " + grandeur.unite + " par minute, plafond " + nombre(plafond)
    + ", " + nombre(reel || 0) + " dans la minute" + (seuil ? ", " + lissage : "") + '"'
    + ' title="Barre : allure. Trait : total de la minute, celui que compte Albert.'
    + (seuil ? " Au-delà de " + seuil + " %, le régulateur étale les requêtes." : "") + '"'
    + ">" + (dessous ? piste + titre : titre + piste) + "</div>";
}

/* Le cadran des requêtes d'un modèle. Plus appelé : les deux allures sont
   passées dans les barres. Gardé avec `cadranAllure` pour y revenir. */
function cadrans(fenetre, rpm, retenue) {
  /* Ancienne paire, jetons à gauche, une retenue RPM n'allumant que le sien :
  const surRpm = retenue && retenue.cause === "RPM";
  const paire = cadranAllure(fenetre.modele, CADRAN_TPM, fenetre.allure_minute || 0, tpm,
                             surRpm ? null : retenue)
    + cadranAllure(fenetre.modele, CADRAN_RPM, fenetre.allure_requetes || 0, rpm,
                   surRpm ? retenue : null); */
  const paire = cadranAllure(fenetre.modele, CADRAN_RPM, fenetre.allure_requetes || 0, rpm,
                             retenue);
  return paire ? '<div class="cadrans">' + paire + "</div>" : "";
}

/* Des rangées étiquetées, une par limite. `limites` donne le sigle, ce qui est
   consommé et le plafond, nul quand le compte n'en déclare pas. Le bout de la
   rangée porte le plafond : le remplissage dit déjà la part occupée. */
function rangeesLimites(limites, aligne) {
  return limites.map(function (limite) {
    const rangee = segmentsDuJour(limite[1], limite[2], aligne, limite[0], limite[3]);
    if (!rangee) {
      return "";
    }
    return '<span class="limite"><span class="grandeur">' + limite[0]
      + "</span>" + rangee + '<span class="valeur">'
      + (limite[2] ? nombreCourt(limite[2]) : "illimité") + "</span></span>";
  }).join("");
}

/* La ligne de la minute : ce que le modèle occupe de ses deux plafonds à la
   minute, sur la fenêtre du régulateur. `lissage` est le seuil en pourcentage,
   0 quand il est coupé. */
function ligneMinute(fenetre, plafonds, aligne, retenue, lissage) {
  const tpm = tpmDuModele(plafonds, fenetre.modele);
  const rpm = valeurDuModele(plafonds.rpm, fenetre.modele);

  /* Anciennes barres en segments, sur le total de la minute. Pendant une
     retenue elles marquaient le bloc qui sortira ou, pour un lissage, la place
     du tour suivant. Le cadran des requêtes venait avant elles.
  const jetons = valeurAffichee(fenetre.modele, "jetons", fenetre.jetons_minute, tpm);
  const requetes = valeurAffichee(fenetre.modele, "requetes", fenetre.requetes_minute, rpm);
  const cause = retenue ? retenue.cause : "";
  let marqueTpm = null;
  if (cause === "TPM") {
    marqueTpm = marqueRetenue(retenue, jetons, tpm, fenetre.jetons_liberes || 0,
                              "retenue TPM : " + duree(retenue.reste_secs, true) + ", "
                                + nombre(fenetre.jetons_liberes || 0) + " jetons sortent");
  } else if (cause === "lissage") {
    marqueTpm = marqueLissage(retenue, fenetre, tpm);
  }
  const marqueRpm = cause === "RPM"
    ? marqueRetenue(retenue, requetes, rpm, 1,
                    "retenue RPM : " + duree(retenue.reste_secs, true) + ", 1 requête sort")
    : null;
  Dans le retour : cadrans(fenetre, rpm, retenue) puis
  rangeesLimites([["TPM", jetons, tpm, marqueTpm], ["RPM", requetes, rpm, marqueRpm]], aligne) */

  /* Un point gris devant le modèle, le feu quand le régulateur le retient.
     Sans plafond, la rangée éteinte tient la place de la barre. */
  return ligne(retenue ? "warn" : "calme", retenue ? "🚦" : "●", fenetre.modele, "",
               nombre(fenetre.jetons_minute) + " jetons · "
                 + nombre(fenetre.requetes_minute) + " requête(s)",
               "Fenêtre glissante de 60 s")
    + barreAllure(fenetre.modele, CADRAN_TPM, fenetre.allure_minute || 0,
                  fenetre.jetons_minute, tpm, false, lissage)
    + rangeesLimites(tpm ? [] : [["TPM", 0, null, null]], aligne)
    /* Une échelle pour les deux barres, entre elles. */
    + (tpm || rpm ? echelleAllure() : "")
    + barreAllure(fenetre.modele, CADRAN_RPM, fenetre.allure_requetes || 0,
                  fenetre.requetes_minute, rpm, true)
    + rangeesLimites(rpm ? [] : [["RPM", 0, null, null]], aligne);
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
  /* L'allure a sa liste : elle dure plus longtemps que la fenêtre. */
  const allures = etat.sluicer.allures || [];
  minutes.forEach(function (minute) {
    const allure = allures.find(function (a) { return a.modele === minute.modele; });
    minute.allure_minute = allure ? allure.allure_minute : 0;
    minute.allure_requetes = allure ? allure.allure_requetes : 0;
  });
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
  /* Le spreader coupé, le lissage l'est aussi. */
  const lissage = etat.config && etat.config.spreader ? etat.config.lissage : 0;
  oublierAffiche(minutes.map(function (fenetre) { return fenetre.modele; }));

  return alertesCompte(plafonds)
    + pli("minute",
          resumeCharge("minute", minutes),
          minutes.map(function (fenetre) {
            return ligneMinute(fenetre, plafonds, aligne,
                               retenueDuModele(sluicer.en_cours, fenetre.modele), lissage);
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
  ecrire(cible, "innerHTML", html);
  if (premier) {
    cible.querySelectorAll("details").forEach(function (pli) {
      pli.open = pli.dataset.cle === "minute";
    });
  }
}
