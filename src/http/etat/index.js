// Repli quand le proxy ne connaît aucun plafond : la valeur la plus répandue
// chez Albert. Priment sur elle la table nommée, puis le relevé du compte.
const QUOTA_DEFAUT = 246000;
let LIMITES = {};
let PLAFOND_COMPTE = null;

function plafond(modele) {
  return LIMITES[modele] || PLAFOND_COMPTE || QUOTA_DEFAUT;
}

/* Icônes reprises du journal du proxy : une ligne de la page se reconnaît à la
   même chose qu'une ligne de `journalctl`. */
const ICONE_CORRECTION = {
  tool_calls_xml: "🔧", tool_calls_crochets: "🔧", tool_choice_auto_ajoute: "🔧",
  identifiants_raccourcis: "🔧", noms_outils_ecartes: "🧹",
  tool_calls_vides_retires: "🧹", outils_vides_retires: "🧹",
  tool_choice_orphelin_retire: "🧹", arguments_json_repares: "🩹",
  tour_assistant_insere: "🩹", system_replie: "🩹",
  arguments_json_irreparables: "⚠️"
};

/* Corrections dont l'absence fait échouer la requête : Albert la refuse en 400.
   Les autres seraient reparties vers le client sans erreur HTTP, gênantes pour
   lui seulement s'il appelle des outils. Les confondre créditerait le proxy
   d'échecs qui n'auraient peut-être pas eu lieu.

   Une étiquette absente de cette liste compte comme simple redressement : une
   correction ajoutée plus tard revendiquera trop peu plutôt que trop. */
const REJET_ALBERT = [
  "outils_vides_retires",       // 400 "`tools` must not be an empty array"
  "tool_choice_orphelin_retire", // 400 "When using `tool_choice`, `tools` must be set"
  "tour_assistant_insere",      // 400 "Unexpected role 'user' after role 'tool'"
  "system_replie",              // 400 "Unexpected role 'system' after role 'assistant'"
  "tool_calls_vides_retires",   // `tool_calls: []`, refusé par Albert
  "identifiants_raccourcis"     // identifiant de tool call au-delà de la limite Albert
];

/* Le proxy a échoué lui aussi : ne compte d'aucun côté. */
const ECHEC_PROXY = ["arguments_json_irreparables"];

const ICONE_ENDPOINT = {
  "/v1/messages": "📥", "/v1/chat/completions": "📥",
  "/v1/messages/count_tokens": "🔢", "/v1/models": "📚",
  "/api/v1/models": "📚"
};

/* Poids optique de chaque glyphe, pour la classe CSS qui le corrige. Les
   absents sont de poids moyen, qui sert de référence. */
const POIDS = {
  "🛑": "plein", "❌": "plein", "🛟": "plein",
  "🔧": "fin", "🧹": "fin", "🩹": "fin", "✂️": "fin", "🗑️": "fin", "🔀": "fin",
  "〰️": "fin"
};

function texte(valeur) {
  return String(valeur).replace(/[&<>"]/g, function (c) {
    return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c];
  });
}

function nombre(n) { return n.toLocaleString("fr-FR"); }

function duree(secondes) {
  const j = Math.floor(secondes / 86400);
  const h = Math.floor((secondes % 86400) / 3600);
  const m = Math.floor((secondes % 3600) / 60);
  const s = secondes % 60;
  if (j > 0) { return j + " j " + h + " h"; }
  if (h > 0) { return h + " h " + m + " min"; }
  if (m > 0) { return m + " min " + s + " s"; }
  return s + " s";
}

function secondes(ms) {
  return ms >= 1000 ? (ms / 1000).toFixed(1) + " s" : ms + " ms";
}

function anciennete(s) { return s === null ? "jamais" : "il y a " + duree(s); }

/* Une ligne de journal : niveau ou icône, clé, valeur, complément.
   Un mot de niveau est en capitales latines ; tout le reste est une icône et
   reçoit la colonne étroite.

   `titre` pose une infobulle sur le libellé, pour ce qui mérite d'être
   consultable sans encombrer la ligne. Elle est marquée `data-fixe` afin que
   la pose automatique sur les textes coupés ne vienne pas l'effacer. */
