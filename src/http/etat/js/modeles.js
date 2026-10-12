/* Carte des appels aboutis par modèle et part du proxy dans la clé. */

/* Deux façons d'être pénible, deux signes. Ralenti (🐢) : le débit passe sous
   la moitié de l'ordinaire du modèle, un seuil relatif et jamais absolu.
   Irrégulier (〰️) : la moyenne tient, mais l'appel le plus lent débite trois
   fois moins et une session agentique attend chaque réponse. */
/* Le débit du moment et l'ordinaire du modèle, dans l'unité qui a pu être
   mesurée : les jetons quand Albert les compte, les caractères produits sinon.
   Sur un tour d'appel d'outil il n'en compte aucun et une session d'agent
   entière peut n'avoir aucun débit en jetons. Les deux unités ne se comparent
   pas entre elles, mais le verdict est relatif : un modèle se juge sur son
   propre ordinaire, dans l'unité qui l'a mesuré. */
function debitDuMoment(modele) {
  if (mesuree(modele.debit_minute) && mesuree(modele.debit_habituel)) {
    return { minute: modele.debit_minute, habituel: modele.debit_habituel, unite: "j" };
  }
  if (mesuree(modele.debit_caracteres_minute) && mesuree(modele.debit_caracteres_habituel)) {
    return {
      minute: modele.debit_caracteres_minute,
      habituel: modele.debit_caracteres_habituel,
      unite: "c",
    };
  }
  return null;
}

function ralenti(modele) {
  const debit = debitDuMoment(modele);
  return debit !== null && debit.minute * 2 < debit.habituel;
}

/* Le creux seul, sans égard pour le débit d'ensemble : c'est lui que juge le
   critère, un modèle déjà ralenti pouvant être irrégulier par-dessus. */
function creuxProfond(modele) {
  return modele.debit_creux !== null && modele.debit_minute !== null
    && modele.requetes_minute >= 3 && modele.debit_creux * 3 <= modele.debit_minute;
}

/* Le signe 〰️ ne s'allume que si le débit d'ensemble tient : sinon 🐢 dit déjà
   le plus grave et deux signes pour un seul modèle brouillaient la ligne. */
function irregulier(modele) {
  return !ralenti(modele) && creuxProfond(modele);
}

/* Abrégé sur la ligne où la place manque, en toutes lettres dans la note. Pas
   "tps" : en français on y lit "temps", juste à côté des latences. Le débit
   est entier : sous un jeton par seconde il tombe à zéro, ce qui se lisait
   comme un modèle muet. */
function debitTexte(parSeconde, unite) {
  const suffixe = (unite || "j") + "/s";
  return parSeconde === 0 ? "moins de 1 " + suffixe : parSeconde + " " + suffixe;
}

function debitPhrase(parSeconde, unite) {
  const mot = unite === "c" ? "caractère" : "jeton";
  return parSeconde === 0
    ? "moins de 1 " + mot + "/s"
    : parSeconde + " " + mot + "s/s";
}

/* Le signe du débit, le plus grave d'abord. */
function iconeDebit(modele) {
  if (ralenti(modele)) {
    return "🐢";
  }
  if (irregulier(modele)) {
    return "〰️";
  }
  return "";
}

/*
Le débit avant les latences : c'est lui qui distingue une réponse lente d'une
réponse longue. La ligne porte le chiffre, la note porte la comparaison.
*/
function complementsModele(modele) {
  const complements = [];

  /* La disponibilité n'est sur la ligne que si elle a fléchi : à 100 % elle
     prendrait la place du nom du modèle pour ne rien dire. Le pli la porte de
     toute façon, mesurée ou non. */
  const dispo = modele.dispo || {};
  if (mesuree(dispo.jour_pct) && dispo.jour_pct < 100) {
    complements.push('<span class="saturation chaud">24 h ' + dispo.jour_pct + " %</span>");
  }

  const debit = debitDuMoment(modele);
  if (debit !== null) {
    const chiffre = debitTexte(debit.minute, debit.unite);
    if (ralenti(modele)) {
      complements.push('<span class="saturation chaud">' + chiffre + "</span>");
    } else if (irregulier(modele)) {
      complements.push(chiffre + ', <span class="saturation tiede">creux '
                       + debitTexte(modele.debit_creux, "j") + "</span>");
    } else {
      complements.push(chiffre);
    }
  }

  /* Le p95 seul : la médiane dit la même chose que le débit, alors que le pire
     cas est ce qu'une session agentique subit vraiment. */
  if (modele.latence_p95_ms !== null) {
    complements.push("p95 " + secondes(modele.latence_p95_ms));
  }
  /* Un pic à zéro n'apprend rien et prend la place du nom du modèle. */
  if (modele.pic_contexte_pct) {
    complements.push("ctx " + modele.pic_contexte_pct + " %");
  }
  return complements;
}

/* Le signe qui ouvre la ligne d'un modèle : rien quand tout va bien, pour que
   l'alerte se voie. Le rouge est réservé à la disponibilité tombée, seul
   verdict qui porte sur des heures et non sur la dernière minute. */
function iconeVerdict(modele, verdict) {
  if (verdict === "err") {
    return "🔴";
  }
  /* La tortue suit le nom du modèle, voir `ligneModele`. */
  if (verdict === "warn" && !ralenti(modele)) {
    return iconeDebit(modele) || "⚠️";
  }
  return "";
}

/* La valeur ne répète pas "appels" : l'en-tête de la carte le dit déjà. Le pli
   porte les critères, que la ligne résume d'une couleur. */
