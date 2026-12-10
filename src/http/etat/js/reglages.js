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

function lignesRetry(etat) {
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
  return html;
}

function noteRetry(reprisesCoupees) {
  if (reprisesCoupees === 0) {
    return "Le proxy n'a jamais eu à demander au client de ne pas relancer.";
  }
  return nombre(reprisesCoupees) + " réponse(s) portant x-should-retry: false, soit autant d'échecs "
    + "que le proxy a tranchés lui-même pour éviter une seconde boucle de reprise.";
}

function afficherRetry(etat) {
  const html = lignesRetry(etat);

  /* Rien à signaler, pas de carte. Un 429, un cooldown ou une erreur rendue la
     font revenir d'elle-même. */
  const carte = document.getElementById("carte-retry");
  carte.hidden = html === "" && etat.reprises_coupees === 0;
  if (carte.hidden) {
    return;
  }

  ecrire(document.getElementById("retry"), "innerHTML",
         html || vide("Aucun refus d'Albert, aucune erreur renvoyée au client."));
  ecrire(document.getElementById("note-retry"), "textContent", noteRetry(etat.reprises_coupees));
}

/* Messages transmis pour 100 reçus. Pas de " %" sur la valeur : le libellé
   dit déjà "pour 100". */
function ligneExpansion(expansion) {
  if (expansion === null) {
    return "";
  }
  if (expansion > 100) {
    return ligne("warn", "INFO", "messages transmis pour 100 reçus", String(expansion),
                 "tours ajoutés par la traduction");
  }
  return ligne("info", "INFO", "messages transmis pour 100 reçus", String(expansion), null);
}

/* La fidélité, l'expansion, les motifs d'arrêt et ce qui s'est perdu. */
function lignesTraduction(etat) {
  const fidele = etat.fidelite_pct === 100;
  const niveau = fidele ? "ok" : "warn";
  const marque = fidele ? "INFO" : "WARN";
  let html = ligne(niveau, marque,
                   "passes sans aucune perte",
                   etat.fidelite_pct + " %",
                   nombre(etat.passes_traduction) + " passe(s)");

  html += ligneExpansion(etat.expansion_messages_pct);

  html += etat.stop_reasons.map(function (arret) {
    const tronque = arret.nom === "max_tokens";
    const niveau = tronque ? "err" : "ok";
    const marque = tronque ? "✂️" : "🏁";
    return ligne(niveau, marque,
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
    ecrire(note, "textContent", "Aucun renoncement : tout ce que le client a envoyé est parvenu à Albert "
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
    ligne("info", "✂", "plafond max_tokens", config.plafond_max_tokens + " jetons"),
    ligne("info", "💾", "compteurs",
          config.etat_persistant ? "conservés au redémarrage"
                                 : "remis à zéro à chaque démarrage"),
  ];
  const plus = [];

  const ecoute = ligneEcoute(config);
  if (ecoute) {
    actifs.unshift(ecoute);
  }
  rangerInterrupteurs(config, backend, actifs, plus);

  ecrire(document.getElementById("config"), "innerHTML",
    actifs.join("") + pliReglagesCoupes(plus));
}

/* Chaque interrupteur va dans les réglages actifs ou sous le pli des coupés. */
function rangerInterrupteurs(config, backend, actifs, coupes) {
  function ranger(allume, ligneReglage) {
    if (allume) {
      actifs.push(ligneReglage);
    } else {
      coupes.push(ligneReglage);
    }
  }

  const detailReprise = backend.retry_actif
    ? "puis toutes les " + config.reprise_panne_secs + " s sur panne"
    : null;
  ranger(backend.retry_actif,
         ligne("info", "🛡️", "reprise 429", oui(backend.retry_actif), detailReprise));
  ranger(config.spreader,
         ligne("info", "🪣", "spreader", oui(config.spreader), detailSpreader(config)));
  ranger(config.flux, ligne("info", "🌊", "relais du flux", oui(config.flux)));
  ranger(config.passthrough, ligne("info", "↪️", "passthrough", oui(config.passthrough)));
  ranger(config.prefixe_modeles,
         ligne("info", "🏷️", "préfixe anthropic", oui(config.prefixe_modeles)));
  ranger(config.correction_appels_texte,
         ligne("info", "🔧", "appels d'outil écrits dans le texte",
               config.correction_appels_texte ? "convertis" : "laissés"));
  ranger(config.retrait_tool_calls_vides,
         ligne("info", "🧹", "tool_calls vides",
               config.retrait_tool_calls_vides ? "retirés" : "laissés"));
  ranger(config.tool_call_id_rewrite,
         ligne("info", "🆔", "identifiants d'appel d'outil",
               config.tool_call_id_rewrite ? "réécrits" : "laissés"));
  ranger(config.tool_user_bridge,
         ligne("info", "🌉", "tour assistant entre tool et user",
               config.tool_user_bridge ? "inséré" : "non"));
}
