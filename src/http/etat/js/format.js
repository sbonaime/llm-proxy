/* Mise en forme : nombres, durées, lignes de journal, icônes. */

/*
Plafond de jetons par minute relevé sur le compte, null tant que le proxy
n'en connaît aucun. Sans lui, la carte quota montre la consommation sans
pourcentage : un dénominateur inventé donnerait une fausse marge.

C'est le plus bas plafond du compte, celui qui sert de repli. Il ne vaut
comme dénominateur que pour un modèle dont on ignore le sien.
*/
let PLAFOND = null;

/* Les plafonds rattachés à leur modèle, quand la déduction par rang a réussi. */
let PLAFONDS_MODELES = {};

/* Pose les deux d'un coup, à chaque relevé. Une fonction plutôt qu'une
   affectation directe : le script est évalué à part, ses `let` ne sortent pas
   de cette portée et resteraient hors de portée des vérifications. */
function poserPlafonds(commun, parModele) {
  PLAFOND = commun || null;
  PLAFONDS_MODELES = {};
  (parModele || []).forEach(function (pose) {
    PLAFONDS_MODELES[pose.modele] = pose.valeur;
  });
}

/*
Le plafond qui s'applique à un modèle. Le repli commun ne sert qu'à défaut :
mesurer deepseek-v4-flash, à 246 000, contre le repli à 128 000 doublait sa
part et annonçait un 429 certain à 44 % de son quota.
*/
function plafondDe(modele) {
  return PLAFONDS_MODELES[modele] || PLAFOND;
}

/* Icônes reprises du journal du proxy : une ligne de la page se reconnaît à la
   même chose qu'une ligne de `journalctl`. */
const ICONE_CORRECTION = {
  tool_calls_xml: "🔧", tool_calls_crochets: "🔧", tool_calls_dsml: "🔧",
  tool_choice_auto_ajoute: "🔧",
  identifiants_conformes: "🔧", noms_outils_ecartes: "🧹",
  tool_calls_vides_retires: "🧹", outils_vides_retires: "🧹",
  tool_choice_orphelin_retire: "🧹", arguments_json_repares: "🩹",
  tour_assistant_insere: "🩹", system_replie: "🩹",
  max_tokens_rabote: "✂", arguments_json_irreparables: "⚠️"
};

/* Corrections dont l'absence fait échouer la requête : Albert la refuse en 400.
   Les autres seraient reparties sans erreur HTTP. Une étiquette absente de
   cette liste compte comme simple redressement, donc revendique trop peu. */
const REJET_ALBERT = [
  "outils_vides_retires",       // 400 "`tools` must not be an empty array"
  "tool_choice_orphelin_retire", // 400 "When using `tool_choice`, `tools` must be set"
  "system_replie"               // 400 "Unexpected role 'system' after role 'assistant'"
];
/* tool_calls_vides_retires en est sorti le 2026-09-04 : les six modèles
   acceptent `tool_calls: []`, trois passes chacun, relevé dans
   scripts-test/utilite-proxy/resultats/. Le retrait reste utile par
   prudence, mais il n'évite plus de 400. */

/* Refusées par le tokenizer Mistral, acceptées ailleurs : mesuré le 2026-09-02,
   openweight-medium et -small refusent, -large (gpt-oss) et -code (Qwen)
   répondent 200. La correction s'applique partout, elle ne sert que sur les
   premiers et le proxy ne sait pas lequel il sert sans nommer les modèles. */
const REJET_TOKENIZER = [
  "tour_assistant_insere",      // "Unexpected role 'user' after role 'tool'"
  "identifiants_conformes"      // identifiant de tool call hors ^[a-zA-Z0-9]{9}$
];

/* Le proxy a échoué lui aussi : ne compte d'aucun côté. */
const ECHEC_PROXY = ["arguments_json_irreparables"];

const ICONE_ENDPOINT = {
  "/v1/messages": "📥", "/v1/chat/completions": "📥",
  "/v1/messages/count_tokens": "🔢", "/v1/models": "📚",
  "/api/v1/models": "📚", "/v1/audio/transcriptions": "🎙️",
  "/v1/embeddings": "🧭", "/v1/rerank": "🧭",
  "/v1/collections": "🗂️", "/v1/documents": "🗂️", "/v1/chunks": "🗂️", "/v1/search": "🧭"
};

