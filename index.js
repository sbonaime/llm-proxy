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

/* Le schéma : à chaque tour, un autre client documenté envoie la requête.
   Tous parlent OpenAI, sauf ceux de la table des formats. */
const clients = ["Claude Code", "Crush", "DBeaver", "DeepSeek Harness", "Goose", "Hermes Agent",
  "jcode", "Mistral Vibe", "OpenCode", "Pi", "QwenCode"];
const formats = { "Claude Code": "Anthropic", DBeaver: "Responses" };
const departs = document.querySelectorAll(".p1");
let tour = 0;

departs.forEach((depart) =>
  depart.addEventListener("animationiteration", () => {
    tour = (tour + 1) % clients.length;
    const format = formats[clients[tour]] ?? "OpenAI";
    document.querySelectorAll(".client").forEach((nom) => (nom.textContent = clients[tour]));
    departs.forEach((pilule) => {
      pilule.querySelector("text").textContent = format;
      pilule.classList.toggle("natif", format === "OpenAI");
    });
  })
);
