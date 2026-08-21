#!/usr/bin/env node
// Vérifie hors navigateur les deux endroits où la page d'état porte un jugement
// plutôt qu'un chiffre : le verdict du bilan, et le signalement d'un modèle
// ralenti. L'un sert à décider de garder le proxy, l'autre à ne pas lui imputer
// une lenteur d'Albert. Tous deux doivent rester justes, y compris quand la
// réponse honnête est "le direct aurait suffi".
//
// Aucune dépendance : `node scripts-test/test_page_etat.js`. Le script de la
// page est chargé tel quel, avec un DOM réduit à ce qu'il touche.

const fs = require("fs");
const path = require("path");
const assert = require("assert");

// Les cinq fichiers du script, dans l'ordre où `assemblage.rs` les réunit.
const FICHIERS = ["format.js", "quota.js", "cartes.js", "bilan.js", "page.js"];
const source = FICHIERS
  .map((f) => fs.readFileSync(path.join(__dirname, "..", "src", "http", "etat", "js", f), "utf8"))
  .join("");

// Une carte factice. `innerHTML` relit les plis à chaque écriture, comme le
// ferait le navigateur : c'est la seule mécanique du DOM dont la page dépende
// vraiment, le report des plis ouverts d'un relevé au suivant.
function carteFactice() {
  const el = { textContent: "", _html: "", _plis: [] };
  Object.defineProperty(el, "innerHTML", {
    get: () => el._html,
    set(html) {
      el._html = html;
      el._plis = [...html.matchAll(/<details[^>]*data-cle="([^"]+)"/g)]
        .map((m) => ({ open: false, dataset: { cle: m[1] } }));
    },
  });
  el.querySelectorAll = (selecteur) =>
    selecteur === "details[open]" ? el._plis.filter((p) => p.open) : el._plis;
  return el;
}

const cartes = {};
globalThis.document = {
  getElementById: (id) => (cartes[id] = cartes[id] || carteFactice()),
  querySelector: () => ({ textContent: "" }),
  querySelectorAll: () => [],
};
globalThis.window = { addEventListener() {} };
globalThis.setInterval = () => 0;
// Le premier relevé part au chargement du script : il est neutralisé ici, la
// vérification appelant elle-même la fonction d'affichage.
globalThis.fetch = () => ({ then: () => ({ then: () => ({ catch() {} }) }) });

eval(source);

const base = {
  requetes_traitees: 0,
  corrections: [],
  refus_429: [],
  erreurs_client: [],
  passes_traduction: 0,
  fonctionne_depuis_secs: 3600,
};

// 1. Aucun trafic : rien à comparer, et la carte ne fabrique pas de verdict.
afficherBilan(base);
assert.match(cartes.bilan.innerHTML, /rien à comparer/);
assert.strictEqual(cartes["note-bilan"].textContent, "");

// 2. Trafic propre : le direct aurait fait aussi bien, et la carte le dit.
afficherBilan({ ...base, requetes_traitees: 500 });
assert.match(cartes["note-bilan"].textContent, /aurait fait aussi bien/);

// 3. Tous les axes actifs. Les 429 rendus au client sont des échecs du proxy :
//    ils se retranchent de ce qu'il revendique avoir encaissé.
afficherBilan({
  ...base,
  requetes_traitees: 200,
  passes_traduction: 400,
  corrections: [
    { nom: "system_replie", total: 15 },          // rejet Albert : échec certain
    { nom: "tool_calls_xml", total: 9 },          // redressement : échec probable
    { nom: "arguments_json_irreparables", total: 4 }, // échec du proxy lui-même
  ],
  refus_429: [{ nom: "TPM", total: 30, derniere_il_y_a_secs: 5 }],
  erreurs_client: [{ nom: "429", total: 2 }, { nom: "500", total: 9 }],
});
const note = cartes["note-bilan"].textContent;
assert.match(note, /15 requêtes refusées en 400/);
assert.match(note, /28 refus 429 pour le client/); // 30 essuyés moins 2 rendus
assert.match(note, /400 passes/);
assert.match(note, /9 réponses bancales/);
// Les quatre échecs du proxy ne se comptent d'aucun côté.
assert.doesNotMatch(note, /\b13 réponses|\b19 requêtes/);
assert.match(cartes.bilan.innerHTML, /sur 30 essuyé\(s\), 2 rendu\(s\) au client/);

