/* Carte des fenêtres de contexte : ce qu'Albert déclare, ce qu'il sert. */

/* Modèles montrés d'emblée, les fenêtres les plus larges. La coupure porte sur
   la largeur, seule mesure dont la page dispose, mais elle tombe pile entre les
   cinq modèles de conversation et le reste. Cinq et non quatre, sans quoi
   `openweight-medium`, le repli par défaut, passait sous le pli. */
const FENETRES_VISIBLES = 5;

/* La panne prime sur le vert : la fenêtre n'a plus d'intérêt tant qu'Albert ne
   répond pas. Un modèle jamais appelé ne porte aucune des deux, le proxy ne le
   sonde pas et "inconnu" n'est pas "sain". */
function pastilleSante(fenetre) {
  if (fenetre.panne) {
    return '<span class="badge down" title="' + texte(fenetre.panne.motif) + '">down</span>';
  }
  if (fenetre.online) {
    return '<span class="badge online" title="a répondu il y a '
      + duree(fenetre.online.depuis_secs, true) + '">online</span>';
  }
  return "";
}

/* Ce que la ligne dit après la fenêtre : la panne d'abord, l'écart ensuite. */
function suffixeFenetre(fenetre, ecart) {
  if (fenetre.panne) {
    return "indisponible depuis " + duree(fenetre.panne.depuis_secs, true);
  }
  if (ecart) {
    return "annoncé " + nombre(fenetre.declaree);
  }
  if (fenetre.conversation === false) {
    return "hors conversation";
  }
  return undefined;
}

/* Les pastilles d'un modèle : son état, les outils qu'il a servis, la vision.
   Albert n'annonce rien sur les outils, la pastille vient des appels passés. */
function pastillesFenetre(fenetre, outils) {
  let badges = pastilleSante(fenetre);
  if (outils.has(fenetre.modele)) {
    badges += '<span class="badge outils" title="appels d\'outils déjà servis par ce modèle">tools</span>';
  }
  if (fenetre.vision) {
    badges += '<span class="badge">vision</span>';
  }
  return badges;
}

/* Seulement le nom et la fenêtre en tête : les noms partagent onze caractères
   de préfixe et se tronquaient. Une fenêtre plus étroite que celle annoncée
   passe en rouge, elle vient d'un refus et non d'une déclaration. */
function ligneFenetre(fenetre, outils) {
  const ecart = fenetre.declaree !== undefined && fenetre.declaree !== fenetre.fenetre;
  let valeur = pastillesFenetre(fenetre, outils);
  if (ecart) {
    valeur += '<span class="ecart" title="annoncé ' + nombre(fenetre.declaree) + '">'
      + nombre(fenetre.fenetre) + "</span>";
  } else {
    valeur += nombre(fenetre.fenetre);
  }

  const niveau = fenetre.panne || ecart ? "err" : "ok";
  const entete = ligne(niveau, "📊", fenetre.modele, valeur,
                       suffixeFenetre(fenetre, ecart));

  let corps = entete;
  if (fenetre.autres_noms.length > 0) {
    corps = '<details class="modele" data-cle="' + texte(fenetre.modele) + '">'
      + "<summary>" + entete + "</summary>"
      + fenetre.autres_noms.map(function (nom) {
          return '<div class="alias">' + texte(nom) + "</div>";
        }).join("")
      + "</details>";
  }

  /* Les modèles qui ne conversent pas restent listés, mais atténués : le
     proxy les connaît sans les servir. */
  if (fenetre.conversation === false) {
    return '<div class="attenue">' + corps + "</div>";
  }
  return corps;
}

function afficherFenetres(fenetres, modeles, cleRefusee) {
  const outils = new Set((modeles || [])
    .filter(function (modele) { return modele.reponses_outils > 0; })
    .map(function (modele) { return modele.modele; }));

  const cible = document.getElementById("fenetres");
  /* Le nombre de modèles connus dans l'en-tête : la carte est repliée pour
     l'essentiel et c'est le chiffre qu'on vient y chercher. */
  document.getElementById("entete-fenetres").innerHTML =
    fenetres.length + " <b>models</b>: fenêtres de contexte connues";
  if (fenetres.length === 0) {
    /* Une table vide a deux causes très différentes : Albert muet, ou la clé
       refusée. La seconde se corrige, encore faut-il la nommer. */
    cible.innerHTML = cleRefusee
      ? vide("Table non chargée : clé Albert refusée, HTTP " + cleRefusee.code + ".")
      : vide("Table non chargée : Albert était injoignable au démarrage.");
    return;
  }

  const rendre = function (fenetre) { return ligneFenetre(fenetre, outils); };

  /* La liste arrive déjà triée par fenêtre décroissante. */
  const reste = fenetres.slice(FENETRES_VISIBLES);
  let pliReste = "";
  if (reste.length > 0) {
    pliReste = '<details data-cle="reste"><summary>... ' + reste.length
      + " modèles plus étroits</summary>" + reste.map(rendre).join("") + "</details>";
  }

  rendreEnGardantLesPlis(cible,
    fenetres.slice(0, FENETRES_VISIBLES).map(rendre).join("") + pliReste);
}