/* Poids optique de chaque glyphe, pour la classe CSS qui le corrige. Les
   absents sont de poids moyen, qui sert de référence. */
const POIDS = {
  "🛑": "plein", "❌": "plein", "🛟": "plein",
  "🔧": "fin", "🧹": "fin", "🩹": "fin", "✂️": "fin", "🗑️": "fin", "🔀": "fin",
  "〰️": "fin"
};

function texte(valeur) {
  return String(valeur).replace(/[&<>"]/g, function (caractere) {
    return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[caractere];
  });
}

function nombre(valeur) {
  return valeur.toLocaleString("fr-FR");
}

/* Le même nombre en écriture courte, pour les colonnes étroites : 246000 devient
   246K. L'espace et la minuscule que pose le français sont repris, "246 k" au
   bout d'une barre se lisant comme deux valeurs. */
function nombreCourt(valeur) {
  return valeur.toLocaleString("fr-FR", { notation: "compact", maximumFractionDigits: 1 })
    .replace(/\s/g, "").replace("k", "K");
}

/* `avecSecondes` à faux coupe les secondes au-delà de la minute. Un décompte
   les garde, c'est ce qu'on y regarde ; une ancienneté les perd, elles n'y
   changent aucune lecture et font clignoter la ligne à chaque relevé. */
function duree(secondes, avecSecondes) {
  const jours = Math.floor(secondes / 86400);
  const heures = Math.floor((secondes % 86400) / 3600);
  const minutes = Math.floor((secondes % 3600) / 60);
  const reste = secondes % 60;
  if (jours > 0) {
    return jours + " j " + heures + " h";
  }
  if (heures > 0) {
    return heures + " h " + minutes + " min";
  }
  if (minutes > 0 && avecSecondes === false) {
    return minutes + " min";
  }
  if (minutes > 0) {
    return minutes + " min " + reste + " s";
  }
  return reste + " s";
}

function secondes(ms) {
  return ms >= 1000 ? (ms / 1000).toFixed(1) + " s" : ms + " ms";
}

/* Début des cumuls, posé à chaque relevé : "depuis le 13 sept." quand le
   proxy les conserve d'un démarrage à l'autre. */
let libelleDepuis = "depuis le démarrage";

/* Point final, sans le doubler après "sept.". */
function phrase(texte) {
  if (texte.endsWith(".")) {
    return texte;
  }
  return texte + ".";
}

function depuisLibelle(etat) {
  if (!etat.compte_depuis) {
    return "depuis le démarrage";
  }
  const date = new Date(etat.compte_depuis);
  return "depuis le " + date.toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
}

/* Rien sous la minute : des secondes qui défilent réécriraient la carte à chaque relevé. */
function anciennete(secondesEcoulees) {
  if (secondesEcoulees === null) {
    return "jamais";
  }
  if (secondesEcoulees < 60) {
    return "il y a moins d'une minute";
  }
  return "il y a " + duree(secondesEcoulees, false);
}

/* Une ligne de journal : niveau ou icône, clé, valeur, complément. Un mot de
   niveau est en capitales latines, tout le reste est une icône. `titre` pose
   une infobulle, marquée `data-fixe` pour que la pose automatique sur les
   textes coupés ne l'efface pas. */
function ligne(niveau, marque, cle, valeur, suffixe, titre) {
  const mot = /^[A-Z]+$/.test(marque);
  const classe = mot ? "" : " icone " + (POIDS[marque] || "moyen");
  const bulle = titre ? ' data-fixe title="' + texte(titre) + '"' : "";
  /* Sans marque, pas de case : une colonne vide décalait les noms. */
  return '<div class="ligne">'
    + (marque ? '<span class="niv ' + niveau + classe + '">' + marque + "</span>" : "")
    + '<span class="cle"' + bulle + ">" + texte(cle) + "</span>"
    + '<span class="val">' + valeur + "</span>"
    + (suffixe ? '<span class="suffixe">' + suffixe + "</span>" : "")
    + "</div>";
}

function vide(message) { return '<p class="rien">' + texte(message) + "</p>"; }

/* Un pli d'une carte, avec sa clé pour que son état survive au rendu suivant. */
function pli(cle, resume, contenu) {
  return '<details data-cle="' + cle + '"><summary>' + resume + "</summary>"
    + contenu + "</details>";
}

/* Dernier contenu écrit par élément. Toute écriture de carte passe par
   `ecrire`, sinon ce cache ment. */
