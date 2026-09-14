/* Le traceur : chaque section s'inscrit quand elle entre à l'écran, comme une
   ligne que le proxy viendrait d'écrire. La page reste entièrement lisible
   sans ce script et sans mouvement si l'utilisateur en a demandé moins. */

const sections = document.querySelectorAll(".feat");
const sansMouvement = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

if (sansMouvement) {
  sections.forEach((section) => section.classList.add("vue"));
} else {
  const observateur = new IntersectionObserver(
    (entrees) => {
      entrees.forEach((entree) => {
        if (!entree.isIntersecting) return;
        entree.target.classList.add("vue");
        observateur.unobserve(entree.target);
      });
    },
    { rootMargin: "0px 0px -12% 0px" }
  );
  sections.forEach((section) => observateur.observe(section));
}
