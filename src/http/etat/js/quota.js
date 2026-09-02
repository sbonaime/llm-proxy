/* Cartes du quota par minute et des appels aboutis par modèle. */

/* Historique du quota, tenu dans la page et nulle part ailleurs : le proxy ne
   garde qu'un instantané, l'historique relevant de l'export OTLP. La courbe
   repart donc de zéro à chaque rechargement de l'onglet.

   Un point toutes les 30 s, 60 points, soit une demi-heure. Le relevé arrive
   toutes les 5 s mais la mesure porte sur une fenêtre glissante de 60 s :
   échantillonner plus vite redessinerait six fois la même minute. */
const QUOTA_PAS_MS = 30000;
const QUOTA_POINTS = 60;
const quotaHistorique = [];
let quotaDernierPoint = 0;

/* Le modèle le plus chargé, celui que le verdict commente déjà : c'est lui qui
   touchera le quota en premier, et le quota d'Albert se compte par modèle. */
function releverQuota(modeles, maintenant) {
  if (maintenant - quotaDernierPoint < QUOTA_PAS_MS) { return; }
  quotaDernierPoint = maintenant;
  const pics = modeles.map(function (m) { return m.jetons_entree_minute; });
  quotaHistorique.push(pics.length ? Math.max.apply(null, pics) : 0);
  if (quotaHistorique.length > QUOTA_POINTS) { quotaHistorique.shift(); }
  quotaSauver();
}

/* L'historique survit à la navigation entre les trois pages locales, et au
   rechargement de l'onglet. Sans cela, un aller-retour sur le journal effaçait
   la demi-heure observée, alors que c'est un geste ordinaire.

   Le stockage peut manquer, en navigation privée ou sous une politique
   restrictive : la courbe repart alors de zéro, ce qui reste lisible. D'où le
   try/catch plutôt qu'une détection préalable. */
const QUOTA_CLE = "quota-historique";

function quotaSauver() {
  try {
    localStorage[QUOTA_CLE] = JSON.stringify({ t: quotaDernierPoint, v: quotaHistorique });
  } catch (e) { /* stockage indisponible */ }
}

/* Ce que le stockage rend pour cette session, ou null. Séparé de la
   restauration elle-même : la décision se vérifie, la mutation non. */
function quotaRelevesStockes(maintenant) {
  try {
    const brut = JSON.parse(localStorage[QUOTA_CLE] || "null");
    if (!brut || !Array.isArray(brut.v)) { return null; }
    /*
    Passé la fenêtre affichée, ces relevés décrivent une autre session : les
    reprendre daterait de trente minutes une charge vieille de trois heures.
    */
    if (maintenant - brut.t > QUOTA_PAS_MS * QUOTA_POINTS) { return null; }
    return { t: brut.t, v: brut.v.slice(-QUOTA_POINTS) };
  } catch (e) { return null; /* entrée illisible */ }
}

function quotaRestaurer(maintenant) {
  const repris = quotaRelevesStockes(maintenant);
  if (!repris) { return; }
  quotaHistorique.push.apply(quotaHistorique, repris.v);
  quotaDernierPoint = repris.t;
}

/* Cinq tranches de vingt points, de A au repos à E contre le plafond. Les
   seuils 60 et 85 de la carte ne servent pas ici : l'oeil compte des barres
   rouges, il ne lit pas un chiffre. */
function quotaTranche(part) {
  if (part >= 80) { return "e"; }
  if (part >= 60) { return "d"; }
  if (part >= 40) { return "c"; }
  if (part >= 20) { return "b"; }
  return "";
}

/* Le plafond est passé plutôt que lu dans le global : la fonction devient
   vérifiable sans monter toute la page. */
