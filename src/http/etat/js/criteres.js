/* Les critères d'un modèle : les seuils que la page juge, ligne par ligne.

   Repris des conditions qu'affiche la page de statut d'Albert, mais mesurés
   sur le trafic réel et non sur une sonde : un ping de trois jetons passe
   toujours, un appel de soixante mille jetons en contexte long non. Chaque
   critère rend "ok", "ko" ou rien du tout quand la mesure manque : gris n'est
   pas vert, le proxy ne sonde pas Albert. */

/* Dix secondes : le seuil de la page de statut d'Albert elle-même
   ([RESPONSE_TIME] < 10000), gardé tel quel pour que les deux se comparent. */
const SEUIL_P95_MS = 10000;
/* Au-delà, la fenêtre va manquer et le client verra des réponses tronquées. */
const SEUIL_CONTEXTE_PCT = 90;
/* Cinq requêtes refusées sur cent : le régulateur fait son travail. Au-delà,
   c'est le quota qui mène la session, pas l'agent. */
const SEUIL_REFUS_PCT = 5;
/* Sous cette disponibilité sur 24 h, le modèle n'est pas à conseiller. */
const SEUIL_DISPO_PCT = 95;

/* Un critère : son libellé, son verdict, la mesure qui le fonde. `mesure` à
   faux rend un critère gris, sans verdict : c'est le cas d'un modèle au repos,
   dont la page ne sait rien et n'a rien à affirmer. */
function critere(libelle, mesure, satisfait, valeur) {
  if (!mesure) {
    return { libelle: libelle, etat: "", valeur: "sans mesure" };
  }
  return { libelle: libelle, etat: satisfait ? "ok" : "ko", valeur: valeur };
}

/* Part des requêtes refusées au moins une fois sur les vingt-quatre heures,
   nulle quand rien n'est passé. */
function tauxRefus(dispo) {
  const total = (dispo.aboutis_jour || 0) + (dispo.refus_jour || 0);
  if (total === 0) {
    return null;
  }
  return Math.round((dispo.refus_jour / total) * 100);
}

/* Vrai quand la fenêtre porte une mesure, `null` valant "jamais observé". */
function mesuree(valeur) {
  return valeur !== null && valeur !== undefined;
}

/* Les six critères, dans l'ordre où ils gênent une session agentique : la
   lenteur d'abord, qu'on subit à chaque tour, la panne et le quota ensuite. */
function criteresModele(modele) {
  const dispo = modele.dispo || {};
  const refus = tauxRefus(dispo);
  return [
    critere("p95 sous " + (SEUIL_P95_MS / 1000) + " s",
            mesuree(modele.latence_p95_ms),
            modele.latence_p95_ms < SEUIL_P95_MS,
            secondes(modele.latence_p95_ms)),
    critere("débit conforme à l'habitude",
            debitDuMoment(modele) !== null,
            !ralenti(modele),
            debitCompare(modele)),
    critere("débit régulier",
            mesuree(modele.debit_creux) && modele.requetes_minute >= 3,
            !creuxProfond(modele),
            "creux " + debitTexte(modele.debit_creux, "j")),
    critere("contexte sous " + SEUIL_CONTEXTE_PCT + " %",
            Boolean(modele.pic_contexte_pct),
            modele.pic_contexte_pct < SEUIL_CONTEXTE_PCT,
            modele.pic_contexte_pct + " %"),
    critere("aucune panne sur 24 h",
            mesuree(dispo.jour_pct),
            dispo.pannes_jour === 0,
            nombre(dispo.pannes_jour) + " requête(s) touchée(s)"),
    critere("refus 429 sous " + SEUIL_REFUS_PCT + " %",
            mesuree(refus),
            refus <= SEUIL_REFUS_PCT,
            refus + " % des requêtes"),
  ];
}

/* La mesure qui fonde le critère de débit, dans l'unité qui l'a produite. */
function debitCompare(modele) {
  const debit = debitDuMoment(modele);
  if (debit === null) {
    return "";
  }
  return debitTexte(debit.minute, debit.unite) + " contre " + debit.habituel;
}

/* Le verdict d'ensemble, dans le vocabulaire des niveaux de ligne : rouge
   quand la disponibilité du jour est tombée, orange quand un critère est hors
   seuil, gris quand rien n'a été mesuré. */
function verdictModele(modele) {
  const dispo = modele.dispo || {};
  if (mesuree(dispo.jour_pct) && dispo.jour_pct < SEUIL_DISPO_PCT) {
    return "err";
  }
  const criteres = criteresModele(modele);
  if (criteres.some(function (regle) { return regle.etat === "ko"; })) {
    return "warn";
  }
  if (criteres.every(function (regle) { return regle.etat === ""; })) {
    return "info";
  }
  return "ok";
}

/* Une ligne de critère. Le critère sans mesure est atténué plutôt que coloré :
   il ne dit rien, en bien comme en mal. */