function ligne(niveau, marque, cle, valeur, suffixe, titre) {
  const mot = /^[A-Z]+$/.test(marque);
  const classe = mot ? "" : " icone " + (POIDS[marque] || "moyen");
  const bulle = titre ? ' data-fixe title="' + texte(titre) + '"' : "";
  return '<div class="ligne">'
    + '<span class="niv ' + niveau + classe + '">' + marque + "</span>"
    + '<span class="cle"' + bulle + ">" + texte(cle) + "</span>"
    + '<span class="val">' + valeur + "</span>"
    + (suffixe ? '<span class="suffixe">' + suffixe + "</span>" : "")
    + "</div>";
}

function vide(message) { return '<p class="rien">' + texte(message) + "</p>"; }

/* Consommation d'un client sur la minute. Au-delà de dix mille, le millier est
   une précision inutile pour comparer deux agents, et « 52 683 » ronge la ligne :
   on passe au kilojeton. Le quota, lui, garde ses chiffres exacts, une marge
   restante s'y comptant à l'appel près. */
function jetonsMinute(n) {
  return n >= 10000
    ? Math.round(n / 1000) + " kj/min"
    : nombre(n) + " j/min";
}

function somme(compteurs) {
  return compteurs.reduce(function (total, c) { return total + c.total; }, 0);
}

function chaleur(part) {
  if (part >= 85) { return "chaud"; }
  if (part >= 60) { return "tiede"; }
  return "";
}

/* Carte de tête : le modèle le plus sollicité de la dernière minute, celui
   qui décide si la session va au mur. */
function afficherQuota(modeles) {
  const entete = document.getElementById("entete-quota");
  const corps = document.getElementById("quota");
  const verdict = document.getElementById("verdict");

  const actifs = modeles.filter(function (m) { return m.jetons_entree_minute > 0; });
  if (actifs.length === 0) {
    // La carte garde sa structure au repos : réduite à une phrase, elle
    // donnait l'impression d'une page cassée alors que le silence est
    // l'état normal entre deux sessions.
    entete.innerHTML = "<b>quota</b>: fenêtre glissante de 60 s";
    corps.innerHTML =
      ligne("ok", "INFO", "jetons d'entrée / " + nombre(QUOTA_DEFAUT),
            '<span class="saturation">0 %</span>')
      + '<span class="barre"><span style="width:0%"></span></span>'
      + ligne("info", "INFO", "consommé sur la minute", "0", "aucun appel")
      + ligne("info", "INFO", "marge restante", nombre(QUOTA_DEFAUT));
    verdict.textContent = "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
    return;
  }

  // Une ligne par modèle actif : le quota d'Albert se compte par modèle, et
  // n'en montrer qu'un masquait le second quand deux tournaient ensemble.
  actifs.sort(function (a, b) { return b.jetons_entree_minute - a.jetons_entree_minute; });

  // Plafond dans l'en-tête s'il vaut pour tous, sinon dans chaque ligne.
  const communs = actifs.every(function (m) {
    return plafond(m.modele) === plafond(actifs[0].modele);
  });

  entete.innerHTML = "<b>quota</b>"
    + (actifs.length === 1 ? "{" + texte(actifs[0].modele) + "}" : "")
    + ": fenêtre glissante de 60 s, jetons d'entrée"
    + (communs ? " / " + nombre(plafond(actifs[0].modele)) : "");

  corps.innerHTML = actifs.map(function (m) {
    const limite = plafond(m.modele);
    const part = Math.round((m.jetons_entree_minute / limite) * 100);
    const marge = Math.max(0, limite - m.jetons_entree_minute);
    const taille = m.requetes_minute > 0
      ? Math.round(m.jetons_entree_minute / m.requetes_minute)
      : 0;
    const niveau = part >= 85 ? "err" : part >= 60 ? "warn" : "info";
    const etiquette = part >= 85 ? "ERROR" : part >= 60 ? "WARN" : "INFO";

    // La projection en nombre d'appels restants n'a d'intérêt qu'une fois la
    // marge entamée : plus bas, elle allonge la ligne pour rien.
    const details = [nombre(m.jetons_entree_minute) + " jetons"
                       + (communs ? "" : " / " + nombre(limite)),
                     nombre(m.requetes_minute) + " appel(s)"];
    if (part >= 60 && taille > 0) {
      details.push("marge " + nombre(marge)
                   + " ≈ " + Math.floor(marge / taille) + " appel(s)");
    } else {
      details.push("marge " + nombre(marge));
    }

    return ligne(niveau, etiquette, m.modele,
                 '<span class="saturation ' + chaleur(part) + '">' + part + " %</span>",
                 details.join(" · "), m.modele)
      + '<span class="barre"><span class="' + chaleur(part)
        + '" style="width:' + Math.min(100, part) + '%"></span></span>';
  }).join("");

  // Verdict porté par le modèle le plus chargé, celui qui touchera le quota
  // en premier.
  const part = Math.round((actifs[0].jetons_entree_minute / plafond(actifs[0].modele)) * 100);

  if (part >= 85) {
    verdict.innerHTML = '<span class="niv err">🛑'
      + "</span> La prochaine requête de taille comparable franchit le quota : Albert répondra 429.";
  } else if (part >= 60) {
    verdict.innerHTML = '<span class="niv warn">⚠️'
      + "</span> Au rythme actuel, la marge se referme avant la fin de la minute.";
  } else {
    verdict.innerHTML = (PLAFOND_COMPTE || Object.keys(LIMITES).length > 0)
      ? "Plafonds appliqués par le proxy, relevés sur le compte Albert."
      : "Repère indicatif : 246 000 jetons par minute sur DeepSeek-V4-Flash. Les autres modèles ont leurs propres limites.";
  }
}

