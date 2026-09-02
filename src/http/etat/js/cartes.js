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
function afficherSluicer(etat) {
  const s = etat.sluicer;
  const cible = document.getElementById("sluicer");
  const note = document.getElementById("note-sluicer");
  const ICONE = { portillon: "⏳", reprise: "🔁", panne: "🔌", spreader: "🪣" };
  let html = "";

  /*
  La colonne des valeurs est en gras et ne rétrécit pas : elle ne porte
  qu'une durée. Le modèle et l'échéance vont au complément, qui se coupe
  proprement, et le mot technique reste en info-bulle.
  Clés courtes : dans une colonne de trois cartes, un libellé de plus de
  vingt caractères se coupe. Le complément, lui, peut l'être : il finit par
  le moins important.
  "en cours" distingue la ligne du décompte cumulé plus bas, qui portait
  les mêmes mots au pluriel.
  "panne" dit qu'Albert est tombé, pas qu'on attend un quota : la reprise
  continue tant qu'il ne répond pas.
  Le portillon porte la fenêtre qui l'a bloqué : "retenue en cours" tout
  seul ne disait ni de quel mécanisme il s'agissait, ni quel plafond freine.
  */
  const LIBELLE = { portillon: "retenue avant envoi", spreader: "retenue de fin de réponse", reprise: "reprise en cours", panne: "Albert injoignable" };
  const OBJET = { portillon: "requête, ", spreader: "réponse, ", reprise: "", panne: "" };
  /*
  Le pluriel des lignes regroupées. "Albert injoignable" n'en a pas : son
  compte part au complément.
  */
  const LIBELLE_N = { portillon: "retenues avant envoi", spreader: "fins de réponse retenues", reprise: "reprises" };
  const OBJET_N = { portillon: "requêtes, ", spreader: "réponses, ", reprise: "", panne: "" };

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

  if (s.en_cours.length === 0) {
    /*
    Valeur vide : la page se rafraîchit toutes les deux secondes, dire que
    c'est l'instant présent n'apprend rien.
    */
    html += ligne("ok", "✅", "aucune retenue", "", "les requêtes partent sans délai");
  } else {
    /*
    Regroupé par nature et par modèle : une rafale de soixante-dix requêtes
    faisait vingt-quatre lignes identiques qui chassaient les compteurs hors
    de l'écran. La Map garde l'ordre d'apparition, donc la plus ancienne
    reste en tête.
    */
    const groupes = new Map();
    s.en_cours.forEach(function (a) {
      /*
      La cause entre dans la clé : deux requêtes du même modèle peuvent
      attendre l'une le RPM, l'autre le TPM, et les confondre effacerait ce
      qu'on cherche justement à savoir.
      */
      const cle = a.nature + " " + a.modele + " " + (a.cause || "");
      const g = groupes.get(cle)
        || { nature: a.nature, modele: a.modele, cause: a.cause || "",
             n: 0, min: a.reste_secs, max: a.reste_secs };
      g.n += 1;
      g.min = Math.min(g.min, a.reste_secs);
      g.max = Math.max(g.max, a.reste_secs);
      groupes.set(cle, g);
    });

    /*
    Le décompte seul : ce que le lecteur attend, c'est de savoir quand la
    requête repart, pas depuis combien de temps elle patiente.
    */
    html += Array.from(groupes.values()).map(function (g) {
      const seul = g.n === 1;

      /*
      `??` et non `||` : les compléments de reprise et de panne sont vides,
      et un `||` les remplaçait par celui du portillon. Une reprise
      annonçait donc "requête, <modèle>".
      */
      const objets = seul ? OBJET : OBJET_N;
      const objet = objets[g.nature] ?? objets.portillon;

      const pluriel = LIBELLE_N[g.nature];
      const cle = !seul && pluriel
        ? g.n + " " + pluriel
        : (LIBELLE[g.nature] || LIBELLE.portillon);
      const compte = !seul && !pluriel ? g.n + " reprises, " : "";

      /*
      "plafond RPM" et non "RPM" seul : le mot dit ce qui freine, pas
      seulement lequel des deux compteurs a débordé.
      */
      const cause = g.cause ? ", plafond " + texte(g.cause) : "";
      return ligne("warn", ICONE[g.nature] || "⏳", cle, fourchette(g.min, g.max),
                   compte + objet + texte(g.modele) + cause, g.nature);
    }).join("");
  }

  const c = s.compteurs;
  const cumul = duree(Math.round(c.total_ms / 1000), true);
  /*
  "depuis le démarrage" marque le cumul, que les lignes d'attente ci-dessus
  ne portent pas.
  Le détail par plafond en complément, pas sur une ligne à part : savoir
  lequel des deux freine change le remède, mais ne vaut pas une ligne de
  plus. Omis quand rien n'a été retenu, il n'y aurait que des zéros.
  */
  const parPlafond = c.portillon > 0
    ? ", dont " + nombre(c.portillon_rpm) + " RPM et " + nombre(c.portillon_tpm) + " TPM"
    : "";
  html += ligne("ok", "⏳", "requêtes retenues", nombre(c.portillon),
                "depuis le démarrage" + parPlafond + ", " + cumul + " au total", "portillon");
  html += ligne("ok", "🔁", "reprises retardées", nombre(c.reprise), "depuis le démarrage", "reprise");
  html += ligne("ok", "🪣", "réponses retenues", nombre(c.spreader), "depuis le démarrage", "spreader");
  /*
  En dernier : c'est le compteur qui reste à zéro le plus souvent, Albert
  tombant rarement.
  */
  html += ligne("ok", "🔌", "reprises sur panne", nombre(c.panne), "depuis le démarrage", "panne");

  /*
  Sa propre ligne : la part couvre les quatre natures, la coller sur celle du
  portillon donnait "0 requêtes retenues, 69 % du temps à retenir".
  Calculée sur `occupe_ms` et non sur `total_ms`, qui additionne les attentes
  simultanées et dépasserait 100 %.
  */
  const vie = etat.fonctionne_depuis_secs;
  const part = vie > 0 ? Math.round((c.occupe_ms / 1000 / vie) * 100) : 0;
  html += ligne("ok", "🕰", "temps à retenir", part + " %",
                "du temps de fonctionnement, toutes retenues confondues");

  cible.innerHTML = html;

  /*
  La prédiction ne se voit nulle part ailleurs : sans cette ligne, rien ne
  dit qu'elle tourne ni si elle vise juste.
  */
  note.textContent = s.prediction.tours_connus === 0
    ? "Aucune conversation suivie : le coût des requêtes est estimé sur leur taille."
    : nombre(s.prediction.tours_connus) + " conversation(s) suivie(s), "
      + (s.prediction.derniere_ecart_pct === null
          ? "aucune prédiction encore comparée."
          : "dernier écart de prédiction "
            + (s.prediction.derniere_ecart_pct >= 0 ? "+" : "")
            + s.prediction.derniere_ecart_pct.toFixed(1).replace(".", ",") + " %.");
}

