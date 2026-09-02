/*
Cartes de détail : clients, corrections, reprises 429, traduction,
endpoints, réglages et fenêtres de contexte.
*/

/* Les mêmes appels rangés par client : deux agents sur un seul modèle sont
   indiscernables sur la carte du dessus.

   Pas de latences ici, bien qu'elles soient mesurées : ce sont les mêmes appels
   que la carte des modèles, donc les mêmes chiffres tant qu'un seul modèle
   tourne. Et la lenteur vient du modèle, pas de l'agent qui l'appelle. Cette
   carte ne garde que ce qu'elle est seule à savoir, la part du quota et les
   corrections demandées. */
function afficherClients(clients) {
  const cible = document.getElementById("clients");
  if (clients.length === 0) {
    cible.innerHTML = vide("Aucun appel depuis le démarrage.");
    return;
  }
  cible.innerHTML = clients.map(function (c) {
    /*
    Toujours affiché, même à zéro : c'est la ligne qui dit à un client ce que
    le proxy lui apporte, et zéro est une réponse.
    Le 🔧 tient lieu d'unité : c'est déjà la marque des corrections dans la
    carte pipeline, et l'en-tête de celle-ci les annonce. Écrit en toutes
    lettres, le mot prenait le tiers de la ligne.
    */
    const complements = ["🔧 " + nombre(c.corrections)];
    if (c.jetons_entree_minute > 0) {
      complements.push(jetonsMinute(c.jetons_entree_minute));
    }
    /*
    Chaque nombre porte son glyphe, faute de quoi trois entiers se suivent
    sans que rien ne dise lequel compte quoi. 📥 est déjà la requête reçue
    dans la carte http, 🔧 la correction dans la carte pipeline.
    */
    return ligne("ok", "🔌", c.client, "📥 " + nombre(c.requetes),
                 complements.join(" · ") || null, c.client);
  }).join("");
}

function afficherCorrections(etat) {
  const cible = document.getElementById("corrections");
  const note = document.getElementById("note-corrections");
  /*
  Dénominateur : les requêtes préparées pour Albert, abouties ou non. Le
  compte des appels aboutis donnait un taux au-dessus de 100 %, les
  corrections de requête s'appliquant avant l'envoi.
  */
  const requetes = etat.requetes_traitees;

  if (etat.corrections.length === 0) {
    cible.innerHTML = vide("Aucune correction : Albert répond conforme et les requêtes passent telles quelles.");
    note.textContent = "";
    return;
  }

  cible.innerHTML = etat.corrections.map(function (c) {
    const taux = requetes > 0 ? Math.round((c.total / requetes) * 100) + " %" : "";
    const niveau = c.nom === "arguments_json_irreparables" ? "err" : "warn";
    return ligne(niveau, ICONE_CORRECTION[c.nom] || "🔧", c.nom, nombre(c.total),
                 [taux, anciennete(c.derniere_il_y_a_secs)].filter(Boolean).join(" · "));
  }).join("");

  /*
  L'échec n'est affirmé que pour les corrections qu'Albert sanctionne d'un
  400. Pour les autres, la requête serait passée et la réponse repartie vers
  le client : elle n'aurait échoué que chez un client exploitant les outils,
  ce que la page ne sait pas.
  */
  const dominante = etat.corrections[0];
  const part = requetes > 0 ? Math.round((dominante.total / requetes) * 100) : 0;
  note.textContent = 'Sans "' + dominante.nom + '", '
    + (REJET_ALBERT.indexOf(dominante.nom) >= 0
        ? "Albert aurait refusé environ " + part + " % des requêtes en 400."
        : "environ " + part + " % des échanges seraient repartis vers le client en "
          + "l'état, exploitables ou non selon l'usage qu'il fait des outils.")
    + " Un correcteur qui ne se déclenche plus peut être envisagé au retrait.";
}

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

/* Les deux bornes du décompte d'un groupe d'attentes. Bornes confondues, une
   seule valeur : c'est le signe que les requêtes repartiront toutes ensemble. */
function fourchette(min, max) {
  return min === max
    ? duree(max, true)
    : duree(min, true) + " - " + duree(max, true);
}

/* Ce que le portillon fait à l'instant. Carte toujours visible, contrairement
   aux autres : c'est celle qui répond à "l'outil sert-il à quelque chose",
   et une carte absente se lit comme un non. */
