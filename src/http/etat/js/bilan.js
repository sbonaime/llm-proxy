/* Carte de bilan : ce qu'un branchement direct aurait coûté. */

/*
Les corrections rangées par niveau de certitude (voir REJET_ALBERT). Des
interventions et non des requêtes : une même requête peut en demander
plusieurs, à l'aller comme au retour.
*/
function comptesCorrections(corrections) {
  return {
    rejets: somme(corrections.filter(function (correction) {
      return REJET_ALBERT.indexOf(correction.nom) >= 0;
    })),
    tokenizer: somme(corrections.filter(function (correction) {
      return REJET_TOKENIZER.indexOf(correction.nom) >= 0;
    })),
    redresses: somme(corrections.filter(function (correction) {
      return REJET_ALBERT.indexOf(correction.nom) < 0
        && REJET_TOKENIZER.indexOf(correction.nom) < 0
        && ECHEC_PROXY.indexOf(correction.nom) < 0;
    })),
  };
}

/*
Ce que la régulation a retenu. Des retenues, non des refus évités : rien ne
dit qu'un 429 serait tombé sans elles, surtout pour le spreader, qui garde la
fin d'une réponse sur un tour suivant qui peut ne jamais venir. Un 429 derrière
une retenue, lui, est une vraie mesure : il dit que le plafond appliqué est
faux et passe la ligne en avertissement.
*/
function ligneRetenues(compteurs) {
  const retenues = compteurs.portillon + compteurs.spreader;
  const essuyes = compteurs.refus_apres_retenue;
  if (retenues === 0) {
    return ligne("info", "🛟", "retenues", "0", "aucune requête retenue");
  }
  const detail = duree(Math.round(compteurs.ms_retenue / 1000)) + " au total, "
    + (essuyes > 0 ? nombre(essuyes) + " refus derrière" : "aucun refus derrière");
  return ligne(essuyes > 0 ? "warn" : "ok", "🛟", "retenues", nombre(retenues), detail);
}

/*
Ce que la retenue a coûté, en face de ce qu'une reprise après 429 coûte. Les
deux moyennes ne se comparent que si des reprises ont réellement eu lieu : sans
elles il n'y a pas de terme de comparaison, prendre le premier palier du
proxy reviendrait à mesurer un gain contre un nombre inventé.
*/
function comparaisonRetenue(compteurs) {
  const retenues = compteurs.portillon + compteurs.spreader;
  if (retenues === 0 || compteurs.reprise === 0) {
    return null;
  }
  return {
    parRetenue: compteurs.ms_retenue / retenues / 1000,
    parReprise: compteurs.ms_reprise / compteurs.reprise / 1000,
  };
}

/*
La ligne n'existe que si les deux termes sont mesurés. Le reste du temps, la
ligne des retenues dit déjà ce qu'elles ont coûté, ce qui est le seul chiffre
que la page connaisse. Le nom porte "moyenne" pour ne pas heurter le
`ligneAttente` du régulateur : tous les fichiers finissent dans un seul script.
*/
function ligneAttenteMoyenne(compteurs) {
  const mesure = comparaisonRetenue(compteurs);
  if (!mesure) {
    return "";
  }
  const ecart = mesure.parReprise - mesure.parRetenue;
  return ligne(ecart > 0 ? "ok" : "info", "⏱", "attente par requête",
               secondesTexte(mesure.parRetenue),
               "retenue, contre " + secondesTexte(mesure.parReprise) + " par reprise");
}

/* Une durée courte à la décimale : "0,8 s" plutôt que "1 s". */
function secondesTexte(valeur) {
  return valeur.toFixed(1).replace(".", ",") + " s";
}

/* Ce que la ligne 429 dit du sort des refus essuyés. */
function detailRefus(refus, rendus) {
  if (refus === 0) {
    return "aucun refus essuyé";
  }
  if (rendus === 0) {
    return "tous encaissés";
  }
  return "sur " + nombre(refus) + " essuyé(s), " + nombre(rendus) + " rendu(s) au client";
}

