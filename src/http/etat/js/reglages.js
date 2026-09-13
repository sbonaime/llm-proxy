/* Reprises 429, traduction et réglages du proxy : trois cartes qui parlent de
   ce que le proxy fait subir aux requêtes ou de ce qu'on lui a demandé. */

/*
La ligne d'un modèle bridé. Une seule information : quand un cooldown est armé
c'est lui qui compte, sinon l'ancienneté du dernier abandon. Sans ni l'un ni
l'autre, pas de ligne : le compteur de 429 dit déjà tout.
*/
function ligneThrottle(bride) {
  if (bride.cooldown_restant_secs !== null) {
    /* Un quota journalier épuisé et un filet de trente secondes ne se lisent
       pas pareil : le premier vaut jusqu'au reset, le second passe seul. */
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

  /* Le statut ouvre le libellé : coupé par la fin, il resterait sinon
     "renvoyé au clie...", sans le seul mot qui renseigne. */
  html += etat.erreurs_client.map(function (erreur) {
    return ligne("err", "❌", erreur.nom + " renvoyé au client", nombre(erreur.total),
                 anciennete(erreur.derniere_il_y_a_secs));
  }).join("");

  /* Rien à signaler, pas de carte. Un 429, un cooldown ou une erreur rendue la
     font revenir d'elle-même. */
  const carte = document.getElementById("carte-retry");
  carte.hidden = html === "" && etat.reprises_coupees === 0;
  if (carte.hidden) {
    return;
  }

  ecrire(cible, "innerHTML", html || vide("Aucun refus d'Albert, aucune erreur renvoyée au client."));
  ecrire(note, "textContent", etat.reprises_coupees === 0
    ? "Le proxy n'a jamais eu à demander au client de ne pas relancer."
    : nombre(etat.reprises_coupees) + " réponse(s) portant x-should-retry: false, soit autant d'échecs "
      + "que le proxy a tranchés lui-même pour éviter une seconde boucle de reprise.");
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

/* Ce que la traduction renonce à transmettre et sous quelle forme les
   réponses s'arrêtent. Ne concerne que /v1/messages : sur l'endpoint OpenAI
   natif il n'y a aucune traduction et la carte le dit plutôt que d'afficher
   des zéros trompeurs. */
function afficherTraduction(etat) {
  const cible = document.getElementById("traduction");
  const note = document.getElementById("note-traduction");
  const carte = document.getElementById("carte-traduction");

  /* La carte quitte la grille tant qu'elle n'a rien à dire : son apparition
     devient elle-même un signal. */
  carte.hidden = etat.passes_traduction === 0;
  if (carte.hidden) {
    return;
  }

  ecrire(cible, "innerHTML", lignesTraduction(etat));

  const tronquees = etat.stop_reasons.find(function (arret) {
    return arret.nom === "max_tokens";
  });
  if (tronquees) {
    ecrire(note, "textContent", nombre(tronquees.total) + " réponse(s) coupée(s) par max_tokens : "
      + "le modèle n'a pas fini sa phrase, ce qui explique bien des enchaînements erratiques.");
  } else if (etat.pertes_traduction.length === 0) {
    ecrire(note, "textContent", "Aucun renoncement : tout ce que le client a envoyé est parvenu à Albert, "
      + "et tout ce qu'Albert a répondu est parvenu au client.");
  } else {
    ecrire(note, "textContent", "Ces renoncements sont assumés, faute d'équivalent dans l'autre format.");
  }
}

/* Les réglages du proxy, fixés au démarrage. Six lignes, celles qui changent
   le comportement visible ; le reste est dans le .env, que la page n'a pas à
   réciter. Aucune clé n'arrive ici, /status n'en sert aucune. */
function oui(actif) {
  return actif ? "oui" : "non";
}

/* La ligne d'écoute, absente en boucle locale : la barre d'adresse le dit
   déjà. L'avertissement ne vise que l'absence de jeton, c'est alors la clé
   Albert qui est offerte à qui atteint le port. */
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

/* Le détail du spreader : le lissage, quand il est armé. */
function detailSpreader(config) {
  if (!config.spreader) {
    return null;
  }
  return config.lissage ? "lissage à " + config.lissage + " %" : "lissage coupé";
}

function afficherConfig(config, backend) {
  /* Le fichier lu situe la carte, il n'est pas un réglage de plus. */
  ecrire(document.getElementById("entete-config"), "innerHTML",
    "<b>config</b>: "
    + texte(config.fichier || "environnement, aucun .env chargé"));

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
  (config.spreader ? actifs : plus).push(
    ligne("info", "🪣", "spreader", oui(config.spreader), detailSpreader(config)));
  (config.flux ? actifs : plus).push(ligne("info", "🌊", "relais du flux", oui(config.flux)));
  (config.passthrough ? actifs : plus).push(
    ligne("info", "↪️", "passthrough", oui(config.passthrough)));
  (config.prefixe_modeles ? actifs : plus).push(
    ligne("info", "🏷️", "préfixe anthropic", oui(config.prefixe_modeles)));

  rendreEnGardantLesPlis(document.getElementById("config"),
    actifs.join("") + pliReglagesCoupes(plus));
}