const ECRITS = new WeakMap();
let cartesReecrites = false;

/* Écrit `valeur` dans `propriete` ("innerHTML" ou "textContent") seulement si
   elle a changé : une carte inchangée garde son infobulle, sa sélection et ses plis. */
function ecrire(cible, propriete, valeur) {
  const cle = propriete + ":" + valeur;
  if (ECRITS.get(cible) === cle) {
    return false;
  }
  ECRITS.set(cible, cle);
  if (propriete === "innerHTML") {
    remplacerHtml(cible, valeur);
  } else {
    cible[propriete] = valeur;
  }
  cartesReecrites = true;
  return true;
}

/* Les plis ouverts d'une carte avant le rechargement, null si rien n'est
   gardé. Une liste vide dit que le lecteur a tout fermé. */
function plisStockes(id) {
  try {
    const plis = JSON.parse(localStorage["plis-" + id] || "null");
    return Array.isArray(plis) ? plis : null;
  } catch (erreur) {
    return null;
  }
}

/* Les plis ouverts de la carte ; sans pli affiché, ceux gardés au stockage. */
function plisOuverts(cible) {
  if (cible.querySelectorAll("details").length === 0) {
    return new Set(plisStockes(cible.id) || []);
  }
  return new Set(Array.from(cible.querySelectorAll("details[open]"), function (pli) {
    return pli.dataset.cle;
  }));
}

/* Un pli ouvert ou fermé réécrit la liste de sa carte. Un pli remplacé par le
   relevé n'est plus dans une carte : son événement est ignoré. */
function retenirPlis(evenement) {
  const corps = evenement.target.closest(".corps");
  if (!corps) {
    return;
  }
  const ouverts = Array.from(corps.querySelectorAll("details[open]"), function (pli) {
    return pli.dataset.cle;
  });
  try {
    localStorage["plis-" + corps.id] = JSON.stringify(ouverts);
  } catch (erreur) {
    /* Les plis ne survivront pas au rechargement. */
  }
}

/* Remplace le contenu d'une carte sans refermer ce qui est déplié. Les plis sont
   repérés par `data-cle` et non par leur position, qui suit le tri des lignes.
   Le fondu se rejoue plis rouverts : dans un pli fermé, il ne joue pas. */
function remplacerHtml(cible, html) {
  const ouverts = plisOuverts(cible);
  const avant = classesDesSegments(cible);
  const styles = stylesDesGlissants(cible);
  cible.innerHTML = html;
  cible.querySelectorAll("details").forEach(function (pli) {
    pli.open = ouverts.has(pli.dataset.cle);
  });
  rejouerGlissants(cible, styles);
  rejouerSegments(cible, avant);
}

/* Niveaux de barre et traits du total réel : ce qui glisse d'un relevé à
   l'autre. */
const GLISSANTS = ".niveau, .reel";

/* Le style de chacun, par modèle. */
function stylesDesGlissants(cible) {
  const styles = {};
  cible.querySelectorAll(GLISSANTS).forEach(function (element) {
    styles[element.dataset.modele] = element.style.cssText;
  });
  return styles;
}

/* Un élément recréé repart de son ancien style, sinon la transition CSS ne
   jouerait pas. */
function rejouerGlissants(cible, avant) {
  const elements = Array.from(cible.querySelectorAll(GLISSANTS));
  const finales = elements.map(function (element) { return element.style.cssText; });
  elements.forEach(function (element) {
    element.style.cssText = avant[element.dataset.modele] || element.style.cssText;
  });
  void cible.offsetWidth;
  elements.forEach(function (element, rang) { element.style.cssText = finales[rang]; });
}

function classesDesSegments(cible) {
  return Array.from(cible.querySelectorAll(".segments span"), function (segment) {
    return segment.className;
  });
}

/* Un segment recréé n'a pas d'état précédent, la transition CSS ne jouerait
   pas : on lui remet son ancienne classe, puis la nouvelle. */
function rejouerSegments(cible, avant) {
  const actuels = cible.querySelectorAll(".segments span");
  if (actuels.length !== avant.length) {
    return;
  }
  const finales = classesDesSegments(cible);
  actuels.forEach(function (segment, rang) { segment.className = avant[rang]; });
  void cible.offsetWidth;
  etalerParRangee(actuels, avant, finales);
  actuels.forEach(function (segment, rang) { segment.className = finales[rang]; });
}

