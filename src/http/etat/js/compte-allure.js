/* Les barres d'allure de la carte compte : l'allure d'un modèle en jetons et en
   requêtes par minute, avec son inertie à la montée. */

/* Valeurs dessinées au relevé précédent, par modèle puis par champ. */
const AFFICHE = {};

/* Ce que la barre montre : à la montée, le quart de l'écart à chaque relevé,
   un au moins, le réel dès qu'il reste moins d'un vingtième du plafond ; à la
   descente, le réel. */
function valeurAffichee(modele, champ, reel, plafond) {
  const entree = AFFICHE[modele] || (AFFICHE[modele] = {});
  const avant = entree[champ];
  let affiche = reel;
  if (plafond && avant != null && reel > avant) {
    const milieu = avant + Math.max(1, Math.round((reel - avant) / 4));
    affiche = reel - milieu < plafond / 20 ? reel : milieu;
  }
  entree[champ] = affiche;
  return affiche;
}

/* Oublie les modèles qui ne sont plus dessinés ; sans liste, oublie tout. */
function oublierAffiche(modelesVus) {
  Object.keys(AFFICHE).forEach(function (modele) {
    if (!modelesVus || !modelesVus.includes(modele)) {
      delete AFFICHE[modele];
    }
  });
}

/* Les deux grandeurs dont on suit l'allure. */
const GRANDEUR_TPM = { sigle: "TPM", unite: "jetons" };
const GRANDEUR_RPM = { sigle: "RPM", unite: "requêtes" };

/* L'allure à afficher : l'inertie des barres à la montée, depuis zéro quand le
   modèle apparaît. */
function allureAffichee(modele, grandeur, allure, plafond) {
  const champ = "allure_" + grandeur.sigle;
  const vue = AFFICHE[modele] || (AFFICHE[modele] = {});
  if (vue[champ] == null) {
    vue[champ] = 0;
  }
  return valeurAffichee(modele, champ, allure, plafond);
}

/* L'échelle en part du plafond, commune aux deux barres d'un modèle. */
function echelleAllure() {
  return '<div class="reperes">' + [0, 25, 50, 75, 100].map(function (part) {
    return '<span style="left:' + part + '%">' + part + " %</span>";
  }).join("") + "</div>";
}

/* La piste d'une barre : le niveau à l'allure, un trait au total réel de la
   minute. Avec un seuil de lissage, la première zone de couleur s'y arrête. */
function pisteAllure(modele, grandeur, affichee, reel, plafond, seuil) {
  const cle = texte(modele) + ":" + grandeur.sigle;
  /* Au-delà du plafond la barre reste pleine, le chiffre dit le réel. */
  const vide = (100 - Math.min(100, (affichee / plafond) * 100)).toFixed(1);
  let ouverture = '<div class="piste">';
  if (seuil) {
    ouverture = '<div class="piste lisse" style="--seuil:' + seuil + '%">';
  }
  let trait = "";
  if (reel > 0) {
    const position = Math.min(100, (reel / plafond) * 100).toFixed(1);
    trait = '<span class="reel" data-modele="' + cle + ':reel" style="left:' + position
      + '%"></span>';
  }
  return ouverture + '<div class="niveau" data-modele="' + cle
    + '" style="clip-path:inset(0 ' + vide + '% 0 0)"></div>' + trait + "</div>";
}

/* Barre continue de l'allure d'un modèle. Titre sous la barre avec `dessous`.
   `reel` : total de la minute, celui que compte Albert. `seuil` : seuil du
   lissage, en %. */
function barreAllure(modele, grandeur, allure, reel, plafond, dessous, seuil) {
  if (!plafond) {
    return "";
  }
  const affichee = allureAffichee(modele, grandeur, allure, plafond);
  const titre = '<div class="titre"><span class="grandeur">' + grandeur.sigle
    + '</span><span class="mesure">' + nombreCourt(affichee) + " / " + nombreCourt(plafond)
    + "</span></div>";
  const piste = pisteAllure(modele, grandeur, affichee, reel, plafond, seuil);
  let description = grandeur.sigle + " de " + texte(modele) + " : " + nombre(affichee) + " "
    + grandeur.unite + " par minute, plafond " + nombre(plafond)
    + ", " + nombre(reel || 0) + " dans la minute";
  let infobulle = "Trait : total réel de la minute.";
  if (seuil) {
    description += ", lissage au-delà de " + seuil + " %";
    infobulle += " Lissage au-delà de " + seuil + " %.";
  }
  const classe = dessous ? "jauge dessous" : "jauge";
  const contenu = dessous ? piste + titre : titre + piste;
  return '<div class="' + classe + '" role="img" aria-label="' + description
    + '" title="' + infobulle + '">' + contenu + "</div>";
}