/*
La phrase du verdict sur la régulation, vide quand rien n'a été retenu. Elle
dit ce qui a été mesuré, des retenues et leur coût, pas ce qu'elles auraient
évité : la page ne sait pas ce qu'Albert aurait répondu sans elles.
*/
function phraseRegulation(retenues, compteurs) {
  if (retenues === 0) {
    return "";
  }
  const essuyes = compteurs.refus_apres_retenue;
  /* Le temps réel d'attente, pas le cumul : les retenues se chevauchent et
     leur somme dépasse vite la durée du service. */
  const cout = duree(Math.round(compteurs.occupe_ms / 1000));
  if (essuyes > 0) {
    return " Le régulateur est intervenu " + nombre(retenues) + " fois, " + cout
      + " d'attente réelle, dont " + nombre(essuyes) + " ont pris un 429 malgré tout :"
      + " un plafond est faux.";
  }
  return " Le régulateur est intervenu " + nombre(retenues) + " fois, " + cout
    + " d'attente réelle, sans qu'aucun 429 ne tombe.";
}

/* Répond à "je branche mon agent en direct et tout va bien". Cinq raisons
   distinctes plutôt qu'un chiffre unique, qui dirait "utile" sans dire
   pourquoi ; et quand les cinq sont à zéro, la carte l'écrit. */
function afficherBilan(etat) {
  const cible = document.getElementById("bilan");
  const note = document.getElementById("note-bilan");
  const requetes = etat.requetes_traitees;

  if (requetes === 0) {
    /* Un client RAG seul ne passe pas par les corrections : son cache se montre quand même. */
    ecrire(cible, "innerHTML", vide("Aucune requête traitée : rien à comparer au branchement direct.")
      + ligneCache(etat));
    ecrire(note, "textContent", "");
    return;
  }

  const { rejets, tokenizer, redresses } = comptesCorrections(etat.corrections);

  /*
  Évènements 429 et non requêtes : une seule peut en essuyer plusieurs avant
  de passer. Ceux que le proxy a fini par rendre au client sont ses échecs,
  ils se retranchent de ce qu'il a encaissé pour de bon.
  */
  const refus = somme(etat.refus_429);
  const rendus = etat.erreurs_client.reduce(function (total, erreur) {
    return erreur.nom === "429" ? total + erreur.total : total;
  }, 0);
  const encaisses = Math.max(0, refus - rendus);

  /*
  Le régulateur compte ses deux versants. Le portillon seul affichait zéro
  pendant que le spreader travaillait, alors que le lissage venait justement
  d'éviter que la fenêtre se remplisse.
  */
  const compteurs = etat.sluicer
    ? etat.sluicer.compteurs
    : { portillon: 0, spreader: 0, reprise: 0, ms_retenue: 0, ms_reprise: 0,
        refus_apres_retenue: 0, reprise_palier_secs: 0 };
  const retenues = compteurs.portillon + compteurs.spreader;

  ecrire(cible, "innerHTML", lignesBilan(etat, {
    rejets, tokenizer, redresses, encaisses, compteurs,
    detail429: detailRefus(refus, rendus),
  }));

  ecrire(note, "textContent", verdict(rejets, redresses, encaisses, etat.passes_traduction,
                                      requetes, etat.fonctionnement_cumule_secs, retenues, refus,
                                      compteurs));
}

/* Les cinq lignes, classées par certitude décroissante de l'échec évité. La
   régulation du débit n'en a pas : la carte du régulateur compte déjà ses
   retenues et le verdict les met en regard des refus. */
function lignesBilan(etat, comptes) {
  /* Certain : Albert refuse ces requêtes en 400. */
  return ligne(comptes.rejets > 0 ? "ok" : "info", "🩹", "rejets évités",
               nombre(comptes.rejets), "requêtes refusées en 400")
    /* Certain : un client Anthropic ne trouve aucun endpoint en face. */
    + ligne(etat.passes_traduction > 0 ? "ok" : "info", "🔀", "traduction",
            nombre(etat.passes_traduction), "passes Anthropic ↔ OpenAI")
    /* Certain : ces refus ont eu lieu et le client ne les a pas vus. */
    + ligne(comptes.encaisses > 0 ? "ok" : "info", "🛟", "résilience 429",
            nombre(comptes.encaisses), comptes.detail429)
    /* Probable : refusé par le tokenizer Mistral, accepté par les autres. */
    + ligne(comptes.tokenizer > 0 ? "warn" : "info", "🧩", "adaptations tokenizer",
            nombre(comptes.tokenizer), "utiles sur openweight-medium et -small seulement")
    /* Probable : la sortie repart sans erreur HTTP, l'échec dépend de l'usage
       que le client fait des outils. */
    + ligne(comptes.redresses > 0 ? "warn" : "info", "🔧", "redressements",
            nombre(comptes.redresses), "sorties inexploitables")
    /* Ce que la régulation du débit a retenu, sur ses propres compteurs. */
    + ligneRetenues(comptes.compteurs)
    + ligneAttenteMoyenne(comptes.compteurs)
    + ligneCache(etat);
}