// 4. Albert devenu conforme : les corrections s'éteignent, les raisons
//    structurelles subsistent. C'est l'état que le harnais d'Albert vise.
afficherBilan({ ...base, requetes_traitees: 200, passes_traduction: 400 });
assert.match(cartes["note-bilan"].textContent, /Rien à corriger/);
assert.doesNotMatch(cartes["note-bilan"].textContent, /refusées en 400/);

// --- Signalement des modèles ralentis ------------------------------------

const modele = (nom, minute, habituel, creux) => ({
  modele: nom, requetes: 12, requetes_minute: 6,
  latence_p50_ms: null, latence_p95_ms: null, pic_contexte_pct: null,
  debit_minute: minute, debit_habituel: habituel,
  debit_creux: creux === undefined ? minute : creux,
});

// 5. Débit effondré face à l'ordinaire du modèle : signalé, et nommé.
afficherModeles([modele("openweight-code", 2, 22), modele("openweight-medium", 45, 47)]);
assert.match(cartes["note-modeles"].textContent, /openweight-code débite 2 jetons\/s contre 22/);
// La comparaison reste dans la note, pas sur la ligne, qui n'a pas la place.
assert.doesNotMatch(cartes.modeles.innerHTML, /au lieu de/);
assert.doesNotMatch(cartes["note-modeles"].textContent, /openweight-medium/);
assert.match(cartes.modeles.innerHTML, /🐢/);

