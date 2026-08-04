/* Le traceur : chaque étape s'inscrit quand elle entre à l'écran, comme une
   ligne que le proxy viendrait d'écrire. La page reste entièrement lisible
   sans ce script, et sans mouvement si l'utilisateur en a demandé moins. */

const etapes = document.querySelectorAll(".etape");
const sansMouvement = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

if (sansMouvement) {
  etapes.forEach((etape) => etape.classList.add("vue"));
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
  etapes.forEach((etape) => observateur.observe(etape));
}
