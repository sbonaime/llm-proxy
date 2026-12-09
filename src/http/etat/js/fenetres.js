/* Carte des fenêtres de contexte : ce qu'Albert déclare, ce qu'il sert. */

/* Modèles montrés d'emblée, les fenêtres les plus larges. La coupure porte sur
   la largeur, seule mesure dont la page dispose, mais elle tombe pile entre les
   cinq modèles de conversation et le reste. Cinq et non quatre, sans quoi
   `openweight-medium`, le repli par défaut, passait sous le pli. */
const FENETRES_VISIBLES = 5;

/* La couleur que donne Albert sur `/health/models` : la charge du modèle face
   à sa limite de requêtes simultanées, `yellow` à partir de 95 %. */
const CHARGE_ALBERT = {
  green: ["ok", "Albert : sous sa limite"],
  yellow: ["warn", "Albert : proche de sa limite"],
  red: ["err", "Albert : saturé, fermé ou injoignable"],
};

/* L'entrée de CHARGE_ALBERT d'un modèle, absente sans lecture. */
function chargeDe(fenetre) {
  return fenetre.charge ? CHARGE_ALBERT[fenetre.charge.couleur] : undefined;
}

/* Le feu en tête de ligne. Un modèle sans couleur garde un rond vide quand
   ses voisins en ont une, sinon les noms se décalent. Le proxy ne relit pas
   Albert au repos : l'infobulle donne l'âge de la couleur. */
function feuCharge(fenetre, reserve) {
  const charge = chargeDe(fenetre);
  if (charge) {
    const titre = charge[1] + " (" + anciennete(fenetre.charge.depuis_secs) + ")";
    return { niveau: charge[0], marque: '<span class="pastille" title="' + titre + '"></span>' };
  }
  if (reserve) {
    return { niveau: "calme",
             marque: '<span class="pastille vide" title="Albert ne donne pas de couleur"></span>' };
  }
  return { niveau: "", marque: "" };
}

/* La panne prime sur le vert : la fenêtre n'a plus d'intérêt tant qu'Albert ne
   répond pas. Un modèle jamais appelé ne porte aucune des deux, le proxy ne le
   sonde pas et "inconnu" n'est pas "sain". */