const ICONE_ATTENTE = { portillon: "⏳", reprise: "🔁", panne: "🔌", spreader: "🪣" };

/*
Clés courtes : dans une colonne de trois cartes, un libellé de plus de vingt
caractères se coupe. Le portillon porte la fenêtre qui l'a bloqué, et "panne"
dit qu'Albert est tombé, pas qu'on attend un quota.
*/
const LIBELLE_ATTENTE = { portillon: "retenue avant envoi", spreader: "retenue de fin de réponse", reprise: "reprise en cours", panne: "Albert injoignable" };
const OBJET_ATTENTE = { portillon: "requête, ", spreader: "réponse, ", reprise: "", panne: "" };

/* Le pluriel des lignes regroupées. "Albert injoignable" n'en a pas. */
const LIBELLE_ATTENTE_N = { portillon: "retenues avant envoi", spreader: "fins de réponse retenues", reprise: "reprises" };
const OBJET_ATTENTE_N = { portillon: "requêtes, ", spreader: "réponses, ", reprise: "", panne: "" };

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

  /*
  `??` et non `||` : les compléments de reprise et de panne sont vides, et un
  `||` les remplaçait par celui du portillon.
  */
  const objets = seul ? OBJET_ATTENTE : OBJET_ATTENTE_N;
  const objet = objets[groupe.nature] ?? objets.portillon;

  const pluriel = LIBELLE_ATTENTE_N[groupe.nature];
  const cle = !seul && pluriel
    ? groupe.n + " " + pluriel
    : (LIBELLE_ATTENTE[groupe.nature] || LIBELLE_ATTENTE.portillon);
  const compte = !seul && !pluriel ? groupe.n + " reprises, " : "";

  /* "plafond RPM" et non "RPM" seul : le mot dit ce qui freine. */
  const cause = groupe.cause ? ", plafond " + texte(groupe.cause) : "";
  return ligne("warn", ICONE_ATTENTE[groupe.nature] || "⏳", cle,
               fourchette(groupe.min, groupe.max),
               compte + objet + texte(groupe.modele) + cause, groupe.nature);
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

  if (sluicer.en_cours.length === 0) {
    /* Valeur vide : la page se rafraîchit toutes les deux secondes. */
    html += ligne("ok", "✅", "aucune retenue", "", "les requêtes partent sans délai");
  } else {
    html += grouperAttentes(sluicer.en_cours).map(ligneAttente).join("");
  }

  html += lignesCumulees(sluicer.compteurs, etat.fonctionne_depuis_secs);

  document.getElementById("sluicer").innerHTML = html;
  document.getElementById("note-sluicer").textContent = notePrediction(sluicer.prediction);
}

/* Ce que le compte Albert autorise et ce qu'on en a consommé. Séparée du
   régulateur parce que ces lignes grandissent avec le nombre de modèles, là où
   les siennes sont fixes. Toujours visible : "plafond TPM inconnu" est un
   avertissement qui ne doit pas disparaître avec la carte. */
/*
Les plafonds du compte, sous un pli fermé : ils ne bougent pas d'un jour à
l'autre, là où la consommation change à chaque appel. Un plafond TPM inconnu
est un avertissement, lui reste dehors.
*/
function lignesPlafonds(plafonds) {
  /* Le modèle en clé : "plafond RPM" onze fois de suite ne disait rien. */
  const lignesRpm = plafonds.rpm.map(function (plafond) {
    return ligne("ok", "🚦", plafond.modele, nombre(plafond.valeur),
                 "req/min, " + provenance(plafond), "Plafond de requêtes par minute");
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
                   "jetons/min, " + provenance(plafond), "Plafond de jetons par minute");
    }).join("");
  }

  let commun = "";
  if (!plafonds.compte_aligne && plafonds.tpm !== null) {
    commun = ligne("ok", "📉", "plafond TPM commun", nombre(plafonds.tpm.valeur),
                   "jetons/min, " + provenance(plafonds.tpm));
  }

  return '<details data-cle="plafonds"><summary>' + resumePlafonds(plafonds)
    + "</summary>" + commun + lignesTpm + lignesRpm + "</details>";
}

