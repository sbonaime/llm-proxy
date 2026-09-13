/* Carte d'empreinte : énergie et carbone du trafic servi. */

/* Les chiffres viennent d'Albert et le proxy les cumule sans les recalculer.
   Le cumul est affiché avec son assiette : Albert ne renseigne pas tous les
   appels. */
function afficherEmpreinte(etat) {
  const cible = document.getElementById("empreinte");
  const note = document.getElementById("note-empreinte");
  const appels = etat.appels_avec_empreinte;

  if (appels === 0) {
    ecrire(cible, "innerHTML", vide("Aucun appel renseigné : Albert n'a joint aucune empreinte."));
    ecrire(note, "textContent", "");
    return;
  }

  const assiette = nombre(appels) + " appel(s) renseigné(s)";
  ecrire(cible, "innerHTML",
    ligne("info", "⚡", "énergie", petiteUnite(etat.empreinte_kwh, "kWh", "Wh"), assiette)
    + ligne("info", "🌍", "gaz à effet de serre",
            petiteUnite(etat.empreinte_kgco2, "kgCO2eq", "gCO2eq"), assiette)
    + ligne("info", "📎", "par appel",
            petiteUnite(etat.empreinte_kwh / appels, "kWh", "Wh"),
            petiteUnite(etat.empreinte_kgco2 / appels, "kgCO2eq", "gCO2eq")));

  ecrire(note, "textContent", noteEmpreinte(etat, appels));
}

/*
Le total des appels aboutis est le seul dénominateur honnête : les appels
sans empreinte ont bien eu lieu, ils manquent seulement à la mesure.
*/
function noteEmpreinte(etat, appels) {
  const aboutis = etat.modeles.reduce(function (total, modele) {
    return total + modele.requetes;
  }, 0);
  if (aboutis > appels) {
    return "Empreinte rendue par Albert, cumulée " + libelleDepuis + ", sur " + nombre(appels)
      + " des " + nombre(aboutis) + " appels aboutis. Le reste n'en portait pas.";
  }
  return phrase("Empreinte rendue par Albert, cumulée " + libelleDepuis)
    + " Le proxy ne la recalcule pas.";
}