/* Ce que le compte Albert autorise et ce qu'on en a consommé. Séparée du
   régulateur parce que ces lignes grandissent avec le nombre de modèles, là où
   les siennes sont fixes. Toujours visible : "plafond TPM inconnu" est un
   avertissement qui ne doit pas disparaître avec la carte. */
function afficherCompte(etat) {
  const s = etat.sluicer;
  let html = "";

  /*
  Le modèle en clé : depuis que les plafonds se déduisent du compte, il y a
  une ligne par modèle et "plafond RPM" onze fois de suite ne disait rien.
  */
  const lignesRpm = s.plafonds.rpm.map(function (p) {
    return ligne("ok", "🚦", p.modele, nombre(p.valeur),
                 "req/min, " + provenance(p), "Plafond de requêtes par minute");
  }).join("");

  /* Rattachés à leur modèle, les plafonds de jetons se lisent comme ceux de
     requêtes. Le plafond commun ne paraît que si le rattachement a échoué : il
     s'applique alors à tous, et c'est le plus bas du compte. */
  const lignesTpm = s.plafonds.compte_aligne
    ? s.plafonds.tpm_modeles.map(function (p) {
        return ligne("ok", "📉", p.modele, nombre(p.valeur),
                     "jetons/min, " + provenance(p), "Plafond de jetons par minute");
      }).join("")
    : "";

  /*
  Les plafonds sous un pli fermé : ils ne bougent pas d'un jour à l'autre, là
  où la consommation change à chaque appel. Un plafond TPM inconnu est un
  avertissement, lui reste dehors.
  */
  if (s.plafonds.tpm === null && !s.plafonds.compte_aligne) {
    html += ligne("warn", "📉", "plafond TPM", "inconnu", "aucun contrôle appliqué");
    html += lignesRpm;
  } else {
    const commun = s.plafonds.compte_aligne || s.plafonds.tpm === null
      ? ""
      : ligne("ok", "📉", "plafond TPM commun", nombre(s.plafonds.tpm.valeur),
              "jetons/min, " + provenance(s.plafonds.tpm));
    html += '<details data-cle="plafonds"><summary>'
      + resumePlafonds(s.plafonds)
      + "</summary>" + commun + lignesTpm + lignesRpm + "</details>";
  }

  /*
  Du plus stable au plus mouvant, l'avertissement à 80 % finissant en bas.
  Un modèle qui n'a rien consommé n'a pas de ligne : le compteur local lui
  ouvre une entrée dès le premier appel, que le relevé ramène à zéro.
  */
  const consommes = s.journee.filter(function (j) { return j.requetes > 0 || j.jetons > 0; });
  const ligneJournee = function (j) {
      const part = j.rpd ? Math.round((j.requetes / j.rpd) * 100) : null;
      const jetons = nombre(j.jetons) + (j.tpd ? " / " + nombre(j.tpd) : "") + " jetons";
      /*
      Sans relevé, le compte ne porte que ce qui est passé par ce proxy : une
      autre instance sur la même clé n'y figure pas.
      */
      const source = s.journee_relevee_il_y_a_secs === null
        ? ", compté ici seulement"
        : "";
      /*
      Le modèle en clé : c'est lui le sujet de la ligne, et "du jour" se
      répétait autant de fois qu'il y a de modèles. La bulle le rappelle.
      */
      return ligne(part !== null && part >= SEUIL_QUOTA_JOUR ? "warn" : "ok", "🗓", j.modele,
                   nombre(j.requetes) + (j.rpd ? " / " + nombre(j.rpd) : ""),
                   "requêtes, " + jetons + source,
                   "Depuis le reset UTC de minuit");
  };

  /*
  Dépliées : c'est ce qui change d'un appel à l'autre, et ce qu'on vient
  regarder. Les plafonds, eux, sont sous leur pli.
  */
  html += consommes.map(ligneJournee).join("");

  /* Le relevé réécrit la carte toutes les cinq secondes : le pli doit survivre. */
  rendreEnGardantLesPlis(document.getElementById("compte"), html);
}

