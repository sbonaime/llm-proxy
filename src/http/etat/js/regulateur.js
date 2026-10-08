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
           n: 0, min: attente.reste_secs, max: attente.reste_secs,
           depuis: attente.depuis_secs };
    groupe.n += 1;
    groupe.min = Math.min(groupe.min, attente.reste_secs);
    /* La barre suit la plus longue attente : c'est elle qui repart la dernière. */
    if (attente.reste_secs >= groupe.max) {
      groupe.depuis = attente.depuis_secs;
    }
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
  const decompte = NATURES_BARRE.includes(groupe.nature) ? "" : fourchette(groupe.min, groupe.max);
  return ligne("warn", ICONE_ATTENTE[groupe.nature] || "⏳", cle, decompte,
               compte + cause + texte(groupe.modele), groupe.nature);
}

/* Les retenues dont la ligne de régulation porte le décompte. La panne en est
   exclue, elle seule n'a pas de fin connue ; la reprise a son cooldown. */
const NATURES_BARRE = ["spreader", "portillon", "reprise"];

/* La ligne du régulateur, toujours là. Feu orange et décompte de la plus
   longue retenue quand il retient, puis ses interventions depuis le démarrage
   et les 429 tombés derrière. */
function ligneRegulation(groupes, compteurs) {
  const restes = groupes.filter(function (groupe) {
    return NATURES_BARRE.includes(groupe.nature) && groupe.depuis + groupe.max > 0;
  }).map(function (groupe) {
    return groupe.max;
  });
  const retient = restes.length > 0;
  const interventions = compteurs.portillon + compteurs.spreader;
  const essuyes = compteurs.refus_apres_retenue;
  /* Court : le complément se coupe au-delà d'une vingtaine de caractères. */
  const bilan = interventions === 0
    ? "aucune intervention"
    : nombre(interventions) + " fois, "
      + (essuyes > 0 ? nombre(essuyes) + " refus 429" : "aucun 429");
  return ligne(retient ? "warn" : "ok", "🚦", "régulation",
               retient ? duree(Math.max.apply(null, restes), true) : "au repos", bilan,
               "Interventions : requêtes retenues et réponses différées");
}

/* Ancienne barre de régulation, plus appelée : `ligneRegulation` la remplace.
   Gardée pour y revenir, avec `MONTEE_SECS` et `adoucir`.
   Elle monte avant de se vider : un quart de la retenue, 3 s au plus. */
const MONTEE_SECS = 3;

/* Courbe en S : la barre ralentit en arrivant plein ou vide. */
function adoucir(t) {
  return t * t * (3 - 2 * t);
}

/* Une ligne comme les autres, la rangée entre le libellé et la valeur : le
   décompte au bout, 0 quand rien n'est retenu. */
function barreRetenue(groupes) {
  const retenues = groupes.filter(function (groupe) {
    return NATURES_BARRE.includes(groupe.nature) && groupe.depuis + groupe.max > 0;
  });
  let plein = 0;
  let decompte = "0";
  /* La couleur dit la cause : orange pour un plafond, bleu pour un lissage. */
  let cause = "";
  if (retenues.length > 0) {
    const groupe = retenues.reduce(function (plusLongue, autre) {
      if (autre.max > plusLongue.max) {
        return autre;
      }
      return plusLongue;
    });
    const total = groupe.depuis + groupe.max;
    const montee = Math.min(MONTEE_SECS, total / 4);
    plein = adoucir(Math.min(groupe.depuis / montee, groupe.max / (total - montee)));
    decompte = duree(groupe.max, true);
    cause = groupe.cause === "lissage" ? " lissage" : "";
  }
  const niveau = retenues.length > 0 ? "warn" : "ok";
  /* Barre continue, comme celles de l'allure. En vingt segments, c'était :
     rangeeSegments(Math.max(1, Math.ceil(plein * 20)), "segments progres", "") */
  return '<div class="ligne retenue"><span class="niv ' + niveau + ' icone moyen">🚦</span>'
    + '<span class="cle">régulation</span>'
    + '<span class="piste"><span class="niveau' + cause + '" data-modele="régulation"'
    + ' style="clip-path:inset(0 ' + (100 - plein * 100).toFixed(1) + '% 0 0)"></span></span>'
    + '<span class="val">' + decompte + "</span></div>";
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
    + ligne("ok", "🔁", "reprises après 429", nombre(compteurs.reprise), null, "reprise")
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
    + prediction.derniere_ecart_pct.toFixed(1).replace(".", ",") + " % du coût réel.";
}

function afficherSluicer(etat) {
  const sluicer = etat.sluicer;
  let html = "";

  /* Un 502 du frontal touche tout Albert, pas le seul modèle où il a été vu.
     En tête de la carte toujours visible : c'est la première chose à savoir
     et, la reprise absorbant les erreurs, plus rien d'autre ne le dirait. */
  const pannePartout = etat.backend && etat.backend.panne;
  if (pannePartout) {
    html += ligne("err", "🔌", "Albert injoignable",
                  duree(pannePartout.depuis_secs, true),
                  "statut " + pannePartout.statut + ", "
                    + pannePartout.tentatives + " tentative(s), reprise en cours");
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
