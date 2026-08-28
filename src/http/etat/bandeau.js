// Les commandes du bandeau, communes aux trois pages locales : la bascule de
// thème et la vérification de version.
//
// Le style écrit ses couleurs en `light-dark()` : forcer `color-scheme` sur la
// racine suffit à changer de thème, aucune classe ni variable à réécrire.
//
// Trois états, dans cet ordre au clic : le système décide, clair, sombre. Une
// bascule à deux états ne sait pas revenir au réglage du système, et le poste
// qui bascule à la nuit tombée restait figé sur le choix de la veille. La
// valeur mémorisée est celle de `color-scheme` ; absente, la page suit le
// système.
//
// Le fichier est chargé dans l'en-tête, avant le premier rendu, pour qu'un
// thème mémorisé s'applique sans que la page clignote dans l'autre. Le bouton
// n'existe donc pas encore : son libellé est posé au chargement du document, et
// le clic est écouté sur le document.
const THEMES = [
  ["", "◐", "Thème : réglage du système"],
  ["light", "☀", "Thème : clair"],
  ["dark", "☾", "Thème : sombre"],
];

function appliquerTheme(valeur) {
  const etat = THEMES.find(function (t) { return t[0] === valeur; }) || THEMES[0];
  document.documentElement.style.colorScheme = etat[0];
  if (etat[0]) { localStorage.theme = etat[0]; } else { delete localStorage.theme; }

  const bouton = document.getElementById("bascule");
  if (!bouton) return;
  bouton.textContent = etat[1];
  bouton.title = etat[2];
  bouton.setAttribute("aria-label", etat[2] + ", cliquer pour changer");
}

appliquerTheme(localStorage.theme || "");

document.addEventListener("DOMContentLoaded", function () {
  appliquerTheme(localStorage.theme || "");
});

document.addEventListener("click", function (evenement) {
  if (evenement.target.id !== "bascule") return;

  const rang = THEMES.findIndex(function (t) {
    return t[0] === (localStorage.theme || "");
  });
  appliquerTheme(THEMES[(rang + 1) % THEMES.length][0]);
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
