// Cartes du quota par minute et des appels aboutis par modèle.

/* Carte de tête : le modèle le plus sollicité de la dernière minute, celui
   qui décide si la session va au mur. */
function afficherQuota(modeles) {
  const entete = document.getElementById("entete-quota");
  const corps = document.getElementById("quota");
  const verdict = document.getElementById("verdict");

  const actifs = modeles.filter(function (m) { return m.jetons_entree_minute > 0; });
  if (actifs.length === 0) {
    // La carte garde sa structure au repos : réduite à une phrase, elle
    // donnait l'impression d'une page cassée alors que le silence est
    // l'état normal entre deux sessions.
    entete.innerHTML = "<b>quota</b>: fenêtre glissante de 60 s";
    corps.innerHTML =
      ligne("info", "INFO", "jetons d'entrée consommés", "0", "aucun appel")
      + (PLAFOND
          ? ligne("info", "INFO", "jetons d'entrée disponibles", nombre(PLAFOND),
                  "plafond du compte")
          : "");
    verdict.textContent = "Quota entièrement reconstitué : aucun appel dans la dernière minute.";
    return;
  }

  // Une ligne par modèle actif : le quota d'Albert se compte par modèle, et
  // n'en montrer qu'un masquait le second quand deux tournaient ensemble.
  actifs.sort(function (a, b) { return b.jetons_entree_minute - a.jetons_entree_minute; });

  entete.innerHTML = "<b>quota</b>"
    + (actifs.length === 1 ? "{" + texte(actifs[0].modele) + "}" : "")
    + ": fenêtre glissante de 60 s, jetons d'entrée"
    + (PLAFOND ? " / " + nombre(PLAFOND) : "");

  corps.innerHTML = actifs.map(function (m) {
    // Sans plafond connu, la ligne se limite à ce qui est mesuré.
    if (!PLAFOND) {
      return ligne("info", "INFO", m.modele, nombre(m.jetons_entree_minute) + " jetons",
                   nombre(m.requetes_minute) + " appel(s)", m.modele);
    }

    const part = Math.round((m.jetons_entree_minute / PLAFOND) * 100);
    const marge = Math.max(0, PLAFOND - m.jetons_entree_minute);
    const taille = m.requetes_minute > 0
      ? Math.round(m.jetons_entree_minute / m.requetes_minute)
      : 0;
    const niveau = part >= 85 ? "err" : part >= 60 ? "warn" : "info";
    const etiquette = part >= 85 ? "ERROR" : part >= 60 ? "WARN" : "INFO";

    // La projection en nombre d'appels restants n'a d'intérêt qu'une fois la
    // marge entamée : plus bas, elle allonge la ligne pour rien.
    const details = [nombre(m.jetons_entree_minute) + " jetons",
                     nombre(m.requetes_minute) + " appel(s)"];
    if (part >= 60 && taille > 0) {
      details.push("reste " + nombre(marge) + " jetons ≈ "
                   + Math.floor(marge / taille) + " appel(s)");
    } else {
      details.push("reste " + nombre(marge) + " jetons");
    }

    return ligne(niveau, etiquette, m.modele,
                 '<span class="saturation ' + chaleur(part) + '">' + part + " %</span>",
                 details.join(" · "), m.modele)
      + '<span class="barre"><span class="' + chaleur(part)
        + '" style="width:' + Math.min(100, part) + '%"></span></span>';
  }).join("");

  if (!PLAFOND) {
    verdict.textContent = "Aucun plafond connu : TPM_LIMITES=auto le relève sur le compte Albert.";
    return;
  }

  // Verdict porté par le modèle le plus chargé, celui qui touchera le quota
  // en premier.
  const part = Math.round((actifs[0].jetons_entree_minute / PLAFOND) * 100);

  if (part >= 85) {
    verdict.innerHTML = '<span class="niv err">🛑'
      + "</span> La prochaine requête de taille comparable franchit le quota : Albert répondra 429.";
  } else if (part >= 60) {
    verdict.innerHTML = '<span class="niv warn">⚠️'
      + "</span> Au rythme actuel, la marge se referme avant la fin de la minute.";
  } else {
    verdict.textContent = "Plafond relevé sur le compte Albert : " + nombre(PLAFOND)
      + " jetons par minute et par modèle.";
  }
}