function ligneCritere(regle) {
  if (regle.etat === "") {
    return '<div class="attenue">'
      + ligne("info", "·", regle.libelle, "", regle.valeur) + "</div>";
  }
  const ok = regle.etat === "ok";
  return ligne(ok ? "ok" : "warn", ok ? "✔" : "✘", regle.libelle, regle.valeur);
}

/* La disponibilité en tête du pli : les deux fenêtres qui survivent au
   redémarrage, là où les critères ne portent que sur la dernière minute. */
function ligneDisponibilite(dispo) {
  if (!mesuree(dispo.jour_pct)) {
    return '<div class="attenue">'
      + ligne("info", "·", "disponibilité", "",
              "aucune requête sur les 24 dernières heures") + "</div>";
  }
  const semaine = mesuree(dispo.semaine_pct) ? " · 7 j " + dispo.semaine_pct + " %" : "";
  return ligne(dispo.jour_pct < SEUIL_DISPO_PCT ? "err" : "ok", "📅",
               "disponibilité", "24 h " + dispo.jour_pct + " %" + semaine,
               nombre(dispo.aboutis_jour) + " requête(s) abouties");
}

/* Vingt-quatre barres, une par heure, la plus ancienne à gauche, la dernière
   étant l'heure en cours. La hauteur dit l'activité, la couleur dit la panne :
   une heure calme et une heure cassée ne se confondent pas.

   Les heures dont le proxy n'a rien enregistré restent vides et non à zéro. Le
   gris de la courbe du quota veut dire "relevé, aucun trafic" ; pour une heure
   où le proxy était arrêté, machine éteinte par exemple, ce serait faux. Le
   trou dit ce qu'on sait : rien. */
const DISPO_BARRES = 24;

/* L'heure de l'horloge locale d'un rang. Les seaux du proxy sont alignés sur
   l'heure entière, comme tous les fuseaux décalés d'un nombre entier d'heures :
   le libellé local tombe juste ici. */
function heureDuRang(rang) {
  const heure = new Date().getHours() - (DISPO_BARRES - 1 - rang);
  return (heure < 0 ? "hier " : "") + String((heure + 24) % 24).padStart(2, "0") + " h";
}

/* Une barre : vide sans relevé, au ras du sol pour une heure enregistrée sans
   appel abouti ni panne, rouge dès la première panne. */
function barreDispo(heure, rang, pic) {
  if (!heure) {
    return '<span class="vide" title="' + heureDuRang(rang)
      + " : rien d'enregistré, trafic nul ou proxy arrêté\"></span>";
  }
  const hauteur = Math.max(2, Math.round((heure.appels / pic) * 100));
  const classe = heure.pannes > 0 ? "panne" : (heure.appels === 0 ? "zero" : "");
  const detail = heure.pannes > 0
    ? ", dont " + nombre(heure.pannes) + " en panne"
    : "";
  return '<span class="' + classe + '" style="height:' + hauteur + '%" title="'
    + heureDuRang(rang) + " : " + nombre(heure.appels) + " appel(s)" + detail
    + '"></span>';
}

/* La légende : ce qu'on vient chercher en dépliant, l'heure où ça a cassé. */
function legendeDispo(heures, pic) {
  const cassees = heures.filter(function (heure) { return heure.pannes > 0; });
  if (cassees.length === 0) {
    return "24 h heure par heure · pic " + nombre(pic) + " appels en une heure";
  }
  const quand = cassees.slice(0, 3).map(function (heure) {
    return heureDuRang(heure.rang);
  });
  const reste = cassees.length - quand.length;
  return "24 h heure par heure · pannes à " + quand.join(", ")
    + (reste > 0 ? " et " + reste + " autres heures" : "");
}

/* Une barre par heure de la journée. Le tracé est masqué aux lecteurs d'écran :
   les infobulles ne leur servent à rien et la légende dit l'essentiel. */
function histogramme(heures, barre, legende, classes) {
  const parRang = {};
  heures.forEach(function (heure) { parRang[heure.rang] = heure; });
  const barres = [];
  for (let rang = 0; rang < DISPO_BARRES; rang += 1) {
    barres.push(barre(parRang[rang], rang));
  }
  return '<figure class="courbe"><div class="' + classes + '" aria-hidden="true">'
    + barres.join("") + "</div><figcaption>" + texte(legende)
    + "</figcaption></figure>";
}

function histogrammeDispo(heures) {
  if (heures.length === 0) {
    return "";
  }
  const pic = heures.reduce(function (haut, heure) {
    return Math.max(haut, heure.appels);
  }, 0) || 1;
  return histogramme(heures, function (heure, rang) {
    return barreDispo(heure, rang, pic);
  }, legendeDispo(heures, pic), "barres");
}