function afficherRetry(etat) {
  const cible = document.getElementById("retry");
  const note = document.getElementById("note-retry");
  let html = "";

  html += etat.refus_429.map(function (r) {
    return ligne("warn", "⚠️", "429 [" + r.nom + "]", nombre(r.total), anciennete(r.derniere_il_y_a_secs));
  }).join("");

  /*
  Ce que le portillon a retenu vit dans la carte du sluicer, qui est
  toujours visible : c'est l'envers de ces refus.
  Une seule information par ligne : quand un cooldown est armé, c'est lui
  qui compte, l'icône et la couleur le nomment déjà. Sinon, c'est
  l'ancienneté du dernier abandon.
  */
  html += etat.throttle.map(function (t) {
    if (t.cooldown_restant_secs !== null) {
      /*
      Un quota journalier épuisé et un filet de sécurité de trente secondes
      ne se lisent pas pareil : le premier vaut jusqu'au reset, le second
      passe tout seul. La durée seule laissait le lecteur trancher.
      */
      const motif = t.cooldown_journalier
        ? "quota du jour épuisé, jusqu'au reset UTC"
        : "de cooldown";
      return ligne("err", "🛑", t.modele, duree(t.cooldown_restant_secs), motif);
    }
    /*
    Ni cooldown armé ni abandon : la ligne affichait "jamais · dernier
    abandon", soit une bonne nouvelle écrite comme un avertissement. Le
    compteur de 429 au-dessus dit déjà ce qu'il y a à savoir.
    */
    if (t.dernier_abandon_il_y_a_secs === null) {
      return "";
    }
    return ligne("warn", "⚠️", t.modele,
                 anciennete(t.dernier_abandon_il_y_a_secs), "dernier abandon");
  }).join("");

  /*
  Le statut ouvre le libellé : coupé par la fin, il resterait sinon
  "renvoyé au clie...", sans le seul mot qui renseigne.
  */
  html += etat.erreurs_client.map(function (e) {
    return ligne("err", "❌", e.nom + " renvoyé au client", nombre(e.total),
                 anciennete(e.derniere_il_y_a_secs));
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

  html += etat.stop_reasons.map(function (s) {
    const tronque = s.nom === "max_tokens";
    return ligne(tronque ? "err" : "ok", tronque ? "✂️" : "🏁",
                 "stop_reason · " + s.nom, nombre(s.total),
                 anciennete(s.derniere_il_y_a_secs));
  }).join("");

  html += etat.pertes_traduction.map(function (perte) {
    return ligne("warn", "🗑️", perte.nom, nombre(perte.total),
                 anciennete(perte.derniere_il_y_a_secs));
  }).join("");

  cible.innerHTML = html;

  const tronquees = etat.stop_reasons.find(function (s) { return s.nom === "max_tokens"; });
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
function afficherConfig(config, backend) {
  const oui = function (actif) { return actif ? "oui" : "non"; };
  /*
  Le fichier lu tient dans l'en-tête : il situe la carte, il n'est pas un
  réglage de plus.
  */
  document.getElementById("entete-config").innerHTML =
    "<b>config</b>: "
    + texte(config.fichier || "environnement, aucun .env chargé");
  /*
  L'écoute d'abord : hors de la boucle locale, le proxy sert la clé Albert à
  qui atteint le port. Puis ce qui change le comportement, du plus lourd au
  plus discret. Ce qui est coupé finit sous un pli : c'est le réglage par
  défaut, il n'apprend rien tant qu'on ne le cherche pas.
  Rien sur l'écoute quand elle est locale : la barre d'adresse le dit déjà.
  Ailleurs, elle ne le dirait pas : la page reste servie sur la boucle locale
  pendant que le proxy accepte tout le réseau, clé Albert comprise.
  */
  const locale = !config.ecoute || /^(127\.|\[?::1|localhost)/.test(config.ecoute);
  const actifs = [
    ligne("info", "🔐", "accès par jeton", config.jeton_api ? "exigé" : "aucun"),
    ligne("info", "🎚️", "repli par défaut", texte(config.repli_defaut),
          "raisonnement " + texte(config.raisonnement)),
    ligne("info", "⏱️", "délai Albert", config.timeout_secs + " s"),
  ];
  const plus = [];

  /*
  Avertissement seulement sans jeton : c'est alors la clé Albert qui est
  servie à qui atteint le port. Avec un jeton, écouter le réseau est un
  choix d'installation, pas une faute.
  */
  if (!locale) {
    actifs.unshift(config.jeton_api
      ? ligne("info", "🌐", "écoute", texte(config.ecoute), "réseau, jeton exigé")
      : ligne("warn", "🌐", "écoute", texte(config.ecoute),
              "ouvert sur le réseau, la clé Albert avec"));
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
    actifs.join("")
    + (plus.length === 0
        ? ""
        : '<details data-cle="config-non"><summary>' + plus.length
          + " réglage" + (plus.length > 1 ? "s" : "") + " coupé"
          + (plus.length > 1 ? "s" : "") + "</summary>" + plus.join("") + "</details>"));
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
function pastilleSante(f) {
  if (f.panne) {
    return '<span class="badge down" title="' + texte(f.panne.motif) + '">down</span>';
  }
  if (f.online) {
    return '<span class="badge online" title="a répondu il y a '
      + duree(f.online.depuis_secs, true) + '">online</span>';
  }
  return "";
}

/* Ce que la ligne dit après la fenêtre : la panne d'abord, l'écart ensuite. */
function suffixeFenetre(f, ecart) {
  if (f.panne) {
    return "indisponible depuis " + duree(f.panne.depuis_secs, true);
  }
  if (ecart) {
    return "annoncé " + nombre(f.declaree);
  }
  if (f.conversation === false) {
    return "hors conversation";
  }
  return undefined;
}

function afficherFenetres(fenetres, modeles) {
  /*
  Albert n'annonce rien sur les outils : la pastille vient des appels déjà
  servis. Les deux listes partagent le nom canonique.
  */
  const outils = new Set((modeles || [])
    .filter(function (m) { return m.reponses_outils > 0; })
    .map(function (m) { return m.modele; }));

  const cible = document.getElementById("fenetres");
  /*
  Le nombre de modèles connus dans l'en-tête : la carte est repliée pour
  l'essentiel, et c'est le chiffre qu'on vient y chercher.
  */
  document.getElementById("entete-fenetres").innerHTML =
    fenetres.length + " <b>models</b>: fenêtres de contexte connues";
  if (fenetres.length === 0) {
    cible.innerHTML = vide("Table non chargée : Albert était injoignable au démarrage.");
    return;
  }

  /*
  Seulement le nom et la fenêtre en en-tête : les noms partagent onze
  caractères de préfixe et se tronquaient en "openweight-co...". Les autres
  noms vont dans le pli, l'infobulle précédente se dérobant au curseur et ne
  laissant rien copier.
  Les modèles qui ne conversent pas (embeddings, reclassement, transcription)
  restent listés mais atténués : le proxy les connaît sans les servir.
  */
  /* Une fenêtre servie plus étroite que celle annoncée passe en rouge : elle
     vient d'un refus d'Albert, pas de sa déclaration, et c'est elle qui borne
     la conversation. Vaut pour n'importe quel modèle. */
  function ligneFenetre(f) {
    const ecart = f.declaree !== undefined && f.declaree !== f.fenetre;
    const pastilleEtat = pastilleSante(f);
    const badge = pastilleEtat
      + (outils.has(f.modele)
        ? '<span class="badge outils" title="appels d\'outils déjà servis par ce modèle">tools</span>'
        : "")
      + (f.vision ? '<span class="badge">vision</span>' : "");
    const valeur = badge + (ecart
      ? '<span class="ecart" title="annoncé ' + nombre(f.declaree) + '">'
        + nombre(f.fenetre) + "</span>"
      : nombre(f.fenetre));
    const suffixe = suffixeFenetre(f, ecart);
    const niveau = f.panne || ecart ? "err" : "ok";
    const entete = ligne(niveau, "📊", f.modele, valeur, suffixe);
    const corps = f.autres_noms.length === 0
      ? entete
      : '<details class="modele" data-cle="' + texte(f.modele) + '">'
        + "<summary>" + entete + "</summary>"
        + f.autres_noms.map(function (nom) {
            return '<div class="alias">' + texte(nom) + "</div>";
          }).join("")
        + "</details>";
    return f.conversation === false
      ? '<div class="attenue">' + corps + "</div>"
      : corps;
  }

  /* La liste arrive déjà triée par fenêtre décroissante. */
  const reste = fenetres.slice(FENETRES_VISIBLES);
  rendreEnGardantLesPlis(cible,
    fenetres.slice(0, FENETRES_VISIBLES).map(ligneFenetre).join("")
    + (reste.length === 0
        ? ""
        : '<details data-cle="reste"><summary>... ' + reste.length + " modèles plus étroits</summary>"
          + reste.map(ligneFenetre).join("") + "</details>"));
}