function ligneModele(modele) {
  const verdict = verdictModele(modele);
  /* Après le nom, la tortue reste visible à côté du 🔴 d'une panne. */
  const nom = modele.modele + (ralenti(modele) ? " 🐢" : "");
  const entete = ligne(verdict, iconeVerdict(modele, verdict), nom,
                       nombre(modele.requetes),
                       complementsModele(modele).join(" · ") || null);
  return '<details class="modele" data-cle="' + texte(modele.modele) + '">'
    + "<summary>" + entete + "</summary>" + criteresDeplies(modele) + "</details>";
}

/* La phrase sous la carte : le débit du moment comparé à l'habitude. */
function noteEnnuis(ennuis) {
  const phrases = ennuis.map(function (modele) {
    if (ralenti(modele)) {
      const debit = debitDuMoment(modele);
      return modele.modele + " débite " + debitPhrase(debit.minute, debit.unite)
        + " contre " + debit.habituel + " d'ordinaire";
    }
    return modele.modele + " est irrégulier, jusqu'à "
      + debitPhrase(modele.debit_creux, "j") + " sur un appel";
  });
  return phrases.join(", ") + ".";
}

/* La famille d'un modèle : le début de son nom s'il le partage avec un autre
   modèle de la carte, "autres" sinon. */
function familleDe(nom, noms) {
  const debut = nom.split("-")[0];
  const voisins = noms.filter(function (autre) { return autre.split("-")[0] === debut; });
  return voisins.length > 1 ? debut : "autres";
}

/* Les lignes rangées par famille, chacune sous son intertitre. Avec une seule
   famille, la carte reste telle quelle. */
function lignesParFamille(modeles) {
  const noms = modeles.map(function (modele) { return modele.modele; });
  const familles = [];
  modeles.forEach(function (modele) {
    const nom = familleDe(modele.modele, noms);
    let famille = familles.find(function (connue) { return connue.nom === nom; });
    if (!famille) {
      famille = { nom: nom, lignes: [] };
      familles.push(famille);
    }
    famille.lignes.push(ligneModele(modele));
  });
  return familles.map(function (famille) {
    return (familles.length > 1 ? vide(famille.nom) : "") + famille.lignes.join("");
  }).join("");
}

function afficherModeles(modeles, incidents) {
  const cible = document.getElementById("modeles");
  const note = document.getElementById("note-modeles");
  const journal = pliIncidents(incidents || []);
  if (modeles.length === 0) {
    ecrire(cible, "innerHTML", vide(phrase("Aucun appel " + libelleDepuis)) + journal);
    ecrire(note, "textContent", "");
    return;
  }
  ecrire(cible, "innerHTML", lignesParFamille(modeles) + journal);

  const ennuis = modeles.filter(function (modele) {
    return ralenti(modele) || irregulier(modele);
  });
  ecrire(note, "textContent", ennuis.length === 0 ? "" : noteEnnuis(ennuis));
}

/* Part du proxy dans ce que la clé consomme. Le plafond porte sur la clé
   entière : un autre client peut saturer un quota que la carte montre au
   repos. Albert rend un total par jour, cent jours par page. */
const PART_PAGE = 100;
const PART_PERIODE_MS = 60000;
let partDernier = 0;

/* Les appels de la clé sur la période : un seau par jour, à additionner.
   Zéro si la période déborde d'une page, la part serait fausse. */
function appelsDeLaCle(usage) {
  const seaux = usage.data || [];
  if (usage.total > seaux.length) {
    return 0;
  }
  return seaux.reduce(function (total, seau) {
    return total + (seau.requests || 0);
  }, 0);
}

function partCompte(appelsProxy, total) {
  /* Albert enregistre en retard : le proxy peut compter un appel que la clé
     ne montre pas encore. Le rapport est borné plutôt que de dépasser 100 %. */
  if (total === 0) {
    return "";
  }
  const part = Math.min(100, Math.round((appelsProxy / total) * 100));
  const texte = "Le proxy pèse " + part + " % des " + nombre(total)
    + " appel(s) passés par la clé " + libelleDepuis;
  return part < 50 ? texte + " : le reste du quota part ailleurs." : phrase(texte);
}

/* Même début que les cumuls, en secondes, sinon la part dépasse 100 %. */
function debutDesCumuls(etat, maintenant) {
  if (etat.compte_depuis) {
    return Math.floor(Date.parse(etat.compte_depuis) / 1000);
  }
  return Math.floor(maintenant / 1000) - etat.fonctionne_depuis_secs;
}

/* Un appel réseau par minute et non à chaque relevé : ce
   chiffre bouge à l'échelle de la session et il traverse Albert. */
function afficherPartCompte(etat) {
  const cible = document.getElementById("part-compte");
  const maintenant = Date.now();
  if (maintenant - partDernier < PART_PERIODE_MS) {
    return;
  }
  partDernier = maintenant;

  const appelsProxy = etat.modeles.reduce(function (total, modele) {
    return total + modele.requetes;
  }, 0);
  if (appelsProxy === 0) {
    ecrire(cible, "textContent", "");
    return;
  }

  /* Albert exige les deux bornes depuis sa version 0.8.0. */
  const depuis = debutDesCumuls(etat, maintenant);
  const fin = Math.floor(maintenant / 1000);
  fetch("/v1/me/usage?limit=" + PART_PAGE + "&start_time=" + depuis + "&end_time=" + fin)
    .then(function (reponse) {
      return reponse.json();
    })
    .then(function (usage) {
      ecrire(cible, "textContent", partCompte(appelsProxy, appelsDeLaCle(usage)));
    })
    /* Compte injoignable ou route absente : la carte garde ses chiffres
       locaux, qui restent justes sans cette ligne. */
    .catch(function () {
      ecrire(cible, "textContent", "");
    });
}