function afficherCourbeQuota(plafond) {
  const figure = document.getElementById("courbe-quota");
  const trace = document.getElementById("trace-quota");
  const legende = document.getElementById("legende-quota");

  /*
  Deux points sont le minimum pour une ligne. En dessous, la figure reste
  masquée plutôt que d'afficher un cadre vide.
  */
  if (quotaHistorique.length < 2) { figure.hidden = true; return; }
  figure.hidden = false;

  const pic = Math.max.apply(null, quotaHistorique);
  /*
  Sans plafond connu, l'échelle suit le pic observé : la forme reste lisible,
  seule la hauteur perd son sens absolu.
  */
  const echelle = plafond || pic || 1;

  const remplies = quotaHistorique.map(function (v) {
    const part = Math.min(100, Math.round((v / echelle) * 100));
    /*
    Sans plafond, la couleur mentirait : une barre haute ne dit alors que
    "le plus chargé des relevés", pas "près de la limite". Tout reste en A.
    */
    const tranche = plafond ? quotaTranche(part) : "";
    return '<span class="' + tranche + '" style="height:' + Math.max(2, part) + '%"></span>';
  });

  /*
  Les emplacements non encore relevés sont rendus vides plutôt qu'omis. Sans
  eux, trois relevés se partageaient toute la largeur de la carte : les
  barres naissaient énormes et rétrécissaient à chaque relevé, si bien que
  leur largeur changeait de sens d'une minute à l'autre.

  Ils sont posés à gauche, pas à droite : le relevé le plus récent reste
  ainsi collé au bord droit, toujours au même endroit, et la zone vide se lit
  comme le temps d'avant la mesure.
  */
  const vides = new Array(QUOTA_POINTS - remplies.length)
    .fill('<span class="vide"></span>').join("");
  trace.innerHTML = vides + remplies.join("");

  const partPic = Math.round((pic / echelle) * 100);

  const minutes = Math.round((quotaHistorique.length - 1) * QUOTA_PAS_MS / 60000);
  legende.textContent = (minutes < 1 ? "moins d'une minute" : minutes + " min")
    + " · pic " + nombre(pic) + " jetons/min"
    + (plafond ? " (" + partPic + " % du plafond)" : "");
}

/* Le palier d'alerte d'une part de plafond, et l'étiquette qui l'accompagne. */
function paliersQuota(part) {
  if (part >= 85) {
    return ["err", "ERROR"];
  }
  if (part >= 60) {
    return ["warn", "WARN"];
  }
  return ["info", "INFO"];
}

/* Carte de tête : le modèle le plus sollicité de la dernière minute, celui
   qui décide si la session va au mur. */
function afficherQuota(modeles) {
  const entete = document.getElementById("entete-quota");
  const corps = document.getElementById("quota");
  const verdict = document.getElementById("verdict");

  /*
  Avant le tri et avant tout retour anticipé : une minute sans appel est un
  point à zéro, pas un trou dans la courbe.
  */
  releverQuota(modeles, Date.now());
  afficherCourbeQuota(PLAFOND);

  const actifs = modeles.filter(function (modele) {
    return modele.jetons_entree_minute > 0;
  });
  if (actifs.length === 0) {
    afficherQuotaAuRepos(entete, corps, verdict);
    return;
  }

  /*
  Une ligne par modèle actif : le quota d'Albert se compte par modèle, et
  n'en montrer qu'un masquait le second quand deux tournaient ensemble.
  */
  actifs.sort(function (gauche, droite) {
    return droite.jetons_entree_minute - gauche.jetons_entree_minute;
  });

  entete.innerHTML = "<b>quota</b>"
    + (actifs.length === 1 ? "{" + texte(actifs[0].modele) + "}" : "")
    + ": fenêtre glissante de 60 s, jetons d'entrée"
    + (PLAFOND ? " / " + nombre(PLAFOND) : "");

  corps.innerHTML = actifs.map(ligneQuota).join("");
  verdict.innerHTML = verdictQuota(actifs[0]);
}

/*
La carte garde sa structure au repos : réduite à une phrase, elle donnait
l'impression d'une page cassée alors que le silence est l'état normal entre
deux sessions.
*/
function afficherQuotaAuRepos(entete, corps, verdict) {
  entete.innerHTML = "<b>quota</b>: fenêtre glissante de 60 s";
  corps.innerHTML =
    ligne("info", "INFO", "jetons d'entrée consommés", "0", "aucun appel")
    + (PLAFOND
        ? ligne("info", "INFO", "jetons d'entrée disponibles", nombre(PLAFOND),
                "plafond du compte")
        : "");
  verdict.textContent = "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
}

