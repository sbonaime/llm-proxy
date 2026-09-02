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
  const tokenizer = somme(etat.corrections.filter(function (c) {
    return REJET_TOKENIZER.indexOf(c.nom) >= 0;
  }));
  const redresses = somme(etat.corrections.filter(function (c) {
    return REJET_ALBERT.indexOf(c.nom) < 0 && REJET_TOKENIZER.indexOf(c.nom) < 0
      && ECHEC_PROXY.indexOf(c.nom) < 0;
  }));

  // Évènements 429, et non requêtes : une seule peut en essuyer plusieurs avant
  // de passer. Ceux que le proxy a fini par rendre au client sont ses échecs,
  // ils se retranchent de ce qu'il a encaissé pour de bon.
  const refus = somme(etat.refus_429);
  const rendus = etat.erreurs_client.reduce(function (total, e) {
    return e.nom === "429" ? total + e.total : total;
  }, 0);
  const encaisses = Math.max(0, refus - rendus);

  // Le régulateur compte ses deux versants. Le portillon seul affichait zéro
  // pendant que le spreader travaillait : la carte disait "rien fait" là où le
  // lissage venait justement d'éviter que la fenêtre se remplisse.
  const c = etat.sluicer ? etat.sluicer.compteurs : { portillon: 0, spreader: 0 };
  const retenues = c.portillon + c.spreader;

  // Sans refus rendu au client, `encaisses` égale `refus` : répéter le nombre
  // en dénominateur ne dirait rien de plus que la valeur déjà affichée.
  const detail429 = refus === 0
    ? "aucun refus essuyé"
    : rendus === 0
      ? "tous encaissés"
      : "sur " + nombre(refus) + " essuyé(s), " + nombre(rendus) + " rendu(s) au client";

  // Classées par certitude décroissante de l'échec évité, la même échelle que
  // le verdict : d'abord ce qui aurait échoué à coup sûr sans le proxy, puis ce
  // dont l'échec dépend de l'usage, enfin ce qui n'évite qu'un risque.
  cible.innerHTML =
    // Certain : Albert refuse ces requêtes en 400.
    ligne(rejets > 0 ? "ok" : "info", "🩹", "rejets évités", nombre(rejets),
          "requêtes refusées en 400")
    // Certain : un client Anthropic ne trouve aucun endpoint en face.
    + ligne(etat.passes_traduction > 0 ? "ok" : "info", "🔀", "traduction",
            nombre(etat.passes_traduction), "passes Anthropic ↔ OpenAI")
    // Certain : ces refus ont eu lieu et le client ne les a pas vus.
    + ligne(encaisses > 0 ? "ok" : "info", "🛟", "résilience 429", nombre(encaisses),
            detail429)
    // Probable : refusé par le tokenizer Mistral, accepté par les autres. La
    // correction part quand même, le proxy ne sait pas qui la sert.
    + ligne(tokenizer > 0 ? "warn" : "info", "🧩", "adaptations tokenizer", nombre(tokenizer),
            "utiles sur openweight-medium et -small seulement")
    // Probable : la sortie repart sans erreur HTTP, l'échec dépend de l'usage
    // que le client fait des outils.
    + ligne(redresses > 0 ? "warn" : "info", "🔧", "redressements", nombre(redresses),
            "sorties inexploitables")
    // Possible : une retenue est un refus probablement évité, pas un refus
    // prouvé évité. Les chiffres côte à côte, sans conclure.
    + ligne(retenues > 0 ? "ok" : "info", "⏳", "régulation débit", nombre(retenues),
            detailRegulation(c) + (refus === 0
              ? ", aucun refus essuyé"
              : ", " + nombre(refus) + " refus essuyé(s)"));

  note.textContent = verdict(rejets, redresses, encaisses, etat.passes_traduction,
                             requetes, etat.fonctionne_depuis_secs, retenues, refus);
}

/* Le détail des deux versants, seulement quand ils ont tous deux travaillé :
   avec un seul, "1 lissages, 0 avant envoi" répétait la valeur déjà affichée. */