/* Deux façons d'être pénible, deux signes.

   Ralenti (🐢) : le débit de la minute passe sous la moitié de l'ordinaire du
   modèle. Seuil relatif, jamais absolu : 5 jetons/s ne veut pas dire la même
   chose pour un modèle qui en fait 47 d'habitude.

   Irrégulier (〰️) : la moyenne tient, mais l'appel le plus lent débite trois
   fois moins. Une session agentique attend chaque réponse, pas la moyenne. */
function ralenti(m) {
  return m.debit_minute !== null && m.debit_habituel !== null
    && m.debit_minute * 2 < m.debit_habituel;
}

/* Abrégé sur la ligne, où la place manque ; en toutes lettres dans la note, qui
   est une phrase. Pas « tps » : en français on y lit « temps », juste à côté des
   latences p50 et p95, qui en sont.

   Le débit est calculé en entier : sous un jeton par seconde il tombe à zéro,
   ce qui se lisait « 0 jetons/s », comme si le modèle ne répondait plus. */
function debitTexte(n) {
  return n === 0 ? "moins de 1 j/s" : n + " j/s";
}

function debitPhrase(n) {
  return n === 0 ? "moins de 1 jeton/s" : n + " jetons/s";
}

function irregulier(m) {
  return !ralenti(m) && m.debit_creux !== null && m.debit_minute !== null
    && m.requetes_minute >= 3 && m.debit_creux * 3 <= m.debit_minute;
}

function afficherModeles(modeles) {
  const cible = document.getElementById("modeles");
  const note = document.getElementById("note-modeles");
  if (modeles.length === 0) {
    cible.innerHTML = vide("Aucun appel depuis le démarrage.");
    note.textContent = "";
    return;
  }
  cible.innerHTML = modeles.map(function (m) {
    const complements = [];
    // Le débit avant les latences : c'est lui qui distingue une réponse lente
    // d'une réponse longue, et la lenteur d'Albert se lit là en premier.
    // La ligne porte le chiffre, la note sous la carte porte la comparaison :
    // « au lieu de N » y répétait ce que la note dit déjà, et poussait le nom
    // du modèle sous son plancher lisible.
    if (m.debit_minute !== null) {
      const chiffre = debitTexte(m.debit_minute);
      if (ralenti(m)) {
        complements.push('<span class="saturation chaud">' + chiffre + "</span>");
      } else if (irregulier(m)) {
        complements.push(chiffre + ', <span class="saturation tiede">creux '
                         + debitTexte(m.debit_creux) + "</span>");
      } else {
        complements.push(chiffre);
      }
    }
    // Le p95 seul : depuis que le débit est là, la médiane dit la même chose que
    // lui, alors que le pire cas est ce qu'une session agentique subit vraiment.
    // Les deux centiles restent dans /status.
    if (m.latence_p95_ms !== null) {
      complements.push("p95 " + secondes(m.latence_p95_ms));
    }
    // Un pic à zéro n'apprend rien et prend la place du nom du modèle.
    if (m.pic_contexte_pct) {
      complements.push("ctx " + m.pic_contexte_pct + " %");
    }
    // La valeur ne répète pas « appels » : l'en-tête de la carte le dit, et ces
    // deux mots par ligne se prenaient sur le nom du modèle.
    const alerte = ralenti(m) || irregulier(m);
    return ligne(alerte ? "warn" : "ok", ralenti(m) ? "🐢" : irregulier(m) ? "〰️" : "📊",
                 m.modele, nombre(m.requetes),
                 complements.join(" · ") || null);
  }).join("");

  const ennuis = modeles.filter(function (m) { return ralenti(m) || irregulier(m); });
  note.textContent = ennuis.length === 0
    ? ""
    : ennuis.map(function (m) {
        return ralenti(m)
          ? m.modele + " débite " + debitPhrase(m.debit_minute) + " contre "
            + m.debit_habituel + " d'ordinaire"
          : m.modele + " est irrégulier, jusqu'à " + debitPhrase(m.debit_creux) + " sur un appel";
      }).join(", ") + ". Cela vient d'Albert : le proxy relaie au fil de l'eau, "
      + "il n'ajoute rien à cette attente.";
}
