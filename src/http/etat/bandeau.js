/*
Les commandes du bandeau, communes aux trois pages locales : la bascule de
thème et la vérification de version.

Le style écrit ses couleurs en `light-dark()` : forcer `color-scheme` sur la
racine suffit à changer de thème, aucune classe ni variable à réécrire.

Trois états au clic : système, clair, sombre. À deux états, impossible de
revenir au réglage du système. Sans valeur mémorisée, la page le suit.

Chargé dans l'en-tête, avant le premier rendu, pour éviter le clignotement.
Le bouton n'existe donc pas encore : libellé posé au DOMContentLoaded, clic
écouté sur le document.
*/
const THEMES = [
  ["", "◐", "Thème : réglage du système"],
  ["light", "☀", "Thème : clair"],
  ["dark", "☾", "Thème : sombre"],
];

function appliquerTheme(valeur) {
  const choisi = THEMES.find(function (theme) {
    return theme[0] === valeur;
  });
  const etat = choisi || THEMES[0];
  document.documentElement.style.colorScheme = etat[0];
  if (etat[0]) {
    localStorage.theme = etat[0];
  } else {
    delete localStorage.theme;
  }

  const bouton = document.getElementById("bascule");
  if (!bouton) {
    return;
  }
  bouton.textContent = etat[1];
  bouton.title = etat[2];
  bouton.setAttribute("aria-label", etat[2] + ", cliquer pour changer");
}

appliquerTheme(localStorage.theme || "");

document.addEventListener("DOMContentLoaded", function () {
  appliquerTheme(localStorage.theme || "");
});

document.addEventListener("click", function (evenement) {
  if (evenement.target.id !== "bascule") {
    return;
  }

  const rang = THEMES.findIndex(function (theme) {
    return theme[0] === (localStorage.theme || "");
  });
  appliquerTheme(THEMES[(rang + 1) % THEMES.length][0]);
});

/*
Vérification de version, en deux temps : le bouton demande d'abord l'accord,
puisque l'appel sort de la machine. L'accord n'est pas mémorisé, la question
revient à chaque fois.
*/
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

/* Le lien vers la page de la version publiée, à la place du bouton. */
function lienNouvelleVersion(versions) {
  const lien = document.createElement("a");
  lien.className = "onglet maj";
  lien.href = versions.url;
  lien.target = "_blank";
  lien.rel = "noopener";
  lien.textContent = versions.publiee + " disponible";
  lien.title = "Version installée : v" + versions.locale;
  return lien;
}

function verifier(bloc) {
  const bouton = boutonMaj();
  bouton.disabled = true;
  bouton.textContent = "vérification...";
  bloc.replaceWith(bouton);

  fetch("/maj")
    .then(function (reponse) {
      return reponse.json();
    })
    .then(function (versions) {
      if (versions.erreur) {
        throw new Error(versions.erreur);
      }
      if (versions.a_jour) {
        bouton.textContent = "à jour (v" + versions.locale + ")";
        bouton.title = "Dernière version publiée : " + versions.publiee;
        return;
      }
      bouton.replaceWith(lienNouvelleVersion(versions));
    })
    .catch(function () {
      bouton.textContent = "forge injoignable";
      bouton.disabled = false;
    });
}

document.addEventListener("click", function (evenement) {
  const cible = evenement.target;
  if (cible.id === "maj") {
    demanderAccord(cible);
  }
  if (cible.id === "maj-oui") {
    verifier(cible.parentNode);
  }
  if (cible.id === "maj-non") {
    cible.parentNode.replaceWith(boutonMaj());
  }
});
