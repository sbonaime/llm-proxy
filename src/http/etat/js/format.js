// Mise en forme : nombres, durées, lignes de journal, icônes.

// Plafond de jetons par minute relevé sur le compte, null tant que le proxy
// n'en connaît aucun. Sans lui, la carte quota montre la consommation sans
// pourcentage : un dénominateur inventé donnerait une fausse marge.
let PLAFOND = null;

/* Icônes reprises du journal du proxy : une ligne de la page se reconnaît à la
   même chose qu'une ligne de `journalctl`. */
const ICONE_CORRECTION = {
  tool_calls_xml: "🔧", tool_calls_crochets: "🔧", tool_choice_auto_ajoute: "🔧",
  identifiants_raccourcis: "🔧", noms_outils_ecartes: "🧹",
  tool_calls_vides_retires: "🧹", outils_vides_retires: "🧹",
  tool_choice_orphelin_retire: "🧹", arguments_json_repares: "🩹",
  tour_assistant_insere: "🩹", system_replie: "🩹",
  arguments_json_irreparables: "⚠️"
};

/* Corrections dont l'absence fait échouer la requête : Albert la refuse en 400.
   Les autres seraient reparties vers le client sans erreur HTTP, gênantes pour
   lui seulement s'il appelle des outils. Les confondre créditerait le proxy
   d'échecs qui n'auraient peut-être pas eu lieu.

   Une étiquette absente de cette liste compte comme simple redressement : une
   correction ajoutée plus tard revendiquera trop peu plutôt que trop. */
const REJET_ALBERT = [
  "outils_vides_retires",       // 400 "`tools` must not be an empty array"
  "tool_choice_orphelin_retire", // 400 "When using `tool_choice`, `tools` must be set"
  "system_replie",              // 400 "Unexpected role 'system' after role 'assistant'"
  "tool_calls_vides_retires"    // `tool_calls: []`, refusé par Albert
];

/* Refusées par le tokenizer Mistral, acceptées ailleurs : mesuré le 2026-09-02,
   openweight-medium et -small refusent, -large (gpt-oss) et -code (Qwen)
   répondent 200. La correction s'applique partout, elle ne sert que sur les
   premiers, et le proxy ne sait pas lequel il sert sans nommer les modèles. */
const REJET_TOKENIZER = [
  "tour_assistant_insere",      // "Unexpected role 'user' after role 'tool'"
  "identifiants_raccourcis"     // identifiant de tool call au-delà de 9 caractères
];

/* Le proxy a échoué lui aussi : ne compte d'aucun côté. */
const ECHEC_PROXY = ["arguments_json_irreparables"];

const ICONE_ENDPOINT = {
  "/v1/messages": "📥", "/v1/chat/completions": "📥",
  "/v1/messages/count_tokens": "🔢", "/v1/models": "📚",
  "/api/v1/models": "📚", "/v1/audio/transcriptions": "🎙️"
};

/* Poids optique de chaque glyphe, pour la classe CSS qui le corrige. Les
   absents sont de poids moyen, qui sert de référence. */
const POIDS = {
  "🛑": "plein", "❌": "plein", "🛟": "plein",
  "🔧": "fin", "🧹": "fin", "🩹": "fin", "✂️": "fin", "🗑️": "fin", "🔀": "fin",
  "〰️": "fin"
};

function texte(valeur) {
  return String(valeur).replace(/[&<>"]/g, function (c) {
    return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c];
  });
}

function nombre(n) { return n.toLocaleString("fr-FR"); }

/* `avecSecondes` à faux coupe les secondes au-delà de la minute. Un décompte
   les garde, c'est ce qu'on y regarde ; une ancienneté les perd, elles n'y
   changent aucune lecture et font clignoter la ligne à chaque relevé. */
function duree(secondes, avecSecondes) {
  const j = Math.floor(secondes / 86400);
  const h = Math.floor((secondes % 86400) / 3600);
  const m = Math.floor((secondes % 3600) / 60);
  const s = secondes % 60;
  if (j > 0) { return j + " j " + h + " h"; }
  if (h > 0) { return h + " h " + m + " min"; }
  if (m > 0) { return m + " min" + (avecSecondes === false ? "" : " " + s + " s"); }
  return s + " s";
}

function secondes(ms) {
  return ms >= 1000 ? (ms / 1000).toFixed(1) + " s" : ms + " ms";
}

function anciennete(s) { return s === null ? "jamais" : "il y a " + duree(s, false); }

/* Une ligne de journal : niveau ou icône, clé, valeur, complément.
   Un mot de niveau est en capitales latines ; tout le reste est une icône et
   reçoit la colonne étroite.

   `titre` pose une infobulle sur le libellé, pour ce qui mérite d'être
   consultable sans encombrer la ligne. Elle est marquée `data-fixe` afin que
   la pose automatique sur les textes coupés ne vienne pas l'effacer. */
function ligne(niveau, marque, cle, valeur, suffixe, titre) {
  const mot = /^[A-Z]+$/.test(marque);
  const classe = mot ? "" : " icone " + (POIDS[marque] || "moyen");
  const bulle = titre ? ' data-fixe title="' + texte(titre) + '"' : "";
  return '<div class="ligne">'
    + '<span class="niv ' + niveau + classe + '">' + marque + "</span>"
    + '<span class="cle"' + bulle + ">" + texte(cle) + "</span>"
    + '<span class="val">' + valeur + "</span>"
    + (suffixe ? '<span class="suffixe">' + suffixe + "</span>" : "")
    + "</div>";
}

function vide(message) { return '<p class="rien">' + texte(message) + "</p>"; }

/* Consommation d'un client sur la minute. Au-delà de dix mille, le millier est
   une précision inutile pour comparer deux agents, et "52 683" ronge la ligne :
   on passe au kilojeton. Le quota, lui, garde ses chiffres exacts, une marge
   restante s'y comptant à l'appel près. */
function jetonsMinute(n) {
  return n >= 10000
    ? Math.round(n / 1000) + " kj/min"
    : nombre(n) + " j/min";
}

/* Grandeur physique dans l'unité qui la rend lisible : une session ordinaire
   pèse quelques wattheures, et "0,003 kWh" ne se lit pas.

   Un appel de deux jetons pèse quatre dix-millièmes de wattheure : sous le
   dixième, le seuil est affiché plutôt qu'un "0,0" qui se lirait comme une
   absence de consommation. Écrit en toutes lettres, `ligne` insérant la valeur
   sans échappement : un "<" y ouvrirait une balise. */
function petiteUnite(valeur, grande, petite) {
  const decimale = function (n, chiffres) { return n.toFixed(chiffres).replace(".", ","); };
  if (valeur >= 1) { return decimale(valeur, 2) + " " + grande; }
  const mille = valeur * 1000;
  if (mille >= 10) { return Math.round(mille) + " " + petite; }
  if (mille >= 0.1) { return decimale(mille, 1) + " " + petite; }
  return "sous 0,1 " + petite;
}

function somme(compteurs) {
  return compteurs.reduce(function (total, c) { return total + c.total; }, 0);
}

function chaleur(part) {
  if (part >= 85) { return "chaud"; }
  if (part >= 60) { return "tiede"; }
  return "";
}
