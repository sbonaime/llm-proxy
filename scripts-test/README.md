# Scripts de test

Rangés par moment d'usage. Chaque script décrit son usage en tête de fichier.

| Script | Quand | Ce qu'il fait | Il lui faut |
|---|---|---|---|
| `avant-commit/qualite.sh` | avant de commiter | fmt, clippy, tests, test de la page d'état, vérifications de style | cargo, node |
| `avant-commit/page-etat.js` | avant de commiter, lancé par `qualite.sh` | vérifie les jugements de la page d'état, cas dans `page-etat/` | node |
| `avant-release/clients.sh` | avant une release, lancé par `releases.sh` | fait tourner les clients du poste contre un faux Albert, un script par client dans `clients/` | le binaire compilé |
| `avant-release/fumee.sh` | après l'installation d'une release | contrôle version, pages, modèles, chat, embeddings, rerank | un proxy en service, Albert |
| `utilite-proxy/mesurer.sh` | quand Albert change ses modèles | envoie chaque cas de `cas/` en direct puis par le proxy, `--publier` recopie les résultats dans `mesurer.md` | un proxy en service, Albert, environ 20 minutes |
| `utilite-proxy/appel-outil.sh` | pour un contrôle rapide | même comparaison sur le seul appel d'outil, une requête par voie | un proxy en service, Albert |
| `veille/surveiller-api.py` | chaque jour, par hermes sur la machine de veille | relève l'API et les modèles d'Albert, les releases OpenGateLLM et vLLM ; hermes juge l'écart et écrit un mail s'il faut toucher au code (`veille/consigne-hermes.md`) | `llm-proxy --key` |
| `veille/compte-rendu.py` | chaque lundi, par le cron de la machine de veille | dit par mail si la veille a tourné : passages, échecs, sources injoignables | hermes, `mail` |
| `veille/remise-cache.sh` | quand Albert change son limiteur | lit dans les en-têtes la part du cache retirée du TPM, compte les blocs d'usage en flux | Albert 0.9.1 ou suivant ; remplit le TPM du modèle une minute |

## La machine de veille

La machine de veille est un Raspberry Pi 4 allumé en continu, nommé "pi4"
dans la roadmap et `releases.sh`. Les scripts de `veille/` y tournent pour que
la veille ne dépende pas du poste de développement. Toute machine Linux
convient si elle a :

- le dépôt cloné dans `~/Documents/CodeBerg/llm-proxy`, chemin écrit dans la
  consigne et les commandes d'installation ;
- llm-proxy installé, pour `llm-proxy --key` ;
- Hermes Agent (`docs/clients/hermes-agent.md`), configuré pour envoyer des
  mails ;
- la commande `mail`, pour le compte rendu du lundi.

Les commandes d'installation sont en tête de chaque script.

## Lire un verdict d'utilité

- fonctionnalité inutile : accepté en direct.
- fonctionnalité nécessaire : refusé en direct, accepté par le proxy.
- fonctionnalité sans effet : refusé des deux côtés.

La conclusion compte les modèles où la fonctionnalité est nécessaire. Un seul
suffit à la garder. Aucun : elle est inutile et peut devenir
optionnelle.
