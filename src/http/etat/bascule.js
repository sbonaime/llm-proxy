// Bascule clair/sombre, partagée par la page d'état et le bac à sable.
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
