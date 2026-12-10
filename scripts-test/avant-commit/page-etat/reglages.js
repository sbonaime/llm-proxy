/* La bascule de thème du bandeau et la carte des réglages. */

const fs = require("fs");
const path = require("path");
const { assert, cartes } = require("./commun");

/* 47. La bascule de thème tourne sur trois états et revient au système. */
const ecouteurs = {};
document.addEventListener = (type, f) => { (ecouteurs[type] = ecouteurs[type] || []).push(f); };
document.documentElement = { style: {} };
(0, eval)(fs.readFileSync(
  path.join(__dirname, "..", "..", "..", "src", "http", "etat", "bandeau.js"), "utf8"));

function cliquerBascule() {
  ecouteurs.click.forEach((f) => f({ target: { id: "bascule" } }));
  return document.documentElement.style.colorScheme;
}

/* Sans choix mémorisé, la page suit le système et le bouton l'annonce. */
assert.strictEqual(document.documentElement.style.colorScheme, "");
assert.strictEqual(cartes.bascule.textContent, "◐");
/* Système, puis clair, puis sombre, puis retour au système. */
assert.strictEqual(cliquerBascule(), "light");
assert.strictEqual(localStorage.theme, "light");
assert.strictEqual(cliquerBascule(), "dark");
assert.strictEqual(cliquerBascule(), "");
/* Retour au système : le choix mémorisé disparaît. */
assert.strictEqual(localStorage.theme, undefined);

/* 22. Carte config : l'écoute passe en tête et ce qui est coupé se replie. */
afficherConfig(
  {
    ecoute: "127.0.0.1:8080", flux: true, prefixe_modeles: true, passthrough: false,
    jeton_api: false, repli_defaut: "openweight-medium", raisonnement: "defaut",
    timeout_secs: 300, lissage: 25, spreader: true, reprise_panne_secs: 60,
    correction_appels_texte: true, retrait_tool_calls_vides: false,
    tool_call_id_rewrite: false, tool_user_bridge: false,
    fichier: "~/.env",
  },
  { retry_actif: true },
);
/* Écoute locale : pas de ligne, la barre d'adresse le dit déjà. */
assert.ok(!cartes.config.innerHTML.includes("écoute"));
/* Quatre réglages coupés : passthrough, tool_calls vides, identifiants, pont. */
assert.match(cartes.config.innerHTML, /<summary>4 réglages coupés<\/summary>/);
assert.match(cartes.config.innerHTML, /appels d'outil écrits dans le texte.*convertis/);
assert.match(cartes.config.innerHTML, /puis toutes les 60 s sur panne/);

/*
22 bis. Hors de la boucle locale et sans jeton, l'écoute est un
avertissement : c'est la clé Albert qui est servie à qui atteint le port.
*/
afficherConfig(
  {
    ecoute: "0.0.0.0:8080", flux: false, prefixe_modeles: false, passthrough: false,
    jeton_api: false, repli_defaut: "openweight-medium", raisonnement: "defaut",
    timeout_secs: 300, lissage: 0, spreader: false, reprise_panne_secs: 60,
  },
  { retry_actif: false },
);
/*
Hors boucle locale et sans jeton, la ligne passe en tête, en avertissement :
la page est servie sur la boucle locale, elle seule peut le signaler.
*/
assert.match(cartes.config.innerHTML, /^<div class="ligne"><span class="niv warn[^>]*>🌐/);
assert.match(cartes.config.innerHTML, /ouvert sur le réseau, la clé Albert avec/);
assert.match(cartes.config.innerHTML, /<summary>9 réglages coupés<\/summary>/);

/*
22 ter. Même adresse, jeton exigé : une installation correcte, pas une
alerte. Ce qui déclenche l'avertissement, c'est la clé Albert sans garde.
*/
afficherConfig(
  {
    ecoute: "0.0.0.0:8080", flux: true, prefixe_modeles: true, passthrough: false,
    jeton_api: true, repli_defaut: "openweight-medium", raisonnement: "defaut",
    timeout_secs: 300, lissage: 25, spreader: true, reprise_panne_secs: 60,
  },
  { retry_actif: true },
);
assert.match(cartes.config.innerHTML, /niv info[^>]*>🌐/);
assert.match(cartes.config.innerHTML, /réseau, jeton exigé/);
/* PROXY_HOST=localhost vaut la boucle locale : pas de ligne du tout. */
afficherConfig(
  {
    ecoute: "localhost:8080", jeton_api: false, repli_defaut: "m", raisonnement: "defaut",
    timeout_secs: 300, lissage: 0, spreader: false, flux: true, prefixe_modeles: true,
    passthrough: false, reprise_panne_secs: 60,
  },
  { retry_actif: true },
);
assert.ok(!cartes.config.innerHTML.includes("écoute"));

/* 23. Le hash choisit la vue : bilan sur #vue-bilan, direct pour tout le reste. */
assert.strictEqual(vueDepuisHash(""), "direct");
assert.strictEqual(vueDepuisHash("#vue-bilan"), "bilan");
assert.strictEqual(vueDepuisHash("#autre"), "direct");

/* 24. Début des cumuls : la date quand le proxy les conserve. */
assert.strictEqual(depuisLibelle({ compte_depuis: null }), "depuis le démarrage");
assert.strictEqual(depuisLibelle({ compte_depuis: "2026-09-13T10:00:00Z" }), "depuis le 13 sept.");
