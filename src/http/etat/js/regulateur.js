/* Ce que le portillon fait à l'instant. Carte toujours visible, contrairement
   aux autres : c'est celle qui répond à "l'outil sert-il à quelque chose"
   et une carte absente se lit comme un non. */
const ICONE_ATTENTE = { portillon: "⏳", reprise: "🔁", panne: "🔌", spreader: "🪣" };

/*
Clés courtes : dans une colonne de trois cartes, un libellé de plus de vingt
caractères se coupe. Le portillon porte la fenêtre qui l'a bloqué ; "panne"
dit qu'Albert est tombé, pas qu'on attend un quota.
*/
const LIBELLE_ATTENTE = { portillon: "requête en attente", spreader: "réponse différée", reprise: "reprise en cours", panne: "Albert injoignable" };

/* Le pluriel des lignes regroupées. "Albert injoignable" n'en a pas. */
const LIBELLE_ATTENTE_N = { portillon: "requêtes en attente", spreader: "réponses différées", reprise: "reprises" };

/* Les deux bornes du décompte d'un groupe d'attentes. Bornes confondues, une
   seule valeur : c'est le signe que les requêtes repartiront toutes ensemble. */
function fourchette(min, max) {
  return min === max
    ? duree(max, true)
    : duree(min, true) + " - " + duree(max, true);
}

/*
Regroupe les attentes par nature, modèle et cause. Une rafale de soixante-dix
requêtes faisait vingt-quatre lignes identiques ; la cause entre dans la clé,
deux requêtes du même modèle pouvant attendre l'une le RPM, l'autre le TPM.
*/
function grouperAttentes(attentes) {
  const groupes = new Map();
  attentes.forEach(function (attente) {
    const cle = attente.nature + " " + attente.modele + " " + (attente.cause || "");
    const groupe = groupes.get(cle)
      || { nature: attente.nature, modele: attente.modele, cause: attente.cause || "",
           n: 0, min: attente.reste_secs, max: attente.reste_secs };
    groupe.n += 1;
    groupe.min = Math.min(groupe.min, attente.reste_secs);
    groupe.max = Math.max(groupe.max, attente.reste_secs);
    groupes.set(cle, groupe);
  });
  return Array.from(groupes.values());
}

/*
La ligne d'un groupe d'attentes. Le décompte seul : ce que le lecteur attend,
c'est de savoir quand la requête repart, pas depuis quand elle patiente.
*/
function ligneAttente(groupe) {
  const seul = groupe.n === 1;

  const pluriel = LIBELLE_ATTENTE_N[groupe.nature];
  const cle = !seul && pluriel
    ? groupe.n + " " + pluriel
    : (LIBELLE_ATTENTE[groupe.nature] || LIBELLE_ATTENTE.portillon);
  const compte = !seul && !pluriel ? groupe.n + " reprises, " : "";

  /* La cause avant le modèle : coupé par la fin, le complément perd le modèle,
     pas ce qui freine. "plafond RPM" pour le portillon ; "lissage" ou
     "fenêtre RPM (ou TPM) pleine" pour la réponse, qui ne sont pas des plafonds. */
  const prefixe = groupe.nature === "spreader" ? "" : "plafond ";
  const cause = groupe.cause ? prefixe + texte(groupe.cause) + ", " : "";
  /* Requêtes et réponses ont leur décompte sur la ligne de régulation. */
  const decompte = NATURES_DECOMPTE.includes(groupe.nature) ? "" : fourchette(groupe.min, groupe.max);
  return ligne("warn", ICONE_ATTENTE[groupe.nature] || "⏳", cle, decompte,
               compte + cause + texte(groupe.modele), groupe.nature);
}

/* Les retenues dont la ligne de régulation porte le décompte. La panne en est
   exclue, elle seule n'a pas de fin connue ; la reprise a son cooldown. */
const NATURES_DECOMPTE = ["spreader", "portillon", "reprise"];

/* La ligne du régulateur, toujours là. Feu orange et décompte de la plus
   longue retenue quand il retient, puis ses interventions depuis le démarrage
   et les 429 tombés derrière. */
function ligneRegulation(groupes, compteurs) {
  const restes = groupes.filter(function (groupe) {
    return NATURES_DECOMPTE.includes(groupe.nature);
  }).map(function (groupe) {
    return groupe.max;
  });
  let niveau = "ok";
  let decompte = "";
  if (restes.length > 0) {
    niveau = "warn";
    decompte = duree(Math.max.apply(null, restes), true);
  }

  /* Court : le complément se coupe au-delà d'une vingtaine de caractères. */
  const interventions = compteurs.portillon + compteurs.spreader;
  let bilan = "aucune";
  if (interventions > 0) {
    const essuyes = compteurs.refus_apres_retenue;
    const refus = essuyes > 0 ? nombre(essuyes) + " refus 429" : "aucun 429";
    bilan = nombre(interventions) + " fois, " + refus;
  }
  return ligne(niveau, "🚦", "régulation", decompte, bilan,
               "Interventions : requêtes retenues et réponses différées");
}

