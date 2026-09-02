/* Signalement des modèles ralentis, et la carte des clients. */

const { assert, cartes, modele } = require("./commun");

/* 5. Débit effondré face à l'ordinaire du modèle : signalé, et nommé. */
afficherModeles([modele("openweight-code", 2, 22), modele("openweight-medium", 45, 47)]);
assert.match(cartes["note-modeles"].textContent, /openweight-code débite 2 jetons\/s contre 22/);
/* La comparaison reste dans la note, pas sur la ligne, qui n'a pas la place. */
assert.doesNotMatch(cartes.modeles.innerHTML, /au lieu de/);
assert.doesNotMatch(cartes["note-modeles"].textContent, /openweight-medium/);
assert.match(cartes.modeles.innerHTML, /🐢/);

/*
6. Un modèle lent par nature n'est pas un modèle ralenti : la comparaison
   porte sur son propre ordinaire, jamais sur un seuil absolu.
*/
afficherModeles([modele("openweight-lent", 3, 4)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/* 7. Sans ordinaire connu (trop peu d'appels), aucun verdict. */
afficherModeles([modele("openweight-neuf", 2, null)]);
assert.strictEqual(cartes["note-modeles"].textContent, "");

/*
8. Moyenne flatteuse, creux profond : irrégulier, pas ralenti. C'est le cas
   que la moyenne seule laissait passer.
*/
afficherModeles([modele("openweight-code", 30, 32, 4)]);
assert.match(cartes["note-modeles"].textContent, /irrégulier, jusqu'à 4 jetons\/s/);
assert.match(cartes.modeles.innerHTML, /〰️/);
assert.doesNotMatch(cartes.modeles.innerHTML, /🐢/);

/* 9. Ralenti et creux à la fois : un seul signe, le plus grave. */
afficherModeles([modele("openweight-code", 2, 40, 1)]);
assert.match(cartes.modeles.innerHTML, /🐢/);
assert.doesNotMatch(cartes.modeles.innerHTML, /〰️/);

/*
10. Sous un jeton par seconde, la division entière donne zéro : l'afficher
    tel quel laissait croire à un modèle muet.
*/
afficherModeles([modele("openweight-code", 0, 5, 0)]);
assert.match(cartes.modeles.innerHTML, /moins de 1 j\/s/);
assert.doesNotMatch(cartes.modeles.innerHTML, /\b0 j\/s/);
assert.match(cartes["note-modeles"].textContent, /moins de 1 jeton\/s contre 5 d'ordinaire/);

/*
11. Carte clients : un glyphe par nombre, aucun mot d'unité, et le kilojeton
    au-delà de dix mille pour ne pas ronger la ligne.
*/
afficherClients([
  { client: "Charm-Crush/0.88.0", requetes: 412, corrections: 0, jetons_entree_minute: 1840 },
  { client: "claude-cli/1.2.3", requetes: 308, corrections: 212, jetons_entree_minute: 52683 },
]);
assert.match(cartes.clients.innerHTML, /📥 412/);
assert.match(cartes.clients.innerHTML, /🔧 212/);
/*
`\s` et non une espace : toLocaleString sépare les milliers par une espace
fine insécable, invisible à la lecture du fichier.
*/
assert.match(cartes.clients.innerHTML, /1\s840 j\/min/);
assert.match(cartes.clients.innerHTML, /53 kj\/min/);
assert.doesNotMatch(cartes.clients.innerHTML, /correction|appels/);
