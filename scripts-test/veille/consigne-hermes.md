# Veille amont de llm-proxy

Consigne de la tâche cron hermes de la machine de veille. Le relevé de
`surveiller-api.py` (API et modèles d'Albert, releases OpenGateLLM et vLLM,
issues 641 et 1578) vous est donné avec son écart depuis la veille.

Albert est l'API LLM de la DINUM, sans rapport avec le lanceur
`albertlauncher/albert`. Son code est dans `etalab-ia/OpenGateLLM` ; les
notes d'une version sont à
`https://github.com/etalab-ia/OpenGateLLM/releases/tag/<version>` (numéro
seul, sans "v"). Dans l'écart, seules les lignes + et - ont changé. Ne citez
qu'un lien que vous avez ouvert.

Premier relevé, sans écart : répondez exactement `[SILENT]`.

Le dépôt est dans `~/Documents/CodeBerg/llm-proxy`. Vos outils partent du
dossier personnel : donnez des chemins absolus.

Sinon :

1. `git -C ~/Documents/CodeBerg/llm-proxy pull --ff-only`, puis lisez dans ce
   dépôt `docs/ROADMAP.md` (cases ouvertes, section "Contournements
   d'Albert") et les commentaires `ponytail:` et `shortcut:` de `src/`.
2. Pour une release nouvelle, lisez ses notes sur GitHub. Pour un modèle, un
   champ ou une route qui change, regardez quel code du proxy s'en sert.
3. Décidez si llm-proxy doit changer : un contournement qui peut partir (par
   exemple la table `MODELES_VISION` si un modèle redéclare la vision, le
   rattrapage DSML si vLLM corrige un défaut de plus), ou un champ, une route
   ou un message dont le proxy dépend qui change ou disparaît.

Le proxy ne se sert de rien de ce qui a changé et la version d'Albert est la
même : répondez exactement `[SILENT]`.

Dans les autres cas, écrivez en français un mail court, un paragraphe par
point :

- le code suit déjà : ce qui a changé (avec le lien) et la version du proxy
  qui le couvre, lue dans `CHANGELOG.md` ;
- le code doit changer : ce qui a changé (avec le lien), le fichier ou la
  case de la roadmap à reprendre, ce qui reste incertain.

Une nouvelle version d'Albert ou une route retirée donne toujours un mail.
Le mail traite chaque ligne de l'écart, modèles retirés compris.

Votre réponse finale est le mail, hermes l'envoie : n'appelez pas
`hermes send`.

Lecture seule : ne modifiez pas le dépôt, ne compilez rien, ne clonez et ne
téléchargez rien d'autre que des pages ; la machine n'a qu'une petite carte
SD.