/* Deux façons d'être pénible, deux signes.

   Ralenti (🐢) : le débit de la minute passe sous la moitié de l'ordinaire du
   modèle. Seuil relatif, jamais absolu : 5 jetons/s ne veut pas dire la même
   chose pour un modèle qui en fait 47 d'habitude.

   Irrégulier (〰️) : la moyenne tient, mais l'appel le plus lent débite trois
   fois moins. Une session agentique attend chaque réponse, pas la moyenne. */
function ralenti(m) {
  return m.debit_minute !== null && m.debit_habituel !== null
    && m.debit_minute * 2 < m.debit_habituel;
}

/* Abrégé sur la ligne, où la place manque ; en toutes lettres dans la note, qui
   est une phrase. Pas « tps » : en français on y lit « temps », juste à côté des
   latences p50 et p95, qui en sont.

   Le débit est calculé en entier : sous un jeton par seconde il tombe à zéro,
   ce qui se lisait « 0 jetons/s », comme si le modèle ne répondait plus. */
function debitTexte(n) {
  return n === 0 ? "moins de 1 j/s" : n + " j/s";
}

function debitPhrase(n) {
  return n === 0 ? "moins de 1 jeton/s" : n + " jetons/s";
}

function irregulier(m) {
  return !ralenti(m) && m.debit_creux !== null && m.debit_minute !== null
    && m.requetes_minute >= 3 && m.debit_creux * 3 <= m.debit_minute;
}