function pastilleSante(fenetre) {
  if (fenetre.panne) {
    return '<span class="badge down" title="' + texte(fenetre.panne.motif) + '">down</span>';
  }
  if (fenetre.online) {
    return '<span class="badge online" title="a répondu '
      + anciennete(fenetre.online.depuis_secs) + '">online</span>';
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

/* Les colonnes de pastilles à réserver : seulement celles qu'au moins un
   modèle porte. Les trois d'office prenaient 150 px que la carte n'a pas et
   le nombre débordait du cadre. */
function colonnesPastilles(fenetres, outils) {
  return {
    charge: fenetres.some(chargeDe),
    sante: fenetres.some(function (fenetre) {
      return fenetre.panne || fenetre.online;
    }),
    outils: fenetres.some(function (fenetre) {
      return outils.has(fenetre.modele);
    }),
    vision: fenetres.some(function (fenetre) {
      return fenetre.vision;
    }),
    raisonnement: fenetres.some(function (fenetre) { 
        return fenetre.raisonnement; 
    }),
    tool_call: fenetres.some(function (fenetre) { 
        return fenetre.tool_call; 
    }),
  };
}

/* Une colonne par capacité présente, vide quand ce modèle-là ne l'a pas :
   sinon la même capacité changeait de place d'une ligne à l'autre selon le
   nombre de voisines. */
function creneauPastille(reservee, badge) {
  return reservee ? '<span class="creneau">' + badge + "</span>" : "";
}

/* Les pastilles d'un modèle : son état, les outils qu'il a servis, la vision.
   Albert n'annonce rien sur les outils, la pastille vient des appels passés. */
function pastillesFenetre(fenetre, outils, colonnes) {
  return creneauPastille(colonnes.sante, pastilleSante(fenetre))
    + creneauPastille(colonnes.outils, outils.has(fenetre.modele)
      ? '<span class="badge outils" title="appels d\'outils déjà servis par ce modèle">tools</span>'
      : "")
    + creneauPastille(colonnes.vision, pastilleVision(fenetre))
    + creneauPastille(colonnes.raisonnement, pastilleRaisonnement(fenetre))
    + creneauPastille(colonnes.tool_call, pastilleToolCall(fenetre));
}

/* En contour, la vision vient de la table du proxy : Albert ne la déclare plus. */
function pastilleVision(fenetre) {
  if (!fenetre.vision) {
    return "";
  }
  if (fenetre.vision_table) {
    return '<span class="badge table" title="déduite par le proxy, Albert ne la déclare plus (issue OpenGateLLM 641)">vision</span>';
  }
  return '<span class="badge">vision</span>';
}

function pastilleRaisonnement(fenetre) {
  return fenetre.raisonnement
    ? '<span class="badge table" title="capacité Reasoning, déduite par le proxy (doc Albert)">reasoning</span>'
    : "";
}
function pastilleToolCall(fenetre) {
  return fenetre.tool_call
    ? '<span class="badge table" title="capacité Function calling, déduite par le proxy (doc Albert)">tool_call</span>'
    : "";
}
/* Seulement le nom et la fenêtre en tête : les noms partagent onze caractères
   de préfixe et se tronquaient. Une fenêtre plus étroite que celle annoncée
   passe en rouge, elle vient d'un refus et non d'une déclaration. */
function ligneFenetre(fenetre, outils, colonnes) {
  const ecart = fenetre.declaree !== undefined && fenetre.declaree !== fenetre.fenetre;
  let valeur = pastillesFenetre(fenetre, outils, colonnes);
  if (ecart) {
    valeur += '<span class="ecart" title="annoncé ' + nombre(fenetre.declaree) + '">'
      + nombre(fenetre.fenetre) + "</span>";
  } else if (fenetre.fenetre !== null) {
    valeur += nombre(fenetre.fenetre);
  }

  const feu = feuCharge(fenetre, colonnes.charge);
  const entete = ligne(feu.niveau, feu.marque, fenetre.modele, valeur,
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

  /* Les modèles qui ne conversent pas restent listés, atténués. */
  if (fenetre.conversation === false) {
    return '<div class="attenue">' + corps + "</div>";
  }
  return corps;
}

/* Les modèles qui ont déjà servi un appel d'outil. */
function modelesAOutils(modeles) {
  return new Set((modeles || [])
    .filter(function (modele) {
      return modele.reponses_outils > 0;
    })
    .map(function (modele) {
      return modele.modele;
    }));
}

/* Une table vide a deux causes très différentes : Albert muet ou la clé
   refusée. La seconde se corrige, encore faut-il la nommer. */
function tableVide(cleRefusee) {
  if (cleRefusee) {
    return vide("Table non chargée : clé Albert refusée, HTTP " + cleRefusee.code + ".");
  }
  return vide("Table non chargée : Albert était injoignable au démarrage.");
}

function afficherFenetres(fenetres, modeles, cleRefusee) {
  const outils = modelesAOutils(modeles);
  const cible = document.getElementById("fenetres");
  /* Le nombre de modèles connus dans l'en-tête : la carte est repliée pour
     l'essentiel et c'est le chiffre qu'on vient y chercher. */
  ecrire(document.getElementById("entete-fenetres"), "innerHTML",
    "<b>" + fenetres.length + " modèles</b>: fenêtres de contexte connues");
  if (fenetres.length === 0) {
    ecrire(cible, "innerHTML", tableVide(cleRefusee));
    return;
  }

  /* Les colonnes se décident sur toute la table, pli compris : les lignes
     dépliées doivent s'aligner sur celles du dessus. */
  const colonnes = colonnesPastilles(fenetres, outils);
  const rendre = function (fenetre) {
    return ligneFenetre(fenetre, outils, colonnes);
  };

  /* La liste arrive triée par fenêtre décroissante, ceux sans fenêtre en
     dernier. */
  const reste = fenetres.slice(FENETRES_VISIBLES);
  let pliReste = "";
  if (reste.length > 0) {
    pliReste = '<details data-cle="reste"><summary>... ' + reste.length
      + " autres modèles</summary>" + reste.map(rendre).join("") + "</details>";
  }

  ecrire(cible, "innerHTML",
    fenetres.slice(0, FENETRES_VISIBLES).map(rendre).join("") + pliReste);
}
