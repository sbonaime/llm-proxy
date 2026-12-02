/* La carte des fenêtres de contexte : autres noms, pastilles, plis, écarts. */

const { assert, cartes } = require("./commun");

/*
19. Chaque modèle déplie ses autres noms et le pli ouvert par l'utilisateur
    survit au relevé suivant, qui réécrit pourtant la carte entière.
*/
const fenetres = [
  { modele: "openweight-code", fenetre: 262144, conversation: true,
    autres_noms: ["Qwen/Qwen3-Coder-30B-A3B-Instruct", "qwen3-coder-30b-A3b-instruct"] },
  { modele: "openweight-large", fenetre: 131072, autres_noms: ["openai/gpt-oss-120b"], conversation: true },
  { modele: "openweight-medium", fenetre: 128000, autres_noms: ["mistral-small"], conversation: true },
  { modele: "openweight-small", fenetre: 262144, autres_noms: ["ministral-3-8b"], conversation: true, vision: true },
  { modele: "openweight-ocr", fenetre: 16384, autres_noms: ["lightonocr-2-1b"], conversation: true },
  { modele: "openweight-embeddings", fenetre: 8192, autres_noms: ["bge-m3"], conversation: false },
  { modele: "sans-autre-nom", fenetre: 4096, autres_noms: [], conversation: true },
];

afficherFenetres(fenetres);
assert.match(cartes.fenetres.innerHTML, /data-cle="openweight-code"/);
assert.match(cartes.fenetres.innerHTML, /Qwen\/Qwen3-Coder-30B-A3B-Instruct/);
/* Un modèle sans autre nom n'ouvre pas un pli vide. */
assert.doesNotMatch(cartes.fenetres.innerHTML, /data-cle="sans-autre-nom"/);
/* Au-delà des cinq premiers, le reste est lui-même dans un pli. */
assert.match(cartes.fenetres.innerHTML, /data-cle="reste"/);
/* Un modèle qui ne converse pas reste listé, atténué et marqué. */
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="attenue"/g) || []).length, 1,
  "le modèle hors conversation devrait être le seul atténué"
);
assert.match(cartes.fenetres.innerHTML, /openweight-embeddings/);
assert.match(cartes.fenetres.innerHTML, /hors conversation/);
/*
Seul le modèle multimodal porte la pastille, la capacité ne se devinant pas
au nom.
*/
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="badge">vision</g) || []).length, 1,
  "seul le modèle vision devrait porter la pastille"
);

