// Carte de bilan : ce qu'un branchement direct aurait coûté.

/* Répond à "je branche mon agent en direct et tout va bien" : la carte mesure
   ce que ce direct aurait coûté sur le trafic écoulé.

   Quatre lignes, quatre raisons distinctes, dont une seule dépend du modèle
   servi. Un chiffre unique dirait "utile" sans dire pourquoi. Et quand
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

  // Sans refus rendu au client, `encaisses` égale `refus` : répéter le nombre
  // en dénominateur ne dirait rien de plus que la valeur déjà affichée.
  const detail429 = refus === 0
    ? "aucun refus essuyé"
    : rendus === 0
      ? "tous encaissés"
      : "sur " + nombre(refus) + " essuyé(s), " + nombre(rendus) + " rendu(s) au client";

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

/* La phrase que l'on lit une fois par mois, quand la question devient "faut-il
   encore ce proxy". Au conditionnel passé, seule forme qui réponde à quelqu'un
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
    phrases.push(nombre(redresses) + " réponses à redresser, gênantes pour un client à outils.");
  }
  phrases.push(rejets + redresses > 0
    ? "Seules les corrections dépendent du modèle servi ; les quotas et la traduction restent."
    : "Rien à corriger : tout tient aux quotas et aux formats.");

  return entete + "en direct : " + phrases.join(" ");
}