function detailRegulation(c) {
  if (c.portillon + c.spreader === 0) {
    return "aucune retenue";
  }
  if (c.portillon === 0) {
    return c.spreader > 1 ? "lissages de fin de réponse" : "lissage de fin de réponse";
  }
  if (c.spreader === 0) {
    return c.portillon > 1 ? "retenues avant envoi" : "retenue avant envoi";
  }
  return nombre(c.spreader) + " en lissage, " + nombre(c.portillon) + " avant envoi";
}

/* La phrase que l'on lit une fois par mois, quand la question devient "faut-il
   encore ce proxy". Au conditionnel passé, seule forme qui réponde à quelqu'un
   pour qui tout marche déjà. */
function verdict(rejets, redresses, encaisses, passes, requetes, secondes, retenues, refus) {
  // Ce qui aurait échoué à coup sûr : Albert refuse ces requêtes en 400, et un
  // client Anthropic ne trouve aucun endpoint en face.
  const certains = [];
  if (rejets > 0) { certains.push(nombre(rejets) + " requêtes refusées en 400"); }
  if (encaisses > 0) { certains.push(nombre(encaisses) + " refus 429 pour le client"); }
  // Des passes, pas des échanges : une requête aboutie en produit deux.
  if (passes > 0) { certains.push("aucun échange /v1/messages (" + nombre(passes) + " passes)"); }

  // Le portillon se raconte à part : une retenue est un refus probable évité,
  // pas un refus prouvé évité. La phrase donne les deux chiffres et s'arrête
  // là, y compris quand elle contredit le portillon.
  const portillon = retenues === 0
    ? ""
    : refus === 0
      ? " La régulation du débit a retenu " + nombre(retenues) + " fois ; aucun refus essuyé."
      : " La régulation du débit a retenu " + nombre(retenues) + " fois, et "
        + nombre(refus) + " refus 429 sont tombés quand même.";

  const entete = "Sur " + duree(secondes) + " et " + nombre(requetes) + " requêtes, ";
  if (certains.length === 0 && redresses === 0) {
    return entete + "un branchement direct aurait fait aussi bien." + portillon;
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

  return entete + "en direct : " + phrases.join(" ") + portillon;
}

/* Carte d'empreinte : énergie et carbone du trafic que le proxy a servi.

   Les chiffres viennent d'Albert, qui les joint à chaque réponse. Le proxy les
   cumule sans les recalculer : leur méthode lui échappe, et deux estimations
   concurrentes ne s'additionnent pas.

   Le cumul est affiché avec son assiette. Albert ne renseigne pas tous les
   appels, et un total muet sur ce qu'il couvre laisserait croire à une mesure
   complète. */
function afficherEmpreinte(etat) {
  const cible = document.getElementById("empreinte");
  const note = document.getElementById("note-empreinte");
  const appels = etat.appels_avec_empreinte;

  if (appels === 0) {
    cible.innerHTML = vide("Aucun appel renseigné : Albert n'a joint aucune empreinte.");
    note.textContent = "";
    return;
  }

  const assiette = nombre(appels) + " appel(s) renseigné(s)";
  cible.innerHTML =
    ligne("info", "⚡", "énergie", petiteUnite(etat.empreinte_kwh, "kWh", "Wh"), assiette)
    + ligne("info", "🌍", "gaz à effet de serre",
            petiteUnite(etat.empreinte_kgco2, "kgCO2eq", "gCO2eq"), assiette)
    + ligne("info", "📎", "par appel",
            petiteUnite(etat.empreinte_kwh / appels, "kWh", "Wh"),
            petiteUnite(etat.empreinte_kgco2 / appels, "kgCO2eq", "gCO2eq"));

  // Le total des appels aboutis est le seul dénominateur honnête : les appels
  // sans empreinte ont bien eu lieu, ils manquent seulement à la mesure.
  const aboutis = etat.modeles.reduce(function (t, m) { return t + m.requetes; }, 0);
  note.textContent = aboutis > appels
    ? "Empreinte rendue par Albert, cumulée depuis le démarrage, sur " + nombre(appels)
      + " des " + nombre(aboutis) + " appels aboutis. Le reste n'en portait pas."
    : "Empreinte rendue par Albert, cumulée depuis le démarrage. Le proxy ne la recalcule pas.";
}