/* La ligne d'un modèle actif, et sa barre de saturation. */
function ligneQuota(modele) {
  /* Sans plafond connu, la ligne se limite à ce qui est mesuré. */
  if (!PLAFOND) {
    return ligne("info", "INFO", modele.modele,
                 nombre(modele.jetons_entree_minute) + " jetons",
                 nombre(modele.requetes_minute) + " appel(s)", modele.modele);
  }

  const part = Math.round((modele.jetons_entree_minute / PLAFOND) * 100);
  const marge = Math.max(0, PLAFOND - modele.jetons_entree_minute);
  const taille = modele.requetes_minute > 0
    ? Math.round(modele.jetons_entree_minute / modele.requetes_minute)
    : 0;
  const [niveau, etiquette] = paliersQuota(part);

  /*
  La projection en nombre d'appels restants n'a d'intérêt qu'une fois la
  marge entamée : plus bas, elle allonge la ligne pour rien.
  */
  const details = [nombre(modele.jetons_entree_minute) + " jetons",
                   nombre(modele.requetes_minute) + " appel(s)"];
  if (part >= 60 && taille > 0) {
    details.push("reste " + nombre(marge) + " jetons ≈ "
                 + Math.floor(marge / taille) + " appel(s)");
  } else {
    details.push("reste " + nombre(marge) + " jetons");
  }

  return ligne(niveau, etiquette, modele.modele,
               '<span class="saturation ' + chaleur(part) + '">' + part + " %</span>",
               details.join(" · "), modele.modele)
    + '<span class="barre"><span class="' + chaleur(part)
      + '" style="width:' + Math.min(100, part) + '%"></span></span>';
}

/* Verdict porté par le modèle le plus chargé, celui qui touchera le quota en
   premier. */
function verdictQuota(plusCharge) {
  if (!PLAFOND) {
    return "Aucun plafond connu : TPM_LIMITES=auto le relève sur le compte Albert.";
  }

  const part = Math.round((plusCharge.jetons_entree_minute / PLAFOND) * 100);
  if (part >= 85) {
    return '<span class="niv err">🛑'
      + "</span> La prochaine requête de taille comparable franchit le quota : Albert répondra 429.";
  }
  if (part >= 60) {
    return '<span class="niv warn">⚠️'
      + "</span> Au rythme actuel, la marge se referme avant la fin de la minute.";
  }
  return "Plafond relevé sur le compte Albert : " + nombre(PLAFOND)
    + " jetons par minute et par modèle.";
}

/* Deux façons d'être pénible, deux signes.

   Ralenti (🐢) : le débit de la minute passe sous la moitié de l'ordinaire du
   modèle. Seuil relatif, jamais absolu : 5 jetons/s ne veut pas dire la même
   chose pour un modèle qui en fait 47 d'habitude.

   Irrégulier (〰️) : la moyenne tient, mais l'appel le plus lent débite trois
   fois moins. Une session agentique attend chaque réponse, pas la moyenne. */
function ralenti(modele) {
  return modele.debit_minute !== null && modele.debit_habituel !== null
    && modele.debit_minute * 2 < modele.debit_habituel;
}

/* Abrégé sur la ligne, où la place manque ; en toutes lettres dans la note, qui
   est une phrase. Pas "tps" : en français on y lit "temps", juste à côté des
   latences p50 et p95, qui en sont.

   Le débit est calculé en entier : sous un jeton par seconde il tombe à zéro,
   ce qui se lisait "0 jetons/s", comme si le modèle ne répondait plus. */
function debitTexte(jetonsParSeconde) {
  return jetonsParSeconde === 0 ? "moins de 1 j/s" : jetonsParSeconde + " j/s";
}

function debitPhrase(jetonsParSeconde) {
  return jetonsParSeconde === 0 ? "moins de 1 jeton/s" : jetonsParSeconde + " jetons/s";
}