// 6. Un modèle lent par nature n'est pas un modèle ralenti : la comparaison
//    porte sur son propre ordinaire, jamais sur un seuil absolu.
afficherModeles([modele("openweight-lent", 3, 4)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

// 7. Sans ordinaire connu (trop peu d'appels), aucun verdict.
afficherModeles([modele("openweight-neuf", 2, null)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

// 8. Moyenne flatteuse, creux profond : irrégulier, pas ralenti. C'est le cas
//    que la moyenne seule laissait passer.
afficherModeles([modele("openweight-code", 30, 32, 4)]);
assert.match(cartes["note-modeles"].textContent, /irrégulier, jusqu'à 4 jetons\/s/);
assert.match(cartes.modeles.innerHTML, /〰️/);
assert.doesNotMatch(cartes.modeles.innerHTML, /🐢/);

// 9. Ralenti et creux à la fois : un seul signe, le plus grave.
afficherModeles([modele("openweight-code", 2, 40, 1)]);
assert.match(cartes.modeles.innerHTML, /🐢/);
assert.doesNotMatch(cartes.modeles.innerHTML, /〰️/);

// 10. Sous un jeton par seconde, la division entière donne zéro : l'afficher
//     tel quel laissait croire à un modèle muet.
afficherModeles([modele("openweight-code", 0, 5, 0)]);
assert.match(cartes.modeles.innerHTML, /moins de 1 j\/s/);
assert.doesNotMatch(cartes.modeles.innerHTML, /\b0 j\/s/);
assert.match(cartes["note-modeles"].textContent, /moins de 1 jeton\/s contre 5 d'ordinaire/);

// 11. Carte clients : un glyphe par nombre, aucun mot d'unité, et le kilojeton
//     au-delà de dix mille pour ne pas ronger la ligne.
afficherClients([
  { client: "Charm-Crush/0.88.0", requetes: 412, corrections: 0, jetons_entree_minute: 1840 },
  { client: "claude-cli/1.2.3", requetes: 308, corrections: 212, jetons_entree_minute: 52683 },
]);
assert.match(cartes.clients.innerHTML, /📥 412/);
assert.match(cartes.clients.innerHTML, /🔧 212/);
// `\s` et non une espace : toLocaleString sépare les milliers par une espace
// fine insécable, invisible à la lecture du fichier.
assert.match(cartes.clients.innerHTML, /1\s840 j\/min/);
assert.match(cartes.clients.innerHTML, /53 kj\/min/);
assert.doesNotMatch(cartes.clients.innerHTML, /correction|appels/);

// --- Cartes qui quittent la grille faute d'avoir quelque chose à dire ------

// 12. Sans traduction ni refus 429, les deux cartes disparaissent.
afficherTraduction({ ...base, passes_traduction: 0 });
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-traduction"].hidden, true);
assert.strictEqual(cartes["carte-retry"].hidden, true);

// 13. Un seul 429 la fait revenir : son apparition est le signal.
afficherRetry({
  ...base, throttle: [], reprises_coupees: 0,
  refus_429: [{ nom: "TPM", total: 1, derniere_il_y_a_secs: 3 }],
});
assert.strictEqual(cartes["carte-retry"].hidden, false);
assert.match(cartes.retry.innerHTML, /429 \[TPM\]/);

// 14. Une reprise coupée compte aussi, même sans 429 listé.
afficherRetry({ ...base, throttle: [], reprises_coupees: 2 });
assert.strictEqual(cartes["carte-retry"].hidden, false);

// 15. La traduction revient dès la première passe.
afficherTraduction({
  ...base, passes_traduction: 2, fidelite_pct: 100,
  expansion_messages_pct: null, stop_reasons: [], pertes_traduction: [],
});
assert.strictEqual(cartes["carte-traduction"].hidden, false);

// 16. Un modèle qui a essuyé des 429 sans jamais abandonner n'a pas de ligne
//     de throttle : elle affichait "jamais · dernier abandon", une bonne
//     nouvelle écrite comme un avertissement.
afficherRetry({
  ...base, reprises_coupees: 0,
  refus_429: [{ nom: "TPM", total: 4, derniere_il_y_a_secs: 63 }],
  throttle: [{
    modele: "openweight-code", cooldown_restant_secs: null,
    dernier_429_il_y_a_secs: 63, dernier_abandon_il_y_a_secs: null,
  }],
});
assert.match(cartes.retry.innerHTML, /429 \[TPM\]/);
assert.doesNotMatch(cartes.retry.innerHTML, /dernier abandon/);

// 17. Un cooldown armé, lui, se voit toujours.
afficherRetry({
  ...base, reprises_coupees: 0, refus_429: [],
  throttle: [{
    modele: "openweight-code", cooldown_restant_secs: 42,
    dernier_429_il_y_a_secs: 5, dernier_abandon_il_y_a_secs: 5,
  }],
});
assert.match(cartes.retry.innerHTML, /🛑/);
assert.strictEqual(cartes["carte-retry"].hidden, false);

// 18. Trop peu d'appels dans la minute pour parler d'irrégularité.
const rare = modele("openweight-rare", 30, 32, 4);
rare.requetes_minute = 2;
afficherModeles([rare]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

// 19. Chaque modèle déplie ses autres noms, et le pli ouvert par l'utilisateur
//     survit au relevé suivant, qui réécrit pourtant la carte entière.
const fenetres = [
  { modele: "openweight-code", fenetre: 262144, conversation: true,
    autres_noms: ["Qwen/Qwen3-Coder-30B-A3B-Instruct", "qwen3-coder-30b-A3b-instruct"] },
  { modele: "openweight-large", fenetre: 131072, autres_noms: ["openai/gpt-oss-120b"], conversation: true },
  { modele: "openweight-medium", fenetre: 128000, autres_noms: ["mistral-small"], conversation: true },
  { modele: "openweight-small", fenetre: 262144, autres_noms: ["ministral-3-8b"], conversation: true },
  { modele: "openweight-ocr", fenetre: 16384, autres_noms: ["lightonocr-2-1b"], conversation: true },
  { modele: "openweight-embeddings", fenetre: 8192, autres_noms: ["bge-m3"], conversation: false },
  { modele: "sans-autre-nom", fenetre: 4096, autres_noms: [], conversation: true },
];

afficherFenetres(fenetres);
assert.match(cartes.fenetres.innerHTML, /data-cle="openweight-code"/);
assert.match(cartes.fenetres.innerHTML, /Qwen\/Qwen3-Coder-30B-A3B-Instruct/);
// Un modèle sans autre nom n'ouvre pas un pli vide.
assert.doesNotMatch(cartes.fenetres.innerHTML, /data-cle="sans-autre-nom"/);
// Au-delà des cinq premiers, le reste est lui-même dans un pli.
assert.match(cartes.fenetres.innerHTML, /data-cle="reste"/);
// Un modèle qui ne converse pas reste listé, atténué et marqué.
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="attenue"/g) || []).length, 1,
  "le modèle hors conversation devrait être le seul atténué"
);
assert.match(cartes.fenetres.innerHTML, /openweight-embeddings/);
assert.match(cartes.fenetres.innerHTML, /hors conversation/);

const pli = (cle) => cartes.fenetres.querySelectorAll("details")
  .find((p) => p.dataset.cle === cle);
pli("openweight-code").open = true;
pli("reste").open = true;

afficherFenetres(fenetres);
assert.strictEqual(pli("openweight-code").open, true, "le pli du modèle s'est refermé");
assert.strictEqual(pli("reste").open, true, "le pli de fin de liste s'est refermé");
assert.strictEqual(pli("openweight-large").open, false, "un pli fermé s'est ouvert seul");

console.log("page d'état : 22 états vérifiés");