/* Embeddings et rerank rendus sans rappeler Albert. Masquée à zéro. */
function ligneCache(etat) {
  if (!etat.cache_appels) {
    return "";
  }
  return ligne("ok", "🧭", "cache", nombre(etat.cache_appels),
               "appels d'embeddings et de rerank servis du cache, "
               + nombre(etat.cache_jetons) + " jetons épargnés");
}

/* La phrase que l'on lit une fois par mois, quand la question devient "faut-il
   encore ce proxy". Au conditionnel passé, seule forme qui réponde à quelqu'un
   pour qui tout marche déjà. */
function verdict(rejets, redresses, encaisses, passes, requetes, secondes, retenues,
                 refus, compteurs) {
  /*
  Ce qui aurait échoué à coup sûr : Albert refuse ces requêtes en 400 et un
  client Anthropic ne trouve aucun endpoint en face.
  */
  const certains = [];
  if (rejets > 0) {
    certains.push(nombre(rejets) + " requêtes refusées en 400");
  }
  if (encaisses > 0) {
    certains.push(nombre(encaisses) + " refus 429 pour le client");
  }
  /* Des passes, pas des échanges : une requête aboutie en produit deux. */
  if (passes > 0) {
    certains.push("aucun échange /v1/messages (" + nombre(passes) + " passes)");
  }

  /* La régulation se raconte à part et se dément elle-même quand un 429 tombe
     derrière une retenue. */
  const regulation = phraseRegulation(retenues, compteurs);

  const entete = "Sur " + duree(secondes) + " et " + nombre(requetes) + " requêtes, ";
  if (certains.length === 0 && redresses === 0) {
    return entete + "le proxy n'a évité aucun échec certain." + regulation;
  }

  const phrases = [];
  if (certains.length > 0) {
    phrases.push(certains.join(", ") + ".");
  }
  /*
  Celles-là seraient reparties sans erreur HTTP : l'échec dépend de l'usage
  que le client fait des outils, ce que la page ne sait pas.
  */
  if (redresses > 0) {
    phrases.push(nombre(redresses) + " réponses à redresser, gênantes pour un client à outils.");
  }
  phrases.push(rejets + redresses > 0
    ? "Seules les corrections dépendent du modèle servi ; les quotas et la traduction restent."
    : "Rien à corriger : tout tient aux quotas et aux formats.");

  return entete + "en direct : " + phrases.join(" ") + regulation;
}

/* Énergie et carbone du trafic servi. Les chiffres viennent d'Albert et le
   proxy les cumule sans les recalculer. Le cumul est affiché avec son
   assiette : Albert ne renseigne pas tous les appels. */
function afficherEmpreinte(etat) {
  const cible = document.getElementById("empreinte");
  const note = document.getElementById("note-empreinte");
  const appels = etat.appels_avec_empreinte;

  if (appels === 0) {
    ecrire(cible, "innerHTML", vide("Aucun appel renseigné : Albert n'a joint aucune empreinte."));
    ecrire(note, "textContent", "");
    return;
  }

  const assiette = nombre(appels) + " appel(s) renseigné(s)";
  ecrire(cible, "innerHTML",
    ligne("info", "⚡", "énergie", petiteUnite(etat.empreinte_kwh, "kWh", "Wh"), assiette)
    + ligne("info", "🌍", "gaz à effet de serre",
            petiteUnite(etat.empreinte_kgco2, "kgCO2eq", "gCO2eq"), assiette)
    + ligne("info", "📎", "par appel",
            petiteUnite(etat.empreinte_kwh / appels, "kWh", "Wh"),
            petiteUnite(etat.empreinte_kgco2 / appels, "kgCO2eq", "gCO2eq")));

  /*
  Le total des appels aboutis est le seul dénominateur honnête : les appels
  sans empreinte ont bien eu lieu, ils manquent seulement à la mesure.
  */
  const aboutis = etat.modeles.reduce(function (total, modele) {
    return total + modele.requetes;
  }, 0);
  ecrire(note, "textContent", aboutis > appels
    ? "Empreinte rendue par Albert, cumulée " + libelleDepuis + ", sur " + nombre(appels)
      + " des " + nombre(aboutis) + " appels aboutis. Le reste n'en portait pas."
    : phrase("Empreinte rendue par Albert, cumulée " + libelleDepuis) + " Le proxy ne la recalcule pas.");
}
