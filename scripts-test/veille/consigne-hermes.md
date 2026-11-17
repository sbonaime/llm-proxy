# Veille amont de llm-proxy

Consigne de la tâche cron hermes du pi4. Le relevé de `surveiller-api.py`
(API et modèles d'Albert, releases OpenGateLLM et vLLM, issue 641) t'est
donné avec son écart depuis la veille.

Premier relevé, sans écart : réponds exactement `[SILENT]`.

Sinon :

1. `git -C ~/Documents/CodeBerg/llm-proxy pull --ff-only`, puis lis dans ce
   dépôt `docs/ROADMAP.md` (cases ouvertes, section « Contournements
   d'Albert ») et les commentaires `ponytail:` et `shortcut:` de `src/`.
2. Pour une release nouvelle, lis ses notes sur GitHub. Pour un modèle, un
   champ ou une route qui change, regarde quel code du proxy s'en sert.
3. Décide si llm-proxy doit changer : un contournement qui peut partir (par
   exemple la table `MODELES_VISION` si un modèle redéclare la vision, le
   rattrapage DSML si vLLM corrige un défaut de plus), ou un champ, une route
   ou un message dont le proxy dépend qui change ou disparaît.

Rien à changer dans le code : réponds exactement `[SILENT]`.

Quelque chose à changer : écris en français un mail court, un paragraphe par
point : ce qui a changé (avec le lien), le fichier ou la case de la roadmap à
reprendre, ce qui reste incertain.

Lecture seule : ne modifie pas le dépôt, ne compile rien, ne clone et ne
télécharge rien d'autre que des pages ; la carte SD du pi4 est petite.
