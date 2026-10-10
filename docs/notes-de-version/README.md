# Notes de version

Un fichier par version publiée, nommé d'après son tag : `v0.5.0.md`.

`releases.sh` y cherche les notes de la version qu'il publie et retombe sur la
section correspondante du CHANGELOG si le fichier n'existe pas. Les deux textes
n'ont pas le même lecteur : le CHANGELOG documente le dépôt, avec le pourquoi et
les mesures, alors qu'une note de version s'adresse à quelqu'un qui se demande
s'il doit changer de binaire.

D'où quelques règles, dont `v0.24.0.md` est un exemple :

- une vingtaine de lignes, pas davantage ;
- trois sections au plus, dans cet ordre : `### Modifications`,
  `### Nouveautés`, `### Corrections` ;
- les changements de comportement sous `### Modifications` ;
- une ligne par nouveauté, ce qu'elle apporte plutôt que comment elle marche ;
- rien sur l'organisation interne du code ni sur la documentation du dépôt, sauf
  si le lecteur en tire quelque chose ;
- pas de section sur les binaires : le script ajoute `### Archives` lui-même.