/*
La ligne du jour d'un modèle. Le modèle en clé : c'est lui le sujet, et "du
jour" se répétait autant de fois qu'il y a de modèles.
*/
function ligneJournee(conso, releve) {
  const part = conso.rpd ? Math.round((conso.requetes / conso.rpd) * 100) : null;
  const jetons = nombre(conso.jetons)
    + (conso.tpd ? " / " + nombre(conso.tpd) : "") + " jetons";
  /* Sans relevé, le compte ne porte que ce qui est passé par ce proxy. */
  const source = releve === null ? ", compté ici seulement" : "";

  return ligne(part !== null && part >= SEUIL_QUOTA_JOUR ? "warn" : "ok", "🗓", conso.modele,
               nombre(conso.requetes) + (conso.rpd ? " / " + nombre(conso.rpd) : ""),
               "requêtes, " + jetons + source,
               "Depuis le reset UTC de minuit");
}

function afficherCompte(etat) {
  const sluicer = etat.sluicer;
  let html = lignesPlafonds(sluicer.plafonds);

  /*
  Un modèle qui n'a rien consommé n'a pas de ligne : le compteur local lui
  ouvre une entrée dès le premier appel, que le relevé ramène à zéro.
  */
  const consommes = sluicer.journee.filter(function (conso) {
    return conso.requetes > 0 || conso.jetons > 0;
  });

  /* Dépliées : c'est ce qui change d'un appel à l'autre. */
  html += consommes.map(function (conso) {
    return ligneJournee(conso, sluicer.journee_relevee_il_y_a_secs);
  }).join("");

  /* Le relevé réécrit la carte toutes les cinq secondes : le pli doit survivre. */
  rendreEnGardantLesPlis(document.getElementById("compte"), html);
}

/*
La ligne d'un modèle bridé. Une seule information : quand un cooldown est armé
c'est lui qui compte, sinon l'ancienneté du dernier abandon. Sans ni l'un ni
l'autre, pas de ligne : le compteur de 429 dit déjà tout.
*/
function ligneThrottle(bride) {
  if (bride.cooldown_restant_secs !== null) {
    /*
    Un quota journalier épuisé et un filet de trente secondes ne se lisent pas
    pareil : le premier vaut jusqu'au reset, le second passe tout seul.
    */
    const motif = bride.cooldown_journalier
      ? "quota du jour épuisé, jusqu'au reset UTC"
      : "de cooldown";
    return ligne("err", "🛑", bride.modele, duree(bride.cooldown_restant_secs), motif);
  }
  if (bride.dernier_abandon_il_y_a_secs === null) {
    return "";
  }
  return ligne("warn", "⚠️", bride.modele,
               anciennete(bride.dernier_abandon_il_y_a_secs), "dernier abandon");
}

function afficherRetry(etat) {
  const cible = document.getElementById("retry");
  const note = document.getElementById("note-retry");

  let html = etat.refus_429.map(function (refus) {
    return ligne("warn", "⚠️", "429 [" + refus.nom + "]", nombre(refus.total),
                 anciennete(refus.derniere_il_y_a_secs));
  }).join("");

  /* Ce que le portillon a retenu vit dans la carte du régulateur : c'est
     l'envers de ces refus. */
  html += etat.throttle.map(ligneThrottle).join("");

  /*
  Le statut ouvre le libellé : coupé par la fin, il resterait sinon
  "renvoyé au clie...", sans le seul mot qui renseigne.
  */
  html += etat.erreurs_client.map(function (erreur) {
    return ligne("err", "❌", erreur.nom + " renvoyé au client", nombre(erreur.total),
                 anciennete(erreur.derniere_il_y_a_secs));
  }).join("");

  /*
  Même règle que pour la traduction : rien à signaler, pas de carte. Un 429,
  un cooldown ou une erreur rendue la font revenir d'elle-même.
  */
  const carte = document.getElementById("carte-retry");
  carte.hidden = html === "" && etat.reprises_coupees === 0;
  if (carte.hidden) {
    return;
  }

  cible.innerHTML = html || vide("Aucun refus d'Albert, aucune erreur renvoyée au client.");
  note.textContent = etat.reprises_coupees === 0
    ? "Le proxy n'a jamais eu à demander au client de ne pas relancer."
    : nombre(etat.reprises_coupees) + " réponse(s) portant x-should-retry: false, soit autant d'échecs "
      + "que le proxy a tranchés lui-même pour éviter une seconde boucle de reprise.";
}

