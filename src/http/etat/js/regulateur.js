/* Ce que le portillon fait à l'instant. Carte toujours visible, contrairement
   aux autres : c'est celle qui répond à "l'outil sert-il à quelque chose",
   et une carte absente se lit comme un non. */
const ICONE_ATTENTE = { portillon: "⏳", reprise: "🔁", panne: "🔌", spreader: "🪣" };

/*
Clés courtes : dans une colonne de trois cartes, un libellé de plus de vingt
caractères se coupe. Le portillon porte la fenêtre qui l'a bloqué ; "panne"
dit qu'Albert est tombé, pas qu'on attend un quota.
*/
const LIBELLE_ATTENTE = { portillon: "retenue avant envoi", spreader: "retenue réponse", reprise: "reprise en cours", panne: "Albert injoignable" };
const OBJET_ATTENTE = { portillon: "requête, ", spreader: "réponse, ", reprise: "", panne: "" };

/* Le pluriel des lignes regroupées. "Albert injoignable" n'en a pas. */
const LIBELLE_ATTENTE_N = { portillon: "retenues avant envoi", spreader: "retenues réponse", reprise: "reprises" };
const OBJET_ATTENTE_N = { portillon: "requêtes, ", spreader: "réponses, ", reprise: "", panne: "" };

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

  /* `??` et non `||` : les compléments de reprise et de panne sont vides, et
     un `||` les remplaçait par celui du portillon. */
  const objets = seul ? OBJET_ATTENTE : OBJET_ATTENTE_N;

  /* Le spreader dit sa cause là où il disait "réponse", que la clé porte déjà :
     "lissage" étale la cadence, "fenêtre pleine" évite un refus. */
  const spreader = groupe.nature === "spreader" && groupe.cause;
  const objet = spreader
    ? texte(groupe.cause) + ", "
    : (objets[groupe.nature] ?? objets.portillon);

  const pluriel = LIBELLE_ATTENTE_N[groupe.nature];
  const cle = !seul && pluriel
    ? groupe.n + " " + pluriel
    : (LIBELLE_ATTENTE[groupe.nature] || LIBELLE_ATTENTE.portillon);
  const compte = !seul && !pluriel ? groupe.n + " reprises, " : "";

  /* "plafond RPM" et non "RPM" seul : le mot dit ce qui freine. */
  const cause = groupe.cause && !spreader ? ", plafond " + texte(groupe.cause) : "";
  return ligne("warn", ICONE_ATTENTE[groupe.nature] || "⏳", cle,
               fourchette(groupe.min, groupe.max),
               compte + objet + texte(groupe.modele) + cause, groupe.nature);
}

/* La barre des retenues, toujours là : pleine au début d'une retenue, elle se
   vide jusqu'au relâchement ; grise quand rien n'est retenu. Plusieurs
   retenues : la plus longue. Réponses et requêtes seulement : une panne n'a
   pas de fin connue. */
const NATURES_BARRE = ["spreader", "portillon"];

function barreRetenue(groupes) {
  const retenues = groupes.filter(function (groupe) {
    return NATURES_BARRE.includes(groupe.nature) && groupe.depuis + groupe.max > 0;
  });
  if (retenues.length === 0) {
    return rangeeSegments(0, "segments progres", "");
  }
  const groupe = retenues.reduce(function (a, b) { return b.max > a.max ? b : a; });
  const part = groupe.max / (groupe.depuis + groupe.max);
  return rangeeSegments(Math.max(1, Math.min(20, Math.ceil(part * 20))), "segments progres", "");
}

/*
Les quatre compteurs cumulés et la part de temps passée à retenir. Cette part
se calcule sur `occupe_ms` et non sur `total_ms`, qui additionne les attentes
simultanées et dépasserait 100 %.
*/
function lignesCumulees(compteurs, vie) {
  const cumul = duree(Math.round(compteurs.total_ms / 1000), true);
  /* Le détail par plafond en complément : omis quand rien n'a été retenu. */
  const parPlafond = compteurs.portillon > 0
    ? ", dont " + nombre(compteurs.portillon_rpm) + " RPM et "
      + nombre(compteurs.portillon_tpm) + " TPM"
    : "";
  const part = vie > 0 ? Math.round((compteurs.occupe_ms / 1000 / vie) * 100) : 0;

  return ligne("ok", "⏳", "requêtes retenues", nombre(compteurs.portillon),
               "depuis le démarrage" + parPlafond + ", " + cumul + " au total", "portillon")
    + ligne("ok", "🔁", "reprises retardées", nombre(compteurs.reprise), "depuis le démarrage", "reprise")
    + ligne("ok", "🪣", "réponses retenues", nombre(compteurs.spreader), "depuis le démarrage", "spreader")
    /* En dernier : c'est le compteur qui reste à zéro le plus souvent. */
    + ligne("ok", "🔌", "reprises sur panne", nombre(compteurs.panne), "depuis le démarrage", "panne")
    /* Sa propre ligne : la part couvre les quatre natures. */
    + ligne("ok", "🕰", "temps à retenir", part + " %",
            "du temps de fonctionnement, toutes retenues confondues");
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
  return suivies + "dernier écart de prédiction " + signe
    + prediction.derniere_ecart_pct.toFixed(1).replace(".", ",") + " %.";
}

function afficherSluicer(etat) {
  const sluicer = etat.sluicer;
  let html = "";

  /* Un 502 du frontal touche tout Albert, pas le seul modèle où il a été vu.
     En tête de la carte toujours visible : c'est la première chose à savoir,
     et la reprise absorbant les erreurs, plus rien d'autre ne le dirait. */
  const pannePartout = etat.backend && etat.backend.panne;
  if (pannePartout) {
    html += ligne("err", "🔌", "Albert injoignable",
                  duree(pannePartout.depuis_secs, true),
                  "statut " + pannePartout.statut + ", "
                    + pannePartout.tentatives + " tentative(s), reprise en cours");
  }

  const groupes = grouperAttentes(sluicer.en_cours);
  if (groupes.length === 0) {
    /* Valeur vide : la page se rafraîchit chaque seconde. */
    html += ligne("ok", "✅", "aucune retenue", "", "les requêtes partent sans délai");
  } else {
    html += groupes.map(ligneAttente).join("");
  }
  /* Sous l'état de l'instant, qu'elle illustre, avant les compteurs. */
  html += barreRetenue(groupes);

  html += lignesCumulees(sluicer.compteurs, etat.fonctionne_depuis_secs);

  ecrire(document.getElementById("sluicer"), "innerHTML", html);
  ecrire(document.getElementById("note-sluicer"), "textContent", notePrediction(sluicer.prediction));
}