/* Les segments qui changent au même relevé changent l'un après l'autre sur la
   seconde : de gauche à droite en montée, de droite à gauche en descente. */
function etalerParRangee(actuels, avant, finales) {
  const rangees = new Map();
  actuels.forEach(function (segment, rang) {
    const etait = /\ballume\b/.test(avant[rang]);
    const est = /\ballume\b/.test(finales[rang]);
    if (etait === est) {
      return;
    }
    const groupe = rangees.get(segment.parentNode) || { allumes: [], eteints: [] };
    rangees.set(segment.parentNode, groupe);
    if (est) {
      groupe.allumes.push(segment);
    } else {
      groupe.eteints.unshift(segment);
    }
  });
  rangees.forEach(function (groupe) {
    etaler(groupe.allumes);
    etaler(groupe.eteints);
  });
}

function etaler(segments) {
  segments.forEach(function (segment, ordre) {
    segment.style.transitionDuration = 1 / segments.length + "s";
    segment.style.transitionDelay = ordre / segments.length + "s";
  });
}

/* Consommation d'un client sur la minute. Au-delà de dix mille, le millier est
   une précision inutile pour comparer deux agents, "52 683" rongeant la ligne :
   on passe au kilojeton. Le quota, lui, garde ses chiffres exacts, une marge
   restante s'y comptant à l'appel près. */
function jetonsMinute(jetons) {
  if (jetons >= 10000) {
    return Math.round(jetons / 1000) + " kj/min";
  }
  return nombre(jetons) + " j/min";
}

/* Grandeur physique dans l'unité qui la rend lisible : "0,003 kWh" ne se lit
   pas. Sous le dixième, le seuil s'affiche plutôt qu'un "0,0" qui se lirait
   comme une absence. En toutes lettres : `ligne` n'échappe pas la valeur, un
   "<" y ouvrirait une balise. */
function decimale(valeur, chiffres) {
  return valeur.toFixed(chiffres).replace(".", ",");
}

function petiteUnite(valeur, grande, petite) {
  if (valeur >= 1) {
    return decimale(valeur, 2) + " " + grande;
  }
  const mille = valeur * 1000;
  if (mille >= 10) {
    return Math.round(mille) + " " + petite;
  }
  if (mille >= 0.1) {
    return decimale(mille, 1) + " " + petite;
  }
  return "sous 0,1 " + petite;
}

function somme(compteurs) {
  return compteurs.reduce(function (total, compteur) {
    return total + compteur.total;
  }, 0);
}

function chaleur(part) {
  if (part >= 85) {
    return "chaud";
  }
  if (part >= 60) {
    return "tiede";
  }
  return "";
}

/* Vingt segments de 5 %, quatre par tranche de couleur. La teinte vient du rang
   du segment, pas de la consommation. */
const TRANCHES = ["a", "a", "a", "a", "b", "b", "b", "b", "c", "c",
                  "c", "c", "d", "d", "d", "d", "e", "e", "e", "e"];

/* Segments allumés pour `valeur` sur `plafond`. À zéro, tout reste gris ; la
   moindre consommation allume le premier segment. */
function segmentsAllumes(valeur, plafond) {
  return valeur > 0 ? Math.max(1, Math.min(20, Math.ceil((valeur / plafond) * 100 / 5))) : 0;
}

/* Rangée de segments sous une ligne de plafond. Rien à rendre sans plafond
   connu. */
function segments(consomme, plafond) {
  if (!plafond) {
    return "";
  }
  return rangeeSegments(segmentsAllumes(consomme, plafond), "segments", "");
}

/* Modèle sans cette limite alors que le compte est rattaché : la rangée reste,
   éteinte et pâlie. Une ligne sans rangée au milieu de celles qui en ont se
   lisait comme un oubli. */
function segmentsLibres(grandeur) {
  return rangeeSegments(0, "segments libre",
                        grandeur + " illimité sur ce modèle");
}

/* La rangée elle-même : les allumés, puis le reste éteint. */
function rangeeSegments(allumes, classes, infobulle) {
  const titre = infobulle ? ' title="' + infobulle + '"' : "";
  const corps = TRANCHES.map(function (tranche, rang) {
    return '<span class="' + tranche + (rang < allumes ? " allume" : "") + '"></span>';
  }).join("");
  return '<span class="' + classes + '"' + titre + ">" + corps + "</span>";
}
