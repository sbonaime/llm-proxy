/* Les plafonds du compte Albert : ce qu'il déclare, d'où ça vient et le pli qui
   les montre. Séparé de la carte : ces valeurs ne bougent pas d'un jour à
   l'autre, là où la consommation change à chaque appel. */

/* D'où vient un plafond, en abrégé. Le libellé complet reste au survol. */
const SOURCE_COURTE = {
  "relevé sur le compte": "compte",
  "cité par un refus": "refus",
  "accepté par Albert": "accepté",
  "lu dans les en-têtes": "en-têtes",
  "posé en configuration": "configuré",
};

/* Le plafond d'un modèle dans une liste du relevé, s'il y figure. */
function plafondDuModele(liste, modele) {
  return liste.find(function (plafond) {
    return plafond.modele === modele;
  });
}

/* Sa valeur seule, nulle s'il n'y figure pas. */
function valeurDuModele(liste, modele) {
  const pose = plafondDuModele(liste, modele);
  return pose ? pose.valeur : null;
}

/* Les quatre tables du relevé avec leur sigle, dans l'ordre d'affichage. */
function listesPlafonds(plafonds) {
  return [
    ["RPM", plafonds.rpm],
    ["TPM", plafonds.tpm_modeles],
    ["RPD", plafonds.rpd],
    ["TPD", plafonds.tpd],
  ];
}

/* Les modèles du relevé, dans l'ordre alphabétique : chacun donne une ligne. */
function modelesPlafonnes(plafonds) {
  const noms = new Set();
  listesPlafonds(plafonds).forEach(function (entree) {
    entree[1].forEach(function (plafond) {
      noms.add(plafond.modele);
    });
  });
  return Array.from(noms).sort();
}

/* Les quatre plafonds d'un modèle. "illimité" quand le compte n'en déclare
   pas : c'est une réponse, pas un trou. Un modèle jamais appelé n'a de ligne
   nulle part ailleurs, c'est ici que son quota se lit. */
function suffixePlafonds(plafonds, modele) {
  return listesPlafonds(plafonds).map(function (entree) {
    const valeur = valeurDuModele(entree[1], modele);
    if (valeur) {
      return entree[0] + " " + nombre(valeur);
    }
    /* Compte lu et pas de quota : illimité. Compte pas encore lu : inconnu. */
    return entree[0] + (plafonds.compte_aligne ? " illimité" : " inconnu");
  }).join(" · ");
}

/* La provenance d'un modèle : celle du relevé, sauf quand un refus a corrigé
   l'une de ses grandeurs. */
function provenanceDuModele(plafonds, modele) {
  const cite = listesPlafonds(plafonds)
    .map(function (entree) {
      return plafondDuModele(entree[1], modele);
    })
    .find(function (pose) {
      return pose && pose.source !== "relevé sur le compte";
    });
  return cite ? texte(cite.source) : "relevé sur le compte";
}

/* Le résumé du pli : les plafonds ne bougent pas, seul leur âge compte
   et il vaut pour tout le relevé. */
function resumePlafonds(plafonds, modeles) {
  const premier = plafonds.rpm[0] || plafonds.tpm_modeles[0]
    || plafonds.rpd[0] || plafonds.tpd[0];
  /* La provenance se lit sur le plafond, elle n'est pas toujours le compte :
     un refus ou ALBERT_RPM peuvent avoir posé le premier de la liste. */
  const age = premier
    ? ", " + (SOURCE_COURTE[premier.source] || premier.source) + " "
      + anciennete(premier.depuis_secs)
    : "";
  return "plafonds du compte : " + modeles.length + " modèle(s)" + age;
}

/* Le pli des plafonds : une ligne par modèle et non par grandeur, il répétait
   chaque modèle jusqu'à trois fois. Pas de segments, ce sont des constantes. */
function pliPlafonds(plafonds) {
  if (plafonds.cle_refusee) {
    return "";
  }
  const modeles = modelesPlafonnes(plafonds);
  if (modeles.length === 0) {
    return "";
  }

  const lignes = modeles.map(function (modele) {
    return ligne("ok", "🎚", modele, "", suffixePlafonds(plafonds, modele),
                 "Plafonds du compte, " + provenanceDuModele(plafonds, modele));
  }).join("");

  return pli("plafonds", resumePlafonds(plafonds, modeles), lignes);
}
