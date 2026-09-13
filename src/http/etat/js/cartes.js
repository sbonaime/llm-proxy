/* Trois cartes qui comptent des appels : clients, corrections, endpoints. */

/* Les mêmes appels rangés par client : deux agents sur un seul modèle sont
   indiscernables sur la carte du dessus. Pas de latences ici, la lenteur vient
   du modèle : cette carte ne garde que ce qu'elle est seule à savoir, la part
   du quota et les corrections demandées. */
function afficherClients(clients) {
  const cible = document.getElementById("clients");
  if (clients.length === 0) {
    ecrire(cible, "innerHTML", vide(phrase("Aucun appel " + libelleDepuis)));
    return;
  }
  ecrire(cible, "innerHTML", clients.map(function (client) {
    /* Toujours affiché, même à zéro : zéro est une réponse. Le 🔧 tient lieu
       d'unité, le mot en toutes lettres prenait le tiers de la ligne. */
    const complements = ["🔧 " + nombre(client.corrections)];
    if (client.jetons_entree_minute > 0) {
      complements.push(jetonsMinute(client.jetons_entree_minute));
    }
    /* Chaque nombre porte son glyphe, faute de quoi trois entiers se suivent
       sans que rien ne dise lequel compte quoi. */
    return ligne("ok", "🔌", client.client, "📥 " + nombre(client.requetes),
                 complements.join(" · ") || null, client.client);
  }).join(""));
}

/* La phrase sous la carte : ce que le correcteur dominant évite et sous
   quelle forme. L'échec n'est affirmé que pour les corrections qu'Albert
   sanctionne d'un 400 ; pour les autres, la réponse serait repartie vers le
   client, gênante seulement s'il exploite les outils. */
function noteCorrections(dominante, part) {
  const consequence = REJET_ALBERT.indexOf(dominante.nom) >= 0
    ? "Albert aurait refusé environ " + part + " % des requêtes en 400."
    : "environ " + part + " % des échanges seraient repartis vers le client en "
      + "l'état, exploitables ou non selon l'usage qu'il fait des outils.";
  return 'Sans "' + dominante.nom + '", ' + consequence
    + " Un correcteur qui ne se déclenche plus peut être envisagé au retrait.";
}

function afficherCorrections(etat) {
  const cible = document.getElementById("corrections");
  const note = document.getElementById("note-corrections");
  /* Dénominateur : les requêtes préparées pour Albert, abouties ou non. Le
     compte des appels aboutis donnait un taux au-dessus de 100 %, les
     corrections de requête s'appliquant avant l'envoi. */
  const requetes = etat.requetes_traitees;

  if (etat.corrections.length === 0) {
    ecrire(cible, "innerHTML", vide("Aucune correction : Albert répond conforme et les requêtes passent telles quelles."));
    ecrire(note, "textContent", "");
    return;
  }

  ecrire(cible, "innerHTML", etat.corrections.map(function (correction) {
    const taux = requetes > 0
      ? Math.round((correction.total / requetes) * 100) + " %"
      : "";
    const niveau = correction.nom === "arguments_json_irreparables" ? "err" : "warn";
    return ligne(niveau, ICONE_CORRECTION[correction.nom] || "🔧", correction.nom,
                 nombre(correction.total),
                 [taux, anciennete(correction.derniere_il_y_a_secs)].filter(Boolean).join(" · "));
  }).join(""));

  const dominante = etat.corrections[0];
  const part = requetes > 0 ? Math.round((dominante.total / requetes) * 100) : 0;
  ecrire(note, "textContent", noteCorrections(dominante, part));
}

function afficherEndpoints(endpoints) {
  const cible = document.getElementById("endpoints");
  ecrire(cible, "innerHTML", endpoints.length === 0
    ? vide("Aucune requête reçue.")
    : endpoints.map(function (endpoint) {
        return ligne("info", ICONE_ENDPOINT[endpoint.nom] || "📥", endpoint.nom,
                     nombre(endpoint.total), anciennete(endpoint.derniere_il_y_a_secs));
      }).join(""));
}
