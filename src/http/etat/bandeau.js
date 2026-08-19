// Les commandes du bandeau, communes aux trois pages locales : la bascule
// clair/sombre et la vérification de version.
//
// Le style écrit ses couleurs en `light-dark()` : forcer `color-scheme` sur la
// racine suffit à changer de thème, aucune classe ni variable à réécrire. Sans
// choix mémorisé, la valeur reste vide et la page suit le système.
//
// Le fichier est chargé dans l'en-tête, avant le premier rendu, pour qu'un
// thème mémorisé s'applique sans que la page clignote dans l'autre. Le bouton
// n'existe donc pas encore : le clic est écouté sur le document.
document.documentElement.style.colorScheme = localStorage.theme || "";

document.addEventListener("click", function (evenement) {
  if (evenement.target.id !== "bascule") return;

  const sombre = localStorage.theme
    ? localStorage.theme === "dark"
    : matchMedia("(prefers-color-scheme: dark)").matches;
  localStorage.theme = sombre ? "light" : "dark";
  document.documentElement.style.colorScheme = localStorage.theme;
});

// Vérification de version, en deux temps : le bouton demande d'abord l'accord,
// puisque l'appel sort de la machine. L'accord n'est pas mémorisé, la question
// revient à chaque fois.
function boutonMaj() {
  const bouton = document.createElement("button");
  bouton.className = "onglet";
  bouton.id = "maj";
  bouton.type = "button";
  bouton.title = "Demander à Codeberg si une version plus récente est publiée";
  bouton.textContent = "màj ?";
  return bouton;
}

function commande(id, libelle) {
  const bouton = document.createElement("button");
  bouton.className = "onglet";
  bouton.id = id;
  bouton.type = "button";
  bouton.textContent = libelle;
  return bouton;
}

function demanderAccord(bouton) {
  const bloc = document.createElement("span");
  bloc.className = "demande-maj";
  const texte = document.createElement("span");
  texte.className = "avertissement";
  texte.textContent = "contacter codeberg.org ? votre adresse IP lui sera visible";
  bloc.append(texte, commande("maj-oui", "accepter"), commande("maj-non", "refuser"));
  bouton.replaceWith(bloc);
}

function verifier(bloc) {
  const bouton = boutonMaj();
  bouton.disabled = true;
  bouton.textContent = "vérification...";
  bloc.replaceWith(bouton);

  fetch("/maj")
    .then(function (r) { return r.json(); })
    .then(function (d) {
      if (d.erreur) { throw new Error(d.erreur); }
      if (d.a_jour) {
        bouton.textContent = "à jour (v" + d.locale + ")";
        bouton.title = "Dernière version publiée : " + d.publiee;
        return;
      }
      const lien = document.createElement("a");
      lien.className = "onglet maj";
      lien.href = d.url;
      lien.target = "_blank";
      lien.rel = "noopener";
      lien.textContent = d.publiee + " disponible";
      lien.title = "Version installée : v" + d.locale;
      bouton.replaceWith(lien);
    })
    .catch(function () {
      bouton.textContent = "forge injoignable";
      bouton.disabled = false;
    });
}

document.addEventListener("click", function (evenement) {
  const cible = evenement.target;
  if (cible.id === "maj") { demanderAccord(cible); }
  if (cible.id === "maj-oui") { verifier(cible.parentNode); }
  if (cible.id === "maj-non") { cible.parentNode.replaceWith(boutonMaj()); }
});
