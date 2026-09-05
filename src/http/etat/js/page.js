/*
Assemblage de la page : relevé toutes les deux secondes, répartition
de l'état dans les cartes.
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

function afficher(etat) {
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
    "uptime " + duree(etat.fonctionne_depuis_secs) + " · " + etat.backend.url;

  const pouls = document.getElementById("pouls");
  pouls.className = "pouls";
  pouls.textContent = "● relevé à l'instant";

  /* Le repli commun ne sert que si les plafonds ne sont pas rattachés. Sur un
     compte rattaché, un modèle sans TPM sur son routeur n'en a pas du tout et
     le sluicer ne le retient pas : lui prêter le repli inventerait une part. */
  const plafonds = etat.sluicer ? etat.sluicer.plafonds : null;
  poserPlafonds(plafonds && plafonds.compte_aligne ? null : etat.tpm_plafond,
                plafonds ? plafonds.tpm_modeles : []);
  afficherSluicer(etat);
  afficherCompte(etat);
  /* La fenêtre du régulateur, pas les métriques : c'est sur elle que le proxy
     retient et elle imite le comptage d'Albert à l'admission. */
  afficherQuota(etat.sluicer ? etat.sluicer.fenetres : [], etat.modeles);
  afficherModeles(etat.modeles);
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

/*
Avant le premier relevé : l'historique du quota reprend là où la page
précédente l'avait laissé, navigation entre les trois pages comprise.
*/
quotaRestaurer(Date.now());
/* Le seul tracé qui ne suive pas un point neuf : ensuite la courbe n'est
   redessinée qu'aux trente secondes, pour ne pas tuer l'infobulle au survol. */
afficherCourbeQuota(PLAFOND);
rafraichir();
/*
Deux secondes : assez pour suivre une retenue du régulateur, qui dure
quelques dizaines de secondes. Le relevé coûte 6 ms, tout en mémoire.
*/
setInterval(rafraichir, 2000);
/* Une fenêtre rétrécie coupe des libellés jusque-là entiers, l'inverse aussi. */
window.addEventListener("resize", marquerTronques);
