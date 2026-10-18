/*
Assemblage de la page : relevé chaque seconde, répartition de l'état dans les cartes.
*/

/* Pose une infobulle sur les seuls libellés que le CSS a coupés.
   La troncature dépend de la largeur de la carte : le calcul est donc refait
   à chaque relevé et à chaque redimensionnement ; l'attribut est retiré dès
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

function afficherBandeau(etat) {
  /*
  Nom de l'instance (PROXY_NOM) : il titre la page plutôt que de s'y
  ajouter, un onglet tronquant par la droite. Sans lui, deux proxys ouverts
  côte à côte portent le même titre et ne se distinguent pas.
  */
  if (etat.proxy.nom) {
    document.title = etat.proxy.nom;
    document.querySelector(".titre").textContent = etat.proxy.nom;
  }

  /*
  Uptime et backend seulement : le bandeau montre ce qui bouge. La reprise
  429 est un réglage figé au démarrage, la carte config le porte déjà.
  */
  document.getElementById("meta").textContent =
    "uptime " + duree(etat.fonctionne_depuis_secs, false) + " · " + etat.backend.url;

  const pouls = document.getElementById("pouls");
  pouls.className = "pouls";
  pouls.textContent = "● online";
}

/* Le repli commun ne sert que si les plafonds ne sont pas rattachés. Sur un
   compte rattaché, un modèle sans TPM sur son routeur n'en a pas du tout et
   le sluicer ne le retient pas : lui prêter le repli inventerait une part. */
function poserPlafondsDuReleve(etat) {
  if (!etat.sluicer) {
    poserPlafonds(etat.tpm_plafond, []);
    return;
  }
  const plafonds = etat.sluicer.plafonds;
  const repli = plafonds.compte_aligne ? null : etat.tpm_plafond;
  poserPlafonds(repli, plafonds.tpm_modeles);
}

function afficher(etat) {
  cartesReecrites = false;
  libelleDepuis = depuisLibelle(etat);
  afficherBandeau(etat);
  poserPlafondsDuReleve(etat);
  afficherSluicer(etat);
  afficherCompte(etat);
  /* La fenêtre du régulateur, pas les métriques : c'est sur elle que le proxy
     retient et elle imite le comptage d'Albert à l'admission. */
  afficherQuota(etat.sluicer ? etat.sluicer.fenetres : [], etat.modeles);
  afficherModeles(etat.modeles, etat.backend && etat.backend.incidents);
  afficherClients(etat.clients);
  afficherCorrections(etat);
  afficherTraduction(etat);
  afficherRetry(etat);
  afficherEndpoints(etat.endpoints);
  afficherFenetres(etat.fenetres_contexte, etat.modeles,
                   etat.sluicer.plafonds.cle_refusee);
  afficherConfig(etat.config, etat.backend);
  afficherEmpreinte(etat);
  afficherBilan(etat);
  afficherPartCompte(etat);
  /* Une carte non réécrite garde ses infobulles : rien à remesurer. */
  if (cartesReecrites) {
    marquerTronques();
  }
}

/* La vue que désigne le hash : "bilan" pour #vue-bilan, "direct" sinon. */
function vueDepuisHash(hash) {
  return hash === "#vue-bilan" ? "bilan" : "direct";
}

/* La vue cachée reste rendue : la garde d'écriture en évite le coût. */
function appliquerVue() {
  const vue = vueDepuisHash(location.hash);
  document.getElementById("vue-direct").hidden = vue !== "direct";
  document.getElementById("vue-bilan").hidden = vue !== "bilan";
  document.querySelectorAll(".vues .onglet").forEach(function (onglet) {
    const actif = onglet.getAttribute("href") === "#vue-" + vue;
    onglet.classList.toggle("actif", actif);
    if (actif) {
      onglet.setAttribute("aria-current", "page");
    } else {
      onglet.removeAttribute("aria-current");
    }
  });
  marquerTronques();
}

/* Le proxy ne lit `/health/models` que carte modèles ouverte : `relire` au
   chargement et à l'ouverture de la carte, ensuite c'est lui qui décide. */
let chargeARelire = true;
function urlStatus() {
  if (!document.getElementById("carte-fenetres").open) {
    chargeARelire = true;
    return "/status";
  }
  const url = chargeARelire ? "/status?charge=relire" : "/status?charge";
  chargeARelire = false;
  return url;
}

function rafraichir() {
  return fetch(urlStatus())
    .then(function (reponse) {
      return reponse.json();
    })
    .then(afficher)
    .catch(function () {
      const pouls = document.getElementById("pouls");
      pouls.className = "pouls perdu";
      pouls.textContent = "● proxy injoignable";
    });
}

/* Seul l'écart au HTML est stocké, sous l'id du corps de la carte : un
   défaut changé dans le HTML s'applique alors aux navigateurs déjà venus. */
function etatCarte(carte) {
  return carte.open ? "ouverte" : "repliee";
}

function restaurerCartes() {
  document.querySelectorAll("details.flux").forEach(function (carte) {
    carte.dataset.defaut = etatCarte(carte);
    try {
      const garde = localStorage["carte-" + carte.querySelector(".corps").id];
      if (garde) {
        carte.open = garde === "ouverte";
      }
    } catch (erreur) {
      /* Stockage indisponible : la carte garde son état du HTML. */
    }
  });
}

/* Le chargement déclenche toggle sur chaque carte ouverte : sans défaut
   relevé, l'événement vient d'un pli intérieur ou précède la restauration. */
function retenirCarte(evenement) {
  const carte = evenement.target;
  if (!carte.dataset.defaut) {
    return;
  }
  const cle = "carte-" + carte.querySelector(".corps").id;
  try {
    if (etatCarte(carte) === carte.dataset.defaut) {
      delete localStorage[cle];
    } else {
      localStorage[cle] = etatCarte(carte);
    }
  } catch (erreur) {
    /* Le choix ne survivra pas au rechargement. */
  }
}

/*
Avant le premier relevé : l'historique du quota reprend là où la page
précédente l'avait laissé, navigation entre les trois pages comprise.
*/
quotaRestaurer(Date.now());
restaurerCartes();
/* Le seul tracé qui ne suive pas un point neuf : ensuite la courbe n'est
   redessinée qu'aux trente secondes, pour ne pas tuer l'infobulle au survol. */
afficherCourbeQuota(PLAFOND);
appliquerVue();
window.addEventListener("hashchange", appliquerVue);

/* Une seconde : la barre de retenue avance sans à-coup, le relevé coûte 0,4 ms
   côté serveur. Onglet caché, plus de relevé : la courbe du quota se resserre
   sur la pause, ses points étant rangés par rang et non par heure. */
let minuteur = 0;
function boucler() {
  clearTimeout(minuteur);
  if (document.hidden) {
    return;
  }
  rafraichir().finally(function () {
    clearTimeout(minuteur);
    if (!document.hidden) {
      minuteur = setTimeout(boucler, 1000);
    }
  });
}
boucler();
document.addEventListener("visibilitychange", boucler);

/* Une fenêtre rétrécie coupe des libellés jusque-là entiers, l'inverse aussi.
   Un pli qui s'ouvre montre des libellés jamais mesurés. Le rouvrir par script
   déclenche aussi toggle : une mesure de plus par pli ouvert, admise. */
window.addEventListener("resize", marquerTronques);
document.addEventListener("toggle", marquerTronques, true);
document.addEventListener("toggle", retenirCarte, true);
document.addEventListener("toggle", retenirPlis, true);