/*
Les quatre compteurs cumulés et la part de temps passée en retenue, sous un
seul intertitre. Cette part se calcule sur `occupe_ms` et non sur `total_ms`,
qui additionne les attentes simultanées et dépasserait 100 %.
*/
function lignesCumulees(compteurs, vie) {
  const cumul = duree(Math.round(compteurs.total_ms / 1000), true) + " au total";
  /* Le détail par plafond en complément : omis quand rien n'a été retenu. */
  const parPlafond = compteurs.portillon > 0
    ? ", " + nombre(compteurs.portillon_rpm) + " RPM, "
      + nombre(compteurs.portillon_tpm) + " TPM"
    : "";
  const part = vie > 0 ? Math.round((compteurs.occupe_ms / 1000 / vie) * 100) : 0;

  return vide(libelleDepuis)
    + ligne("ok", "⏳", "requêtes retenues", nombre(compteurs.portillon),
            cumul + parPlafond, "portillon")
    + ligne("ok", "🪣", "réponses différées", nombre(compteurs.spreader), null, "spreader")
    + ligne("ok", "🔁", "reprises après refus", nombre(compteurs.reprise), null, "reprise")
    /* En dernier : c'est le compteur qui reste à zéro le plus souvent. */
    + ligne("ok", "🔌", "reprises sur panne", nombre(compteurs.panne), null, "panne")
    /* Sa propre ligne : la part couvre les quatre natures. */
    + ligne("ok", "🕰", "temps en retenue", part + " %", "du temps de fonctionnement");
}

/*
La prédiction ne se voit nulle part ailleurs : sans cette phrase, rien ne dit
qu'elle tourne ni si elle vise juste.
*/
function notePrediction(prediction) {
  if (prediction.tours_connus === 0) {
    return "Aucune conversation suivie : le coût des requêtes est estimé sur leur taille.";
  }
  const suivies = nombre(prediction.tours_connus) + " conversation(s) suivie(s), ";
  if (prediction.derniere_ecart_pct === null) {
    return suivies + "aucune prédiction encore comparée.";
  }
  const signe = prediction.derniere_ecart_pct >= 0 ? "+" : "";
  return suivies + "dernière requête : coût prédit à " + signe
    + decimale(prediction.derniere_ecart_pct, 1) + " % du coût réel.";
}

function afficherSluicer(etat) {
  const sluicer = etat.sluicer;
  let html = "";

  /* Un 502 du frontal ou une erreur réseau touche tout Albert, pas le seul
     modèle où il a été vu. En tête de la carte toujours visible : c'est la
     première chose à savoir. Seul le 502 est repris en boucle. */
  const pannePartout = etat.backend && etat.backend.panne;
  if (pannePartout) {
    const reseau = pannePartout.statut === 0;
    html += ligne("err", "🔌", "Albert injoignable",
                  duree(pannePartout.depuis_secs, true),
                  (reseau ? "sans réponse" : "statut " + pannePartout.statut) + ", "
                    + pannePartout.tentatives + " tentative(s)"
                    + (reseau ? "" : ", reprise en cours"));
  } else {
    /* Sinon, une ligne rouge par modèle en panne, au même endroit. */
    const pannes = (etat.backend && etat.backend.pannes) || [];
    html += pannes.map(function (panne) {
      return ligne("err", "🔴", texte(panne.modele) + " en panne",
                   duree(panne.depuis_secs, true),
                   "statut " + panne.statut + ", " + texte(panne.motif) + ", "
                     + panne.tentatives + " échec(s)");
    }).join("");
  }

  /* Le feu d'abord, puis ce qu'il retient. Une ligne même au repos : sans
     elle, la carte saute quand une attente arrive. */
  const groupes = grouperAttentes(sluicer.en_cours);
  html += ligneRegulation(groupes, sluicer.compteurs)
    + (groupes.length === 0
      ? ligne("ok", "✅", "aucune retenue", "", "")
      : groupes.map(ligneAttente).join(""));

  html += lignesCumulees(sluicer.compteurs, etat.fonctionnement_cumule_secs);

  ecrire(document.getElementById("sluicer"), "innerHTML", html);
  ecrire(document.getElementById("note-sluicer"), "textContent", notePrediction(sluicer.prediction));
}