/* La fidélité, l'expansion, les motifs d'arrêt et ce qui s'est perdu. */
function lignesTraduction(etat) {
  const fidele = etat.fidelite_pct === 100;
  let html = ligne(fidele ? "ok" : "warn", fidele ? "INFO" : "WARN",
                   "passes sans aucune perte",
                   etat.fidelite_pct + " %",
                   nombre(etat.passes_traduction) + " passe(s)");

  if (etat.expansion_messages_pct !== null) {
    const gonfle = etat.expansion_messages_pct > 100;
    /* Pas de " %" sur la valeur : le libellé dit déjà "pour 100". */
    html += ligne(gonfle ? "warn" : "info", "INFO", "messages transmis pour 100 reçus",
                  String(etat.expansion_messages_pct),
                  gonfle ? "tours ajoutés par la traduction" : null);
  }

  html += etat.stop_reasons.map(function (arret) {
    const tronque = arret.nom === "max_tokens";
    return ligne(tronque ? "err" : "ok", tronque ? "✂️" : "🏁",
                 "stop_reason · " + arret.nom, nombre(arret.total),
                 anciennete(arret.derniere_il_y_a_secs));
  }).join("");

  return html + etat.pertes_traduction.map(function (perte) {
    return ligne("warn", "🗑️", perte.nom, nombre(perte.total),
                 anciennete(perte.derniere_il_y_a_secs));
  }).join("");
}

/* Ce que la traduction renonce à transmettre, et sous quelle forme les
   réponses s'arrêtent. Ne concerne que /v1/messages : sur l'endpoint OpenAI
   natif il n'y a aucune traduction, et la carte le dit plutôt que d'afficher
   des zéros trompeurs. */
function afficherTraduction(etat) {
  const cible = document.getElementById("traduction");
  const note = document.getElementById("note-traduction");
  const carte = document.getElementById("carte-traduction");

  /*
  La carte quitte la grille tant qu'elle n'a rien à dire : sur un proxy qui
  ne sert que /v1/chat/completions, elle occupait une place à répéter qu'il
  ne s'était rien passé. Son apparition devient elle-même un signal.
  */
  carte.hidden = etat.passes_traduction === 0;
  if (carte.hidden) {
    return;
  }

  cible.innerHTML = lignesTraduction(etat);

  const tronquees = etat.stop_reasons.find(function (arret) {
    return arret.nom === "max_tokens";
  });
  if (tronquees) {
    note.textContent = nombre(tronquees.total) + " réponse(s) coupée(s) par max_tokens : "
      + "le modèle n'a pas fini sa phrase, ce qui explique bien des enchaînements erratiques.";
  } else if (etat.pertes_traduction.length === 0) {
    note.textContent = "Aucun renoncement : tout ce que le client a envoyé est parvenu à Albert, "
      + "et tout ce qu'Albert a répondu est parvenu au client.";
  } else {
    note.textContent = "Ces renoncements sont assumés, faute d'équivalent dans l'autre format.";
  }
}

function afficherEndpoints(endpoints) {
  const cible = document.getElementById("endpoints");
  cible.innerHTML = endpoints.length === 0
    ? vide("Aucune requête reçue.")
    : endpoints.map(function (e) {
        return ligne("info", ICONE_ENDPOINT[e.nom] || "📥", e.nom, nombre(e.total),
                     anciennete(e.derniere_il_y_a_secs));
      }).join("");
}

/* Les réglages du proxy, fixés au démarrage. Six lignes, celles qui changent
   le comportement visible ; le reste est dans le .env, que la page n'a pas à
   réciter. Aucune clé n'arrive ici, /status n'en sert aucune. */
function oui(actif) {
  return actif ? "oui" : "non";
}