function irregulier(modele) {
  return !ralenti(modele) && modele.debit_creux !== null && modele.debit_minute !== null
    && modele.requetes_minute >= 3 && modele.debit_creux * 3 <= modele.debit_minute;
}

/* Le signe qui ouvre la ligne d'un modèle : le plus grave d'abord. */
function iconeDebit(modele) {
  if (ralenti(modele)) {
    return "🐢";
  }
  if (irregulier(modele)) {
    return "〰️";
  }
  return "📊";
}

function afficherModeles(modeles) {
  const cible = document.getElementById("modeles");
  const note = document.getElementById("note-modeles");
  if (modeles.length === 0) {
    cible.innerHTML = vide("Aucun appel depuis le démarrage.");
    note.textContent = "";
    return;
  }
  cible.innerHTML = modeles.map(ligneModele).join("");

  const ennuis = modeles.filter(function (modele) {
    return ralenti(modele) || irregulier(modele);
  });
  note.textContent = ennuis.length === 0 ? "" : noteEnnuis(ennuis);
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

/* La phrase sous la carte : ce qui cloche vient d'Albert, pas du proxy. */
function noteEnnuis(ennuis) {
  const phrases = ennuis.map(function (modele) {
    if (ralenti(modele)) {
      return modele.modele + " débite " + debitPhrase(modele.debit_minute)
        + " contre " + modele.debit_habituel + " d'ordinaire";
    }
    return modele.modele + " est irrégulier, jusqu'à "
      + debitPhrase(modele.debit_creux) + " sur un appel";
  });
  return phrases.join(", ") + ". Cela vient d'Albert : le proxy relaie au fil "
    + "de l'eau, il n'ajoute rien à cette attente.";
}

/* Part du proxy dans ce que la clé consomme.

   Le plafond porte sur la clé entière, pas sur le proxy : une extension de
   navigateur ou l'interface web d'Albert peuvent saturer un quota que la carte
   montre au repos. C'est le seul chiffre que ni Albert ni le client ne peuvent
   donner seuls, il faut les deux sources.

   Une page de cent enregistrements suffit. Au-delà, la fenêtre est tronquée et
   la part n'est plus calculable sans paginer : la ligne le dit plutôt que de
   rendre un pourcentage faux. */
const PART_PAGE = 100;
const PART_PERIODE_MS = 60000;
let partDernier = 0;

function partCompte(appelsProxy, total) {
  if (total >= PART_PAGE) {
    return "Plus de " + PART_PAGE + " appels sur la clé depuis le démarrage : part du proxy"
      + " non calculable en une page.";
  }
  /*
  Albert enregistre avec quelques secondes de retard : le proxy peut compter
  un appel que la clé ne montre pas encore. Le rapport est borné plutôt que
  de dépasser 100 %.
  */
  if (total === 0) { return ""; }
  const part = Math.min(100, Math.round((appelsProxy / total) * 100));
  return "Le proxy pèse " + part + " % des " + nombre(total)
    + " appel(s) passés par la clé depuis le démarrage"
    + (part < 50 ? " : le reste du quota part ailleurs." : ".");
}

/* Un appel réseau par minute, et non à chaque relevé de cinq secondes : ce
   chiffre bouge à l'échelle de la session, et il traverse Albert. */
function afficherPartCompte(etat) {
  const cible = document.getElementById("part-compte");
  const maintenant = Date.now();
  if (maintenant - partDernier < PART_PERIODE_MS) { return; }
  partDernier = maintenant;

  const appelsProxy = etat.modeles.reduce(function (t, m) { return t + m.requetes; }, 0);
  if (appelsProxy === 0) { cible.textContent = ""; return; }

  const depuis = Math.floor(maintenant / 1000) - etat.fonctionne_depuis_secs;
  fetch("/v1/me/usage?limit=" + PART_PAGE + "&start_time=" + depuis)
    .then(function (r) { return r.json(); })
    .then(function (usage) {
      cible.textContent = partCompte(appelsProxy, (usage.data || []).length);
    })
    /*
    Compte injoignable ou route absente : la carte garde ses chiffres locaux,
    qui restent justes sans cette ligne.
    */
    .catch(function () { cible.textContent = ""; });
}
