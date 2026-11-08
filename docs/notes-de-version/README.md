# Notes de version

`releases.sh` publie la section du CHANGELOG consacrée à la version. Ce dossier
garde les notes écrites à la main : un fichier nommé d'après le tag, comme
`v0.5.0.md`, passe devant le CHANGELOG pour cette version.

Une note à la main ne se justifie que si la section du CHANGELOG est trop
longue pour quelqu'un qui se demande s'il doit changer de binaire. Elle suit
alors ces règles, dont `v0.24.0.md` est un exemple :

- une vingtaine de lignes, pas davantage ;
- trois sections au plus, dans cet ordre : `### Modifications`,
  `### Nouveautés`, `### Corrections` ;
- les changements de comportement sous `### Modifications` ;
- une ligne par nouveauté, ce qu'elle apporte plutôt que comment elle marche ;
- rien sur l'organisation interne du code ni sur la documentation du dépôt, sauf
  si le lecteur en tire quelque chose ;
- pas de section sur les binaires : le script ajoute `### Archives` lui-même.
