// Quota par minute annoncé pour DeepSeek-V4-Flash, retenu comme repère.
// Les autres modèles ont leurs propres limites : la jauge ne vaut donc que
// comme ordre de grandeur, ce que le commentaire de la carte rappelle.
const QUOTA_MINUTE = 246000;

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

const ICONE_ENDPOINT = {
  "/v1/messages": "📥", "/v1/chat/completions": "📥",
  "/v1/messages/count_tokens": "🔢", "/v1/models": "📚",
  "/api/v1/models": "📚"
};

/* Poids optique de chaque glyphe, pour la classe CSS qui le corrige. Les
   absents sont de poids moyen, qui sert de référence. */
const POIDS = {
  "🛑": "plein", "❌": "plein",
  "🔧": "fin", "🧹": "fin", "🩹": "fin", "✂️": "fin", "🗑️": "fin"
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
      ligne("ok", "INFO", "jetons d'entrée / " + nombre(QUOTA_MINUTE),
            '<span class="saturation">0 %</span>')
      + '<span class="barre"><span style="width:0%"></span></span>'
      + ligne("info", "INFO", "consommé sur la minute", "0", "aucun appel")
      + ligne("info", "INFO", "marge restante", nombre(QUOTA_MINUTE));
    verdict.textContent = "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
    return;
  }

  // Une ligne par modèle actif : le quota d'Albert se compte par modèle, et
  // n'en montrer qu'un masquait le second quand deux tournaient ensemble.
  actifs.sort(function (a, b) { return b.jetons_entree_minute - a.jetons_entree_minute; });

  entete.innerHTML = "<b>quota</b>"
    + (actifs.length === 1 ? "{" + texte(actifs[0].modele) + "}" : "")
    + ": fenêtre glissante de 60 s, jetons d'entrée / " + nombre(QUOTA_MINUTE);

  corps.innerHTML = actifs.map(function (m) {
    const part = Math.round((m.jetons_entree_minute / QUOTA_MINUTE) * 100);
    const marge = Math.max(0, QUOTA_MINUTE - m.jetons_entree_minute);
    const taille = m.requetes_minute > 0
      ? Math.round(m.jetons_entree_minute / m.requetes_minute)
      : 0;
    const niveau = part >= 85 ? "err" : part >= 60 ? "warn" : "info";
    const etiquette = part >= 85 ? "ERROR" : part >= 60 ? "WARN" : "INFO";

    // La projection en nombre d'appels restants n'a d'intérêt qu'une fois la
    // marge entamée : plus bas, elle allonge la ligne pour rien.
    const details = [nombre(m.jetons_entree_minute) + " jetons",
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
  const part = Math.round((actifs[0].jetons_entree_minute / QUOTA_MINUTE) * 100);

  if (part >= 85) {
    verdict.innerHTML = '<span class="niv err">🛑'
      + "</span> La prochaine requête de taille comparable franchit le quota : Albert répondra 429.";
  } else if (part >= 60) {
    verdict.innerHTML = '<span class="niv warn">⚠️'
      + "</span> Au rythme actuel, la marge se referme avant la fin de la minute.";
  } else {
    verdict.innerHTML = "Repère indicatif : 246 000 jetons par minute sur DeepSeek-V4-Flash. Les autres modèles ont leurs propres limites.";
  }
}

function afficherModeles(modeles) {
  const cible = document.getElementById("modeles");
  if (modeles.length === 0) {
    cible.innerHTML = vide("Aucun appel depuis le démarrage.");
    return;
  }
  cible.innerHTML = modeles.map(function (m) {
    const complements = [];
    if (m.latence_p95_ms !== null) {
      complements.push("p50 " + secondes(m.latence_p50_ms) + " · p95 " + secondes(m.latence_p95_ms));
    }
    if (m.pic_contexte_pct !== null) {
      complements.push("pic ctx " + m.pic_contexte_pct + " %");
    }
    return ligne("ok", "📊", m.modele, nombre(m.requetes) + " appels",
                 complements.join(" · ") || null);
  }).join("");
}

// Les mêmes appels rangés par client : deux agents sur un seul modèle sont
// indiscernables sur la carte du dessus.
function afficherClients(clients) {
  const cible = document.getElementById("clients");
  if (clients.length === 0) {
    cible.innerHTML = vide("Aucun appel depuis le démarrage.");
    return;
  }
  cible.innerHTML = clients.map(function (c) {
    const complements = [];
    if (c.jetons_entree_minute > 0) {
      complements.push(nombre(c.jetons_entree_minute) + " jetons/min");
    }
    if (c.latence_p95_ms !== null) {
      complements.push("p50 " + secondes(c.latence_p50_ms) + " · p95 " + secondes(c.latence_p95_ms));
    }
    return ligne("ok", "🔌", c.client, nombre(c.requetes) + " appels",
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

  const dominante = etat.corrections[0];
  const part = requetes > 0 ? Math.round((dominante.total / requetes) * 100) : 0;
  note.textContent = 'Sans "' + dominante.nom + '", environ ' + part
    + " % des échanges auraient échoué. Un correcteur qui ne se déclenche plus peut être envisagé au retrait.";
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
    return ligne("warn", "⚠️", t.modele,
                 anciennete(t.dernier_abandon_il_y_a_secs), "dernier abandon");
  }).join("");

  // Le statut ouvre le libellé : coupé par la fin, il resterait sinon
  // « renvoyé au clie… », sans le seul mot qui renseigne.
  html += etat.erreurs_client.map(function (e) {
    return ligne("err", "❌", e.nom + " renvoyé au client", nombre(e.total),
                 anciennete(e.derniere_il_y_a_secs));
  }).join("");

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

  if (etat.passes_traduction === 0) {
    cible.innerHTML = vide("Aucune traduction : le trafic n'est pas passé par /v1/messages.");
    note.textContent = "";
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

function afficherFenetres(fenetres) {
  const cible = document.getElementById("fenetres");
  cible.innerHTML = fenetres.length === 0
    ? vide("Table non chargée : Albert était injoignable au démarrage.")
    : fenetres.map(function (f) {
        // La ligne ne porte que le nom et la fenêtre. Tout le reste attend au
        // survol : les noms de modèles partagent onze caractères de préfixe,
        // et le moindre complément les faisait tronquer en « openweight-co… »,
        // où plus rien ne distingue deux modèles.
        const bulle = f.autres_noms.length > 0
          ? "Ce modèle répond aussi à :\n" + f.autres_noms.join("\n")
          : null;
        return ligne("ok", "📊", f.modele, nombre(f.fenetre), null, bulle);
      }).join("");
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
    "v" + etat.proxy.version + " (" + etat.proxy.commit + ", " + etat.proxy.compile_le + ")"
    + " · uptime " + duree(etat.fonctionne_depuis_secs)
    + " · " + etat.backend.url
    + " · reprise 429 " + (etat.backend.retry_actif ? "active" : "inactive");

  const pouls = document.getElementById("pouls");
  pouls.className = "pouls";
  pouls.textContent = "● relevé à l'instant";

  afficherQuota(etat.modeles);
  afficherModeles(etat.modeles);
  afficherClients(etat.clients);
  afficherCorrections(etat);
  afficherTraduction(etat);
  afficherRetry(etat);
  afficherEndpoints(etat.endpoints);
  afficherFenetres(etat.fenetres_contexte);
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
