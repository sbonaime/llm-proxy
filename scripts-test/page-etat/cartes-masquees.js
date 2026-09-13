/* Cartes qui quittent la grille faute d'avoir quelque chose à dire. */

const { assert, cartes, base } = require("./commun");

/* 12. Sans traduction ni refus 429, les deux cartes disparaissent. */
afficherTraduction({ ...base, passes_traduction: 0 });
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-traduction"].hidden, true);
assert.strictEqual(cartes["carte-retry"].hidden, true);

/* 13. Un seul 429 la fait revenir : son apparition est le signal. */
afficherRetry({
  ...base, throttle: [], reprises_coupees: 0,
  refus_429: [{ nom: "TPM", total: 1, derniere_il_y_a_secs: 3 }],
});
assert.strictEqual(cartes["carte-retry"].hidden, false);
assert.match(cartes.retry.innerHTML, /429 \[TPM\]/);

/* 14. Une reprise coupée compte aussi, même sans 429 listé. */
afficherRetry({ ...base, throttle: [], reprises_coupees: 2 });
assert.strictEqual(cartes["carte-retry"].hidden, false);

/* 14 bis. Deux relevés identiques n'écrivent la carte qu'une fois. Masquée puis
   remontrée avec le même contenu, elle n'est pas réécrite et l'affiche toujours. */
const unRefus = {
  ...base, throttle: [], reprises_coupees: 0,
  refus_429: [{ nom: "TPM", total: 1, derniere_il_y_a_secs: 3 }],
};
afficherRetry(unRefus);
const ecritures = cartes.retry._ecritures;
afficherRetry(unRefus);
assert.strictEqual(cartes.retry._ecritures, ecritures, "carte réécrite sans changement");
afficherRetry({ ...base, throttle: [], reprises_coupees: 0 });
assert.strictEqual(cartes["carte-retry"].hidden, true);
afficherRetry(unRefus);
assert.strictEqual(cartes["carte-retry"].hidden, false);
assert.strictEqual(cartes.retry._ecritures, ecritures);
assert.match(cartes.retry.innerHTML, /429 \[TPM\]/);