/* Le temps de réponse moyen d'une heure. Orange à partir du seuil du p95. */
function barreLatence(heure, rang, pic) {
  if (!heure || !mesuree(heure.latence_ms)) {
    return '<span class="vide" title="' + heureDuRang(rang) + ' : aucune mesure"></span>';
  }
  const hauteur = Math.max(2, Math.round((heure.latence_ms / pic) * 100));
  return '<span class="' + (heure.latence_ms >= SEUIL_P95_MS ? "d" : "")
    + '" style="height:' + hauteur + '%" title="' + heureDuRang(heure.rang) + " : "
    + secondes(heure.latence_ms) + " en moyenne, " + secondes(heure.latence_max_ms)
    + ' au pire"></span>';
}

/* Les mêmes vingt-quatre heures que l'histogramme du dessus, l'heure la plus
   lente donnant l'échelle. */
function histogrammeLatence(heures) {
  const mesurees = heures.filter(function (heure) { return mesuree(heure.latence_ms); });
  if (mesurees.length === 0) {
    return "";
  }
  const lente = mesurees.reduce(function (pire, heure) {
    return heure.latence_ms > pire.latence_ms ? heure : pire;
  });
  return histogramme(heures, function (heure, rang) {
    return barreLatence(heure, rang, lente.latence_ms || 1);
  }, "temps de réponse moyen · au plus " + secondes(lente.latence_ms)
    + " à " + heureDuRang(lente.rang), "barres latence");
}

/* Le ruban des derniers échanges avec Albert : une pastille chacun, le plus
   récent à droite. */
const RUBAN_PLACES = 50;
const RUBAN_CLASSE = { abouti: "", refus: "c", coupe: "d", panne: "panne" };
const RUBAN_LIBELLE = { abouti: "abouti", refus: "refus 429", coupe: "flux coupé", panne: "panne" };

/* La légende ne compte que ce qui a mal tourné. */
function legendeRuban(ruban) {
  const ecarts = ["refus", "panne", "coupe"].map(function (issue) {
    const combien = ruban.filter(function (vue) { return vue.issue === issue; }).length;
    return combien > 0 ? combien + " " + RUBAN_LIBELLE[issue] : "";
  }).filter(Boolean);
  return "échanges récents : " + ruban.length + " · "
    + (ecarts.length === 0 ? "tous aboutis" : ecarts.join(", "));
}

/* Les places libres restent vides, à gauche : la largeur ne bouge pas. */
function rubanAppels(ruban) {
  if (ruban.length === 0) {
    return "";
  }
  const pastilles = [];
  for (let place = ruban.length; place < RUBAN_PLACES; place += 1) {
    pastilles.push('<span class="vide"></span>');
  }
  ruban.forEach(function (pastille) {
    pastilles.push('<span class="' + RUBAN_CLASSE[pastille.issue] + '" title="'
      + momentIncident(pastille.unix) + " : " + RUBAN_LIBELLE[pastille.issue]
      + '"></span>');
  });
  return '<figure class="courbe"><div class="barres ruban" aria-hidden="true">'
    + pastilles.join("") + "</div><figcaption>" + texte(legendeRuban(ruban))
    + "</figcaption></figure>";
}

/* Le début d'une panne à l'horloge locale : "12 oct. 14 h 02". */
function momentIncident(debutUnix) {
  const date = new Date(debutUnix * 1000);
  return date.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })
    + " " + String(date.getHours()).padStart(2, "0")
    + " h " + String(date.getMinutes()).padStart(2, "0");
}

/* Une panne du journal. Un refus seul n'a pas de durée, un 502 ou une erreur
   réseau (statut 0) touche tout Albert. Motif et tentatives sont dans
   l'infobulle. */
function ligneIncident(incident) {
  const partout = incident.statut === 502 || incident.statut === 0;
  const cible = partout ? "tout Albert" : texte(incident.modele);
  return ligne("info", "🔌", momentIncident(incident.debut_unix),
               incident.duree_secs > 0 ? duree(incident.duree_secs, true) : "",
               cible + " · " + (incident.statut === 0 ? "réseau" : incident.statut),
               incident.motif + " · " + nombre(incident.tentatives) + " tentative(s)");
}

/* Le journal des pannes, la plus récente en tête. */
function pliIncidents(incidents) {
  if (incidents.length === 0) {
    return "";
  }
  return pli("incidents",
             "pannes vues : " + incidents.length + ", dernière le "
               + momentIncident(incidents[0].debut_unix),
             incidents.map(ligneIncident).join(""));
}

/* Le pli d'un modèle : sa disponibilité, ses deux histogrammes, son ruban,
   puis ses critères. */
function criteresDeplies(modele) {
  const dispo = modele.dispo || {};
  return ligneDisponibilite(dispo)
    + histogrammeDispo(dispo.heures || [])
    + histogrammeLatence(dispo.heures || [])
    + rubanAppels(modele.ruban || [])
    + criteresModele(modele).map(ligneCritere).join("");
}