/*
L'état d'un modèle est celui que le proxy a constaté en l'appelant : rouge
s'il refuse, vert s'il a répondu, rien du tout s'il n'a jamais été
appelé. Le troisième cas compte : "inconnu" n'est pas "sain".
*/
afficherFenetres([
  { modele: "openweight-large", fenetre: 131072, autres_noms: [], conversation: true,
    panne: { statut: 503, motif: "Model is temporarily unavailable", depuis_secs: 90, tentatives: 3, tout_albert: false } },
  { modele: "openweight-code", fenetre: 262144, autres_noms: [], conversation: true,
    online: { depuis_secs: 12 } },
  { modele: "openweight-medium", fenetre: 128000, autres_noms: [], conversation: true },
]);
assert.match(cartes.fenetres.innerHTML, /class="badge down"[^>]*>down</);
assert.match(cartes.fenetres.innerHTML, /class="badge online"[^>]*>online</);
assert.match(cartes.fenetres.innerHTML, /title="Model is temporarily unavailable"/);
assert.match(cartes.fenetres.innerHTML, /indisponible depuis 1 min 30 s/);
assert.match(cartes.fenetres.innerHTML, /a répondu il y a moins d'une minute/);
/* Une seule de chaque : le modèle jamais appelé n'en porte aucune. */
for (const [classe, attendu] of [["badge down", 1], ["badge online", 1]]) {
  assert.strictEqual(
    (cartes.fenetres.innerHTML.match(new RegExp('class="' + classe + '"', "g")) || []).length,
    attendu, "mauvais nombre de pastilles " + classe
  );
}

/*
La panne prime sur le vert : un modèle qui a répondu puis est tombé passe
en rouge, sinon la page annoncerait sain un modèle qui refuse.
*/
afficherFenetres([
  { modele: "openweight-large", fenetre: 131072, autres_noms: [], conversation: true,
    online: { depuis_secs: 300 },
    panne: { statut: 502, motif: "Bad Gateway", depuis_secs: 30, tentatives: 2, tout_albert: true } },
]);
assert.match(cartes.fenetres.innerHTML, /class="badge down"/);
assert.doesNotMatch(cartes.fenetres.innerHTML, /class="badge online"/);

/*
Le feu reprend la couleur de `/health/models` ; un modèle sans couleur garde
un rond vide pour l'alignement. Sans aucune couleur, pas de feu du tout.
L'infobulle donne l'âge de la couleur.
*/
afficherFenetres([
  { modele: "openweight-large", fenetre: 131072, autres_noms: [], conversation: true,
    charge: { couleur: "green", depuis_secs: 20 } },
  { modele: "openweight-code", fenetre: 262144, autres_noms: [], conversation: true,
    charge: { couleur: "yellow", depuis_secs: 720 } },
  { modele: "openweight-medium", fenetre: 128000, autres_noms: [], conversation: true, charge: null },
]);
assert.match(cartes.fenetres.innerHTML,
  /class="niv ok[^"]*"><span class="pastille" title="Albert : sous sa limite \(il y a moins d'une minute\)">/);
assert.match(cartes.fenetres.innerHTML,
  /class="niv warn[^"]*"><span class="pastille" title="Albert : proche de sa limite \(il y a 12 min\)">/);
assert.match(cartes.fenetres.innerHTML, /class="niv calme[^"]*"><span class="pastille vide"/);
afficherFenetres([
  { modele: "openweight-large", fenetre: 131072, autres_noms: [], conversation: true, charge: null },
]);
assert.doesNotMatch(cartes.fenetres.innerHTML, /class="niv/);

/* Sans fenêtre annoncée, comme l'audio : le modèle est listé, sans nombre ni
   écart. */
afficherFenetres([
  { modele: "openweight-audio", fenetre: null, declaree: null, autres_noms: [],
    conversation: false },
]);
assert.match(cartes.fenetres.innerHTML, /openweight-audio/);
assert.match(cartes.fenetres.innerHTML, /hors conversation/);
assert.doesNotMatch(cartes.fenetres.innerHTML, /null|class="ecart"/);

/*
La page ne demande la couleur que carte modèles ouverte : `relire` à
l'ouverture, puis `charge` seul. Repliée puis rouverte, elle relit.
*/
const carteModeles = document.getElementById("carte-fenetres");
assert.equal(urlStatus(), "/status");
carteModeles.open = true;
assert.equal(urlStatus(), "/status?charge=relire");
assert.equal(urlStatus(), "/status?charge");
carteModeles.open = false;
assert.equal(urlStatus(), "/status");
carteModeles.open = true;
assert.equal(urlStatus(), "/status?charge=relire");
carteModeles.open = false;

/*
Une fenêtre servie qui n'est pas celle annoncée passe en rouge, avec la
valeur annoncée à côté. Vaut pour n'importe quel modèle, pas seulement celui
où l'écart a été constaté.
*/
afficherFenetres([
  { modele: "openweight-medium", fenetre: 32768, declaree: 128000, autres_noms: [], conversation: true },
  { modele: "openweight-large", fenetre: 131072, declaree: 131072, autres_noms: [], conversation: true },
]);
/* Les séparateurs de milliers sont des espaces insécables : `\s` les couvre. */
assert.match(cartes.fenetres.innerHTML, /class="ecart"[^>]*>32\s768</);
assert.match(cartes.fenetres.innerHTML, /annoncé 128\s000/);
assert.strictEqual(
  (cartes.fenetres.innerHTML.match(/class="ecart"/g) || []).length, 1,
  "seul le modèle en écart devrait passer en rouge"
);
afficherFenetres(fenetres);

function pli(cle) {
  return cartes.fenetres.querySelectorAll("details")
    .find(function (candidat) { return candidat.dataset.cle === cle; });
}
pli("openweight-code").open = true;
pli("reste").open = true;

afficherFenetres(fenetres);
assert.strictEqual(pli("openweight-code").open, true, "le pli du modèle s'est refermé");
assert.strictEqual(pli("reste").open, true, "le pli de fin de liste s'est refermé");
assert.strictEqual(pli("openweight-large").open, false, "un pli fermé s'est ouvert seul");

/*
Table vide : la clé refusée et un Albert injoignable ne se disent pas de la
même façon, la première se corrige dans le .env.
*/
afficherFenetres([], [], null);
assert.match(cartes.fenetres.innerHTML, /Albert était injoignable au démarrage/);

afficherFenetres([], [], { code: 401, depuis_secs: 30 });
assert.match(cartes.fenetres.innerHTML, /clé Albert refusée, HTTP 401/);
