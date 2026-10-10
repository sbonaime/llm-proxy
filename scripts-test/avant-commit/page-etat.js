#!/usr/bin/env node
/*
Vérifie hors navigateur les deux endroits où la page d'état porte un jugement
plutôt qu'un chiffre : le verdict du bilan et le signalement d'un modèle
ralenti. L'un sert à décider de garder le proxy, l'autre à ne pas lui imputer
une lenteur d'Albert. Tous deux doivent rester justes, y compris quand la
réponse honnête est "le direct aurait suffi".

Aucune dépendance : `node scripts-test/avant-commit/page-etat.js`. Le script de la
page est chargé tel quel, avec un DOM réduit à ce qu'il touche.

Les cartes se vérifient dans page-etat/, un fichier chacune, chargés ici dans
l'ordre où ils l'étaient quand tout tenait en un seul fichier : plusieurs cas
s'appuient sur ce que le précédent a laissé dans le faux DOM.
*/

console.log("Vérifie les jugements de la page d'état. Durée : moins d'une seconde.");

const { total } = require("./page-etat/commun");

require("./page-etat/bilan");
require("./page-etat/modeles");
require("./page-etat/cartes-masquees");
require("./page-etat/retenues");
require("./page-etat/journee-pannes");
require("./page-etat/plafonds");
require("./page-etat/retry-traduction");
require("./page-etat/fenetres");
require("./page-etat/quota");
require("./page-etat/quota-carte");
require("./page-etat/empreinte");
require("./page-etat/reglages");

console.log("page d'état : " + total() + " vérifications passées");