function afficherModeles(modeles) {
  const cible = document.getElementById("modeles");
  const note = document.getElementById("note-modeles");
  if (modeles.length === 0) {
    cible.innerHTML = vide("Aucun appel depuis le démarrage.");
    note.textContent = "";
    return;
  }
  cible.innerHTML = modeles.map(function (m) {
    const complements = [];
    // Le débit avant les latences : c'est lui qui distingue une réponse lente
    // d'une réponse longue, et la lenteur d'Albert se lit là en premier.
    // La ligne porte le chiffre, la note sous la carte porte la comparaison :
    // « au lieu de N » y répétait ce que la note dit déjà, et poussait le nom
    // du modèle sous son plancher lisible.
    if (m.debit_minute !== null) {
      const chiffre = debitTexte(m.debit_minute);
      if (ralenti(m)) {
        complements.push('<span class="saturation chaud">' + chiffre + "</span>");
      } else if (irregulier(m)) {
        complements.push(chiffre + ', <span class="saturation tiede">creux '
                         + debitTexte(m.debit_creux) + "</span>");
      } else {
        complements.push(chiffre);
      }
    }
    // Le p95 seul : depuis que le débit est là, la médiane dit la même chose que
    // lui, alors que le pire cas est ce qu'une session agentique subit vraiment.
    // Les deux centiles restent dans /status.
    if (m.latence_p95_ms !== null) {
      complements.push("p95 " + secondes(m.latence_p95_ms));
    }
    // Un pic à zéro n'apprend rien et prend la place du nom du modèle.
    if (m.pic_contexte_pct) {
      complements.push("ctx " + m.pic_contexte_pct + " %");
    }
    // La valeur ne répète pas « appels » : l'en-tête de la carte le dit, et ces
    // deux mots par ligne se prenaient sur le nom du modèle.
    const alerte = ralenti(m) || irregulier(m);
    return ligne(alerte ? "warn" : "ok", ralenti(m) ? "🐢" : irregulier(m) ? "〰️" : "📊",
                 m.modele, nombre(m.requetes),
                 complements.join(" · ") || null);
  }).join("");

  const ennuis = modeles.filter(function (m) { return ralenti(m) || irregulier(m); });
  note.textContent = ennuis.length === 0
    ? ""
    : ennuis.map(function (m) {
        return ralenti(m)
          ? m.modele + " débite " + debitPhrase(m.debit_minute) + " contre "
            + m.debit_habituel + " d'ordinaire"
          : m.modele + " est irrégulier, jusqu'à " + debitPhrase(m.debit_creux) + " sur un appel";
      }).join(", ") + ". Cela vient d'Albert : le proxy relaie au fil de l'eau, "
      + "il n'ajoute rien à cette attente.";
}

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
    // Toujours affiché, même à zéro : c'est la ligne qui dit à un client ce que
    // le proxy lui apporte, et zéro est une réponse.
    // Le 🔧 tient lieu d'unité : c'est déjà la marque des corrections dans la
    // carte pipeline, et l'en-tête de celle-ci les annonce. Écrit en toutes
    // lettres, le mot prenait le tiers de la ligne.
    const complements = ["🔧 " + nombre(c.corrections)];
    if (c.jetons_entree_minute > 0) {
      complements.push(jetonsMinute(c.jetons_entree_minute));
    }
    // Chaque nombre porte son glyphe, faute de quoi trois entiers se suivent
    // sans que rien ne dise lequel compte quoi. 📥 est déjà la requête reçue
    // dans la carte http, 🔧 la correction dans la carte pipeline.
    return ligne("ok", "🔌", c.client, "📥 " + nombre(c.requetes),
                 complements.join(" · ") || null, c.client);
  }).join("");
}

function afficherCorrections(etat) {
  const cible = document.getElementById("corrections");
  const note = document.getElementById("note-corrections");
  // Dénominateur : les requêtes préparées pour Albert, abouties ou non. Le
  // compte des appels aboutis donnait un taux au-dessus de 100 %, les
  // corrections de requête s'appliquant avant l'envoi.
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

  // L'échec n'est affirmé que pour les corrections qu'Albert sanctionne d'un
  // 400. Pour les autres, la requête serait passée et la réponse repartie vers
  // le client : elle n'aurait échoué que chez un client exploitant les outils,
  // ce que la page ne sait pas.
  const dominante = etat.corrections[0];
  const part = requetes > 0 ? Math.round((dominante.total / requetes) * 100) : 0;
  note.textContent = 'Sans "' + dominante.nom + '", '
    + (REJET_ALBERT.indexOf(dominante.nom) >= 0
        ? "Albert aurait refusé environ " + part + " % des requêtes en 400."
        : "environ " + part + " % des échanges seraient repartis vers le client en "
          + "l'état, exploitables ou non selon l'usage qu'il fait des outils.")
    + " Un correcteur qui ne se déclenche plus peut être envisagé au retrait.";
}