/*
La ligne d'écoute, absente quand le proxy n'écoute que la boucle locale : la
barre d'adresse le dit déjà. Ailleurs elle ne le dirait pas, la page restant
servie en local pendant que le proxy accepte tout le réseau. L'avertissement
ne vise que l'absence de jeton : c'est alors la clé Albert qui est offerte.
*/
function ligneEcoute(config) {
  const locale = !config.ecoute || /^(127\.|\[?::1|localhost)/.test(config.ecoute);
  if (locale) {
    return null;
  }
  if (config.jeton_api) {
    return ligne("info", "🌐", "écoute", texte(config.ecoute), "réseau, jeton exigé");
  }
  return ligne("warn", "🌐", "écoute", texte(config.ecoute),
               "ouvert sur le réseau, la clé Albert avec");
}

/* Le pli des réglages coupés : c'est le comportement par défaut, il n'apprend
   rien tant qu'on ne le cherche pas. */
function pliReglagesCoupes(coupes) {
  if (coupes.length === 0) {
    return "";
  }
  const s = coupes.length > 1 ? "s" : "";
  return '<details data-cle="config-non"><summary>' + coupes.length
    + " réglage" + s + " coupé" + s + "</summary>" + coupes.join("") + "</details>";
}

function afficherConfig(config, backend) {
  /* Le fichier lu situe la carte, il n'est pas un réglage de plus. */
  document.getElementById("entete-config").innerHTML =
    "<b>config</b>: "
    + texte(config.fichier || "environnement, aucun .env chargé");

  /* L'écoute d'abord, puis ce qui change le comportement, du plus lourd au
     plus discret. Ce qui est coupé finit sous un pli. */
  const actifs = [
    ligne("info", "🔐", "accès par jeton", config.jeton_api ? "exigé" : "aucun"),
    ligne("info", "🎚️", "repli par défaut", texte(config.repli_defaut),
          "raisonnement " + texte(config.raisonnement)),
    ligne("info", "⏱️", "délai Albert", config.timeout_secs + " s"),
  ];
  const plus = [];

  const ecoute = ligneEcoute(config);
  if (ecoute) {
    actifs.unshift(ecoute);
  }

  (backend.retry_actif ? actifs : plus).push(
    ligne("info", "🛡️", "reprise 429", oui(backend.retry_actif),
          backend.retry_actif ? "puis toutes les " + config.reprise_panne_secs + " s sur panne" : null));
  let detailSpreader = null;
  if (config.spreader) {
    detailSpreader = config.lissage
      ? "lissage à " + config.lissage + " %"
      : "lissage coupé";
  }
  (config.spreader ? actifs : plus).push(
    ligne("info", "🪣", "spreader", oui(config.spreader), detailSpreader));
  (config.flux ? actifs : plus).push(ligne("info", "🌊", "relais du flux", oui(config.flux)));
  (config.passthrough ? actifs : plus).push(
    ligne("info", "↪️", "passthrough", oui(config.passthrough)));
  (config.prefixe_modeles ? actifs : plus).push(
    ligne("info", "🏷️", "préfixe anthropic", oui(config.prefixe_modeles)));

  rendreEnGardantLesPlis(document.getElementById("config"),
    actifs.join("") + pliReglagesCoupes(plus));
}

/* Le résumé du pli des plafonds : ce qu'on vient y chercher sans l'ouvrir. */
function resumePlafonds(plafonds) {
  const parties = [];
  if (plafonds.compte_aligne) {
    parties.push(plafonds.tpm_modeles.length + " TPM");
  } else if (plafonds.tpm !== null) {
    parties.push("TPM " + nombre(plafonds.tpm.valeur) + " pour tous");
  }
  if (plafonds.rpm.length > 0) {
    parties.push(plafonds.rpm.length + " RPM");
  }
  return "plafonds du compte : " + parties.join(", ");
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

/* Modèles montrés d'emblée, les fenêtres les plus larges. La coupure porte sur
   la largeur, seule mesure dont la page dispose, mais elle tombe aujourd'hui
   pile entre les cinq modèles de conversation d'Albert et le reste, embeddings,
   OCR et reranking, qui n'entre dans aucun dialogue. Cinq et non quatre, sans
   quoi `openweight-medium`, le repli par défaut du proxy, passait sous le pli. */
const FENETRES_VISIBLES = 5;

/*
Un modèle qu'Albert refuse est signalé avant tout le reste : la fenêtre de
contexte n'a plus d'intérêt tant qu'il ne répond pas. La panne prime sur le
vert, et un modèle jamais appelé ne porte aucune des deux : le proxy ne sonde
pas Albert, "inconnu" n'est pas "sain".
*/
function pastilleSante(fenetre) {
  if (fenetre.panne) {
    return '<span class="badge down" title="' + texte(fenetre.panne.motif) + '">down</span>';
  }
  if (fenetre.online) {
    return '<span class="badge online" title="a répondu il y a '
      + duree(fenetre.online.depuis_secs, true) + '">online</span>';
  }
  return "";
}

/* Ce que la ligne dit après la fenêtre : la panne d'abord, l'écart ensuite. */
function suffixeFenetre(fenetre, ecart) {
  if (fenetre.panne) {
    return "indisponible depuis " + duree(fenetre.panne.depuis_secs, true);
  }
  if (ecart) {
    return "annoncé " + nombre(fenetre.declaree);
  }
  if (fenetre.conversation === false) {
    return "hors conversation";
  }
  return undefined;
}

/*
Les pastilles d'un modèle : son état, les outils qu'il a servis, la vision.
Albert n'annonce rien sur les outils, la pastille vient des appels déjà passés.
*/
function pastillesFenetre(fenetre, outils) {
  let badges = pastilleSante(fenetre);
  if (outils.has(fenetre.modele)) {
    badges += '<span class="badge outils" title="appels d\'outils déjà servis par ce modèle">tools</span>';
  }
  if (fenetre.vision) {
    badges += '<span class="badge">vision</span>';
  }
  return badges;
}

/*
La ligne d'un modèle. Seulement le nom et la fenêtre en tête : les noms
partagent onze caractères de préfixe et se tronquaient. Les autres noms vont
sous le pli, où ils restent copiables. Une fenêtre servie plus étroite que
celle annoncée passe en rouge : elle vient d'un refus, pas d'une déclaration.
*/
function ligneFenetre(fenetre, outils) {
  const ecart = fenetre.declaree !== undefined && fenetre.declaree !== fenetre.fenetre;
  let valeur = pastillesFenetre(fenetre, outils);
  if (ecart) {
    valeur += '<span class="ecart" title="annoncé ' + nombre(fenetre.declaree) + '">'
      + nombre(fenetre.fenetre) + "</span>";
  } else {
    valeur += nombre(fenetre.fenetre);
  }

  const niveau = fenetre.panne || ecart ? "err" : "ok";
  const entete = ligne(niveau, "📊", fenetre.modele, valeur,
                       suffixeFenetre(fenetre, ecart));

  let corps = entete;
  if (fenetre.autres_noms.length > 0) {
    corps = '<details class="modele" data-cle="' + texte(fenetre.modele) + '">'
      + "<summary>" + entete + "</summary>"
      + fenetre.autres_noms.map(function (nom) {
          return '<div class="alias">' + texte(nom) + "</div>";
        }).join("")
      + "</details>";
  }

  /* Les modèles qui ne conversent pas restent listés, mais atténués : le
     proxy les connaît sans les servir. */
  if (fenetre.conversation === false) {
    return '<div class="attenue">' + corps + "</div>";
  }
  return corps;
}

function afficherFenetres(fenetres, modeles) {
  const outils = new Set((modeles || [])
    .filter(function (modele) { return modele.reponses_outils > 0; })
    .map(function (modele) { return modele.modele; }));

  const cible = document.getElementById("fenetres");
  /* Le nombre de modèles connus dans l'en-tête : la carte est repliée pour
     l'essentiel, et c'est le chiffre qu'on vient y chercher. */
  document.getElementById("entete-fenetres").innerHTML =
    fenetres.length + " <b>models</b>: fenêtres de contexte connues";
  if (fenetres.length === 0) {
    cible.innerHTML = vide("Table non chargée : Albert était injoignable au démarrage.");
    return;
  }

  const rendre = function (fenetre) { return ligneFenetre(fenetre, outils); };

  /* La liste arrive déjà triée par fenêtre décroissante. */
  const reste = fenetres.slice(FENETRES_VISIBLES);
  let pliReste = "";
  if (reste.length > 0) {
    pliReste = '<details data-cle="reste"><summary>... ' + reste.length
      + " modèles plus étroits</summary>" + reste.map(rendre).join("") + "</details>";
  }

  rendreEnGardantLesPlis(cible,
    fenetres.slice(0, FENETRES_VISIBLES).map(rendre).join("") + pliReste);
}
