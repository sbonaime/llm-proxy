/* Les cartes retry et traduction. Le dernier cas est un cas de la carte des
   modèles : il reste ici pour garder l'ordre d'exécution d'origine. */

const { assert, cartes, base, modele } = require("./commun");

/* 15. La traduction revient dès la première passe. */
afficherTraduction({
  ...base, passes_traduction: 2, fidelite_pct: 100,
  expansion_messages_pct: null, stop_reasons: [], pertes_traduction: [],
});
assert.strictEqual(cartes["carte-traduction"].hidden, false);

/*
16. Un modèle qui a essuyé des 429 sans jamais abandonner n'a pas de ligne
    de throttle : elle affichait "jamais · dernier abandon", une bonne
    nouvelle écrite comme un avertissement.
*/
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

/* 17. Un cooldown armé, lui, se voit toujours. */
afficherRetry({
  ...base, reprises_coupees: 0, refus_429: [],
  throttle: [{
    modele: "openweight-code", cooldown_restant_secs: 42,
    dernier_429_il_y_a_secs: 5, dernier_abandon_il_y_a_secs: 5,
  }],
});
assert.match(cartes.retry.innerHTML, /🛑/);
assert.strictEqual(cartes["carte-retry"].hidden, false);

/* 18. Trop peu d'appels dans la minute pour parler d'irrégularité. */
const rare = modele("openweight-rare", 30, 32, 4);
rare.requetes_minute = 2;
afficherModeles([rare]);
assert.strictEqual(cartes["note-modeles"].textContent, "");