function afficherRetry(etat) {
  const cible = document.getElementById("retry");
  const note = document.getElementById("note-retry");
  let html = "";

  html += etat.refus_429.map(function (r) {
    return ligne("warn", "⚠️", "429 [" + r.nom + "]", nombre(r.total), anciennete(r.derniere_il_y_a_secs));
  }).join("");

  // Une seule information par ligne : quand un cooldown est armé, c'est lui
  // qui compte, l'icône et la couleur le nomment déjà. Sinon, c'est
  // l'ancienneté du dernier abandon.
  html += etat.throttle.map(function (t) {
    if (t.cooldown_restant_secs !== null) {
      return ligne("err", "🛑", t.modele, duree(t.cooldown_restant_secs), "de cooldown");
    }
    // Ni cooldown armé ni abandon : la ligne affichait « jamais · dernier
    // abandon », soit une bonne nouvelle écrite comme un avertissement. Le
    // compteur de 429 au-dessus dit déjà ce qu'il y a à savoir.
    if (t.dernier_abandon_il_y_a_secs === null) {
      return "";
    }
    return ligne("warn", "⚠️", t.modele,
                 anciennete(t.dernier_abandon_il_y_a_secs), "dernier abandon");
  }).join("");

  // Le statut ouvre le libellé : coupé par la fin, il resterait sinon
  // « renvoyé au clie… », sans le seul mot qui renseigne.
  html += etat.erreurs_client.map(function (e) {
    return ligne("err", "❌", e.nom + " renvoyé au client", nombre(e.total),
                 anciennete(e.derniere_il_y_a_secs));
  }).join("");

  // Même règle que pour la traduction : rien à signaler, pas de carte. Un 429,
  // un cooldown ou une erreur rendue la font revenir d'elle-même.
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

  // La carte quitte la grille tant qu'elle n'a rien à dire : sur un proxy qui
  // ne sert que /v1/chat/completions, elle occupait une place à répéter qu'il
  // ne s'était rien passé. Son apparition devient elle-même un signal.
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
    html += ligne(gonfle ? "warn" : "info", "INFO", "messages transmis pour 100 reçus",
                  etat.expansion_messages_pct + " %",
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
  document.getElementById("config").innerHTML = [
    ligne("info", "🌊", "relais du flux", oui(config.flux)),
    ligne("info", "🏷️", "préfixe anthropic", oui(config.prefixe_modeles)),
    ligne("info", "🛡️", "reprise 429", oui(backend.retry_actif)),
    ligne("info", "↪️", "passthrough", oui(config.passthrough)),
    ligne("info", "🎚️", "repli par défaut", texte(config.repli_defaut),
          "raisonnement " + texte(config.raisonnement)),
    ligne("info", "⏱️", "délai Albert", config.timeout_secs + " s"),
  ].join("");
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

function afficherFenetres(fenetres) {
  const cible = document.getElementById("fenetres");
  // Le nombre de modèles connus dans l'en-tête : la carte est repliée pour
  // l'essentiel, et c'est le chiffre qu'on vient y chercher.
  document.getElementById("entete-fenetres").innerHTML =
    fenetres.length + " <b>models</b>: fenêtres de contexte connues";
  if (fenetres.length === 0) {
    cible.innerHTML = vide("Table non chargée : Albert était injoignable au démarrage.");
    return;
  }

  // Seulement le nom et la fenêtre en en-tête : les noms partagent onze
  // caractères de préfixe et se tronquaient en « openweight-co… ». Les autres
  // noms vont dans le pli, l'infobulle précédente se dérobant au curseur et ne
  // laissant rien copier.
  function ligneFenetre(f) {
    const entete = ligne("ok", "📊", f.modele, nombre(f.fenetre));
    if (f.autres_noms.length === 0) { return entete; }
    return '<details class="modele" data-cle="' + texte(f.modele) + '">'
      + "<summary>" + entete + "</summary>"
      + f.autres_noms.map(function (nom) {
          return '<div class="alias">' + texte(nom) + "</div>";
        }).join("")
      + "</details>";
  }

  // La liste arrive déjà triée par fenêtre décroissante.
  const reste = fenetres.slice(FENETRES_VISIBLES);
  rendreEnGardantLesPlis(cible,
    fenetres.slice(0, FENETRES_VISIBLES).map(ligneFenetre).join("")
    + (reste.length === 0
        ? ""
        : '<details data-cle="reste"><summary>… ' + reste.length + " modèles plus étroits</summary>"
          + reste.map(ligneFenetre).join("") + "</details>"));
}

/* Répond à « je branche mon agent en direct et tout va bien » : la carte mesure
   ce que ce direct aurait coûté sur le trafic écoulé.

   Quatre lignes, quatre raisons distinctes, dont une seule s'éteint si Albert
   s'améliore. Un chiffre unique dirait « utile » sans dire pourquoi. Et quand
   les quatre sont à zéro, la carte l'écrit : c'est ce qui la rend crédible le
   reste du temps. */
function afficherBilan(etat) {
  const cible = document.getElementById("bilan");
  const note = document.getElementById("note-bilan");
  const requetes = etat.requetes_traitees;

  if (requetes === 0) {
    cible.innerHTML = vide("Aucune requête traitée : rien à comparer au branchement direct.");
    note.textContent = "";
    return;
  }

  // Deux comptes, deux niveaux de certitude (voir REJET_ALBERT). Des
  // interventions, et non des requêtes : une même requête peut en demander
  // plusieurs, à l'aller comme au retour.
  const rejets = somme(etat.corrections.filter(function (c) {
    return REJET_ALBERT.indexOf(c.nom) >= 0;
  }));
  const redresses = somme(etat.corrections.filter(function (c) {
    return REJET_ALBERT.indexOf(c.nom) < 0 && ECHEC_PROXY.indexOf(c.nom) < 0;
  }));

  // Évènements 429, et non requêtes : une seule peut en essuyer plusieurs avant
  // de passer. Ceux que le proxy a fini par rendre au client sont ses échecs,
  // ils se retranchent de ce qu'il a encaissé pour de bon.
  const refus = somme(etat.refus_429);
  const rendus = etat.erreurs_client.reduce(function (total, e) {
    return e.nom === "429" ? total + e.total : total;
  }, 0);
  const encaisses = Math.max(0, refus - rendus);

  const detail429 = refus === 0
    ? "aucun refus essuyé"
    : "sur " + nombre(refus) + " essuyé(s)"
      + (rendus > 0 ? ", " + nombre(rendus) + " rendu(s) au client" : "");

  cible.innerHTML =
    ligne(rejets > 0 ? "ok" : "info", "🩹", "rejets évités", nombre(rejets),
          "requêtes refusées en 400")
    + ligne(redresses > 0 ? "warn" : "info", "🔧", "redressements", nombre(redresses),
            "sorties inexploitables")
    + ligne(encaisses > 0 ? "ok" : "info", "🛟", "résilience 429", nombre(encaisses),
            detail429)
    + ligne(etat.passes_traduction > 0 ? "ok" : "info", "🔀", "traduction",
            nombre(etat.passes_traduction), "passes Anthropic ↔ OpenAI");

  note.textContent = verdict(rejets, redresses, encaisses, etat.passes_traduction,
                             requetes, etat.fonctionne_depuis_secs);
}

/* La phrase que l'on lit une fois par mois, quand la question devient « faut-il
   encore ce proxy ». Au conditionnel passé, seule forme qui réponde à quelqu'un
   pour qui tout marche déjà. */
function verdict(rejets, redresses, encaisses, passes, requetes, secondes) {
  // Ce qui aurait échoué à coup sûr : Albert refuse ces requêtes en 400, et un
  // client Anthropic ne trouve aucun endpoint en face.
  const certains = [];
  if (rejets > 0) { certains.push(nombre(rejets) + " requêtes refusées en 400"); }
  if (encaisses > 0) { certains.push(nombre(encaisses) + " refus 429 pour le client"); }
  // Des passes, pas des échanges : une requête aboutie en produit deux.
  if (passes > 0) { certains.push("aucun échange /v1/messages (" + nombre(passes) + " passes)"); }

  const entete = "Sur " + duree(secondes) + " et " + nombre(requetes) + " requêtes, ";
  if (certains.length === 0 && redresses === 0) {
    return entete + "un branchement direct aurait fait aussi bien.";
  }

  const phrases = [];
  if (certains.length > 0) { phrases.push(certains.join(", ") + "."); }
  // Celles-là seraient reparties sans erreur HTTP : l'échec dépend de l'usage
  // que le client fait des outils, ce que la page ne sait pas.
  if (redresses > 0) {
    phrases.push(nombre(redresses) + " réponses bancales, gênantes pour un client à outils.");
  }
  phrases.push(rejets + redresses > 0
    ? "Seules les corrections s'éteindront si Albert s'améliore."
    : "Rien à corriger : tout tient aux quotas et aux formats.");

  return entete + "en direct : " + phrases.join(" ");
}

/* Pose une infobulle sur les seuls libellés que le CSS a coupés.
   La troncature dépend de la largeur de la carte : le calcul est donc refait
   à chaque relevé et à chaque redimensionnement, et l'attribut est retiré dès
   que le libellé redevient entier, pour ne pas laisser d'infobulle redondante.
   Le texte complet reste dans le DOM en toutes circonstances : les lecteurs
   d'écran l'annoncent déjà, seul l'affichage était amputé. */
function marquerTronques() {
  const textes = document.querySelectorAll(".ligne .cle:not([data-fixe]), .ligne .suffixe");
  for (const texte of textes) {
    if (texte.scrollWidth > texte.clientWidth) {
      texte.title = texte.textContent;
    } else {
      texte.removeAttribute("title");
    }
  }
}

function afficher(etat) {
  // Nom de l'instance (PROXY_NOM) : il titre la page plutôt que de s'y
  // ajouter, un onglet tronquant par la droite. Sans lui, deux proxys ouverts
  // côte à côte portent le même titre et ne se distinguent pas.
  if (etat.proxy.nom) {
    document.title = etat.proxy.nom;
    document.querySelector(".titre").textContent = etat.proxy.nom;
  }

  document.getElementById("meta").textContent =
    "uptime " + duree(etat.fonctionne_depuis_secs)
    + " · " + etat.backend.url
    + " · reprise 429 " + (etat.backend.retry_actif ? "active" : "inactive");

  const pouls = document.getElementById("pouls");
  pouls.className = "pouls";
  pouls.textContent = "● relevé à l'instant";

  LIMITES = etat.tpm_limites || {};
  PLAFOND_COMPTE = etat.tpm_defaut || null;
  afficherQuota(etat.modeles);
  afficherModeles(etat.modeles);
  afficherClients(etat.clients);
  afficherCorrections(etat);
  afficherTraduction(etat);
  afficherRetry(etat);
  afficherEndpoints(etat.endpoints);
  afficherFenetres(etat.fenetres_contexte);
  afficherConfig(etat.config, etat.backend);
  afficherBilan(etat);
  marquerTronques();
}

function rafraichir() {
  fetch("/status")
    .then(function (r) { return r.json(); })
    .then(afficher)
    .catch(function () {
      const pouls = document.getElementById("pouls");
      pouls.className = "pouls perdu";
      pouls.textContent = "● proxy injoignable";
    });
}

rafraichir();
setInterval(rafraichir, 5000);
// Une fenêtre rétrécie coupe des libellés jusque-là entiers, et l'inverse.
window.addEventListener("resize", marquerTronques);
