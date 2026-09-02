/* Carte de bilan : ce qu'un branchement direct aurait coûté. */

/*
Les corrections rangées par niveau de certitude (voir REJET_ALBERT). Des
interventions, et non des requêtes : une même requête peut en demander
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
Ce que la régulation a retenu, et ce qu'un 429 derrière une retenue dirait :
que le plafond appliqué est faux. C'est la seule mesure qui puisse la démentir,
et elle passe la ligne en avertissement.
*/
function ligneRefusEvites(compteurs) {
  const retenues = compteurs.portillon + compteurs.spreader;
  const essuyes = compteurs.refus_apres_retenue;
  if (retenues === 0) {
    return ligne("info", "🛟", "refus évités", "0", "aucune requête retenue");
  }
  return ligne(essuyes > 0 ? "warn" : "ok", "🛟", "refus évités", nombre(retenues),
               nombre(essuyes) + " essuyé(s) malgré la régulation");
}

/*
Le temps que la régulation fait gagner : chaque retenue attend moins qu'une
reprise après 429. Tant qu'aucune reprise n'a eu lieu, la comparaison se fait
sur le premier palier du proxy, et la ligne le dit.
*/
function gainRegulation(compteurs) {
  const retenues = compteurs.portillon + compteurs.spreader;
  if (retenues === 0) {
    return null;
  }
  const parRetenue = compteurs.ms_retenue / retenues / 1000;
  const mesuree = compteurs.reprise > 0;
  const parReprise = mesuree
    ? compteurs.ms_reprise / compteurs.reprise / 1000
    : compteurs.reprise_palier_secs;
  const gagne = Math.max(0, Math.round(retenues * (parReprise - parRetenue)));
  return { gagne, parRetenue, parReprise, mesuree };
}

function ligneTempsGagne(compteurs) {
  const gain = gainRegulation(compteurs);
  if (!gain) {
    return "";
  }
  const detail = secondesTexte(gain.parRetenue) + " d'attente au lieu de "
    + secondesTexte(gain.parReprise) + (gain.mesuree ? "" : " (reprise estimée)");
  return ligne(gain.gagne > 0 ? "ok" : "info", "⏱", "temps gagné",
               duree(gain.gagne), detail);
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

/* La phrase du verdict sur la régulation, vide quand rien n'a été retenu. */
function phraseRegulation(retenues, compteurs) {
  if (retenues === 0) {
    return "";
  }
  const gain = gainRegulation(compteurs);
  const essuyes = compteurs.refus_apres_retenue;
  if (essuyes > 0) {
    return " Le régulateur a retenu " + nombre(retenues) + " requêtes, et "
      + nombre(essuyes) + " ont pris un 429 malgré tout : un plafond est faux.";
  }
  if (!gain || gain.gagne === 0) {
    return " Le régulateur a évité " + nombre(retenues) + " refus.";
  }
  return " Le régulateur a évité " + nombre(retenues) + " refus et fait gagner "
    + duree(gain.gagne) + " à vos clients.";
}

/* Répond à "je branche mon agent en direct et tout va bien". Cinq raisons
   distinctes plutôt qu'un chiffre unique, qui dirait "utile" sans dire
   pourquoi ; et quand les cinq sont à zéro, la carte l'écrit. */
function afficherBilan(etat) {
  const cible = document.getElementById("bilan");
  const note = document.getElementById("note-bilan");
  const requetes = etat.requetes_traitees;

  if (requetes === 0) {
    cible.innerHTML = vide("Aucune requête traitée : rien à comparer au branchement direct.");
    note.textContent = "";
    return;
  }

  const { rejets, tokenizer, redresses } = comptesCorrections(etat.corrections);

  /*
  Évènements 429, et non requêtes : une seule peut en essuyer plusieurs avant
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

  cible.innerHTML = lignesBilan(etat, {
    rejets, tokenizer, redresses, encaisses, compteurs,
    detail429: detailRefus(refus, rendus),
  });

  note.textContent = verdict(rejets, redresses, encaisses, etat.passes_traduction,
                             requetes, etat.fonctionne_depuis_secs, retenues, refus,
                             compteurs);
}

/* Les cinq lignes, classées par certitude décroissante de l'échec évité. La
   régulation du débit n'en a pas : la carte du régulateur compte déjà ses
   retenues, et le verdict les met en regard des refus. */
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
    /* Ce que la régulation du débit apporte, sur ses propres compteurs. */
    + ligneRefusEvites(comptes.compteurs)
    + ligneTempsGagne(comptes.compteurs);
}

/* La phrase que l'on lit une fois par mois, quand la question devient "faut-il
   encore ce proxy". Au conditionnel passé, seule forme qui réponde à quelqu'un
   pour qui tout marche déjà. */
function verdict(rejets, redresses, encaisses, passes, requetes, secondes, retenues,
                 refus, compteurs) {
  /*
  Ce qui aurait échoué à coup sûr : Albert refuse ces requêtes en 400, et un
  client Anthropic ne trouve aucun endpoint en face.
  */
  const certains = [];
  if (rejets > 0) { certains.push(nombre(rejets) + " requêtes refusées en 400"); }
  if (encaisses > 0) { certains.push(nombre(encaisses) + " refus 429 pour le client"); }
  /* Des passes, pas des échanges : une requête aboutie en produit deux. */
  if (passes > 0) { certains.push("aucun échange /v1/messages (" + nombre(passes) + " passes)"); }

  /* La régulation se raconte à part, et se dément elle-même quand un 429 tombe
     derrière une retenue. */
  const regulation = phraseRegulation(retenues, compteurs);

  const entete = "Sur " + duree(secondes) + " et " + nombre(requetes) + " requêtes, ";
  if (certains.length === 0 && redresses === 0) {
    return entete + "un branchement direct aurait fait aussi bien." + regulation;
  }

  const phrases = [];
  if (certains.length > 0) { phrases.push(certains.join(", ") + "."); }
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

  /*
  Le total des appels aboutis est le seul dénominateur honnête : les appels
  sans empreinte ont bien eu lieu, ils manquent seulement à la mesure.
  */
  const aboutis = etat.modeles.reduce(function (t, m) { return t + m.requetes; }, 0);
  note.textContent = aboutis > appels
    ? "Empreinte rendue par Albert, cumulée depuis le démarrage, sur " + nombre(appels)
      + " des " + nombre(aboutis) + " appels aboutis. Le reste n'en portait pas."
    : "Empreinte rendue par Albert, cumulée depuis le démarrage. Le proxy ne la recalcule pas.";
}
