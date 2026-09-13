/* Carte des appels aboutis par modèle et part du proxy dans la clé. */

/* Deux façons d'être pénible, deux signes. Ralenti (🐢) : le débit passe sous
   la moitié de l'ordinaire du modèle, un seuil relatif et jamais absolu.
   Irrégulier (〰️) : la moyenne tient, mais l'appel le plus lent débite trois
   fois moins et une session agentique attend chaque réponse. */
function ralenti(modele) {
  return modele.debit_minute !== null && modele.debit_habituel !== null
    && modele.debit_minute * 2 < modele.debit_habituel;
}

function irregulier(modele) {
  return !ralenti(modele) && modele.debit_creux !== null && modele.debit_minute !== null
    && modele.requetes_minute >= 3 && modele.debit_creux * 3 <= modele.debit_minute;
}

/* Abrégé sur la ligne où la place manque, en toutes lettres dans la note. Pas
   "tps" : en français on y lit "temps", juste à côté des latences. Le débit
   est entier : sous un jeton par seconde il tombe à zéro, ce qui se lisait
   comme un modèle muet. */
function debitTexte(jetonsParSeconde) {
  return jetonsParSeconde === 0 ? "moins de 1 j/s" : jetonsParSeconde + " j/s";
}

function debitPhrase(jetonsParSeconde) {
  return jetonsParSeconde === 0 ? "moins de 1 jeton/s" : jetonsParSeconde + " jetons/s";
}

/* Le signe qui ouvre la ligne d'un modèle : le plus grave d'abord, rien quand
   tout va bien, pour que l'alerte se voie. */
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

  if (modele.debit_minute !== null) {
    const chiffre = debitTexte(modele.debit_minute);
    if (ralenti(modele)) {
      complements.push('<span class="saturation chaud">' + chiffre + "</span>");
    } else if (irregulier(modele)) {
      complements.push(chiffre + ', <span class="saturation tiede">creux '
                       + debitTexte(modele.debit_creux) + "</span>");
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

/* La valeur ne répète pas "appels" : l'en-tête de la carte le dit déjà. */
function ligneModele(modele) {
  const alerte = ralenti(modele) || irregulier(modele);
  return ligne(alerte ? "warn" : "ok", iconeDebit(modele),
               modele.modele, nombre(modele.requetes),
               complementsModele(modele).join(" · ") || null);
}

/* La phrase sous la carte : le débit du moment comparé à l'habitude. */
function noteEnnuis(ennuis) {
  const phrases = ennuis.map(function (modele) {
    if (ralenti(modele)) {
      return modele.modele + " débite " + debitPhrase(modele.debit_minute)
        + " contre " + modele.debit_habituel + " d'ordinaire";
    }
    return modele.modele + " est irrégulier, jusqu'à "
      + debitPhrase(modele.debit_creux) + " sur un appel";
  });
  return phrases.join(", ") + ".";
}

function afficherModeles(modeles) {
  const cible = document.getElementById("modeles");
  const note = document.getElementById("note-modeles");
  if (modeles.length === 0) {
    ecrire(cible, "innerHTML", vide(phrase("Aucun appel " + libelleDepuis)));
    ecrire(note, "textContent", "");
    return;
  }
  ecrire(cible, "innerHTML", modeles.map(ligneModele).join(""));

  const ennuis = modeles.filter(function (modele) {
    return ralenti(modele) || irregulier(modele);
  });
  ecrire(note, "textContent", ennuis.length === 0 ? "" : noteEnnuis(ennuis));
}

/* Part du proxy dans ce que la clé consomme. Le plafond porte sur la clé
   entière : un autre client peut saturer un quota que la carte montre au
   repos. Au-delà de cent enregistrements, la part n'est plus calculable. */
const PART_PAGE = 100;
const PART_PERIODE_MS = 60000;
let partDernier = 0;

function partCompte(appelsProxy, total) {
  if (total >= PART_PAGE) {
    return "Plus de " + PART_PAGE + " appels sur la clé " + libelleDepuis + " : part du proxy"
      + " non calculable en une page.";
  }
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

  const depuis = debutDesCumuls(etat, maintenant);
  fetch("/v1/me/usage?limit=" + PART_PAGE + "&start_time=" + depuis)
    .then(function (reponse) {
      return reponse.json();
    })
    .then(function (usage) {
      ecrire(cible, "textContent", partCompte(appelsProxy, (usage.data || []).length));
    })
    /* Compte injoignable ou route absente : la carte garde ses chiffres
       locaux, qui restent justes sans cette ligne. */
    .catch(function () {
      ecrire(cible, "textContent", "");
    });
}
