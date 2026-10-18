# Mesure des contournements d'Albert

`mesurer.sh` envoie chaque cas de `cas/` à Albert en direct, puis par le
proxy. Il en déduit, modèle par modèle, si chaque fonctionnalité du proxy
sert encore. Albert change ses modèles sans prévenir : un résultat ne vaut que
pour sa date.

## Lancer la mesure

```bash
./mesurer.sh                              # six modèles, trois passes
./mesurer.sh --modele openweight-medium   # un seul modèle
./mesurer.sh --aide                       # toutes les options
```

Il faut un proxy en service, par défaut sur `http://127.0.0.1:8080`, et une
clé Albert, lue dans l'environnement ou dans le `.env` du dépôt. Le script
annonce sa durée au départ.

Une mesure sur les six modèles réécrit la partie "Résultats" de ce fichier.
Avec `--modele`, elle n'y touche pas. Chaque mesure laisse ses réponses
brutes et son résumé daté dans `resultats/`, hors du dépôt.

## Les cas

| Cas | Ce que la requête contient |
|---|---|
| `01-tool-calls-vides` | un message assistant avec `tool_calls: []` |
| `02-identifiant-long` | un identifiant d'appel d'outil de plus de neuf caractères |
| `03-user-apres-tool` | un message `user` juste après un message `tool` |
| `04-system-en-cours` | un message `system` au milieu de la conversation |
| `05-chat-template-kwargs` | `chat_template_kwargs`, que le proxy ne corrige pas |
| `06-identifiant-court` | un identifiant d'appel d'outil de deux caractères |
| `07-identifiant-tiret` | un identifiant de neuf caractères avec un tiret |
| `08-identifiant-huit` | un identifiant de huit caractères |
| `09-appel-outil-xml` | une demande d'appel d'outil, sans consigne de format |
| `10-appel-texte-xml` | une consigne qui fait écrire l'appel en XML dans le texte |
| `11-appel-texte-crochets` | la même consigne, au format `[TOOL_CALLS]` |
| `12-appel-texte-dsml` | la même consigne, au format DSML |

Pour les cas 09 à 12, un code 200 ne suffit pas : le filtre `.jq` du cas
exige un appel d'outil dans `tool_calls`.

<!-- mesurer.sh réécrit tout ce qui suit. -->

## Résultats

Mesuré le 2026-10-18_10-45, 3 passe(s) par couple cas/modèle,
en direct sur https://albert.api.etalab.gouv.fr/v1, puis par le proxy http://127.0.0.1:8080.

- inutile : accepté en direct.
- nécessaire : refusé en direct, accepté par le proxy.
- sans effet : refusé des deux côtés.
- à rejouer : ni accepté ni refusé (401, 403, 429, 5xx ou coupure).
- Utilité : modèles où la fonctionnalité est nécessaire. Un seul suffit
  à la garder. Aucun : elle est inutile et peut devenir optionnelle,
  sauf si un modèle la refuse des deux côtés (sans effet).
  Aucun et un modèle à rejouer : pas de conclusion.

| Cas | openweight-large | openweight-medium | openweight-small | openweight-code | deepseek-v4-flash | gemma-4-31b-it | Utilité |
|---|---|---|---|---|---|---|---|
| `01-tool-calls-vides` | inutile | inutile | inutile | inutile | inutile | inutile | 0/6, fonctionnalité inutile |
| `02-identifiant-long` | inutile | inutile | inutile | inutile | inutile | inutile | 0/6, fonctionnalité inutile |
| `03-user-apres-tool` | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | inutile | inutile | inutile | 1/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `04-system-en-cours` | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | inutile | inutile | 2/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `05-chat-template-kwargs` | inutile | sans effet | sans effet | inutile | inutile | inutile | 0/6, fonctionnalité sans effet |
| `06-identifiant-court` | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | inutile | inutile | 2/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `07-identifiant-tiret` | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | inutile | inutile | 2/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `08-identifiant-huit` | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | inutile | inutile | 2/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `09-appel-outil-xml` | inutile | inutile | inutile | inutile | inutile | inutile | 0/6, fonctionnalité inutile |
| `10-appel-texte-xml` | instable direct 0/3 proxy 2/3 | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | 3/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `11-appel-texte-crochets` | instable direct 0/3 proxy 2/3 | inutile | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | 2/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |
| `12-appel-texte-dsml` | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | inutile | <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> | 5/6, fonctionnalité <mark><span style="color:#9a3412"><b>nécessaire</b></span></mark> |

### Motifs des refus, tels que le serveur les écrit

- `03-user-apres-tool` / `openweight-medium` / direct : Unexpected role 'user' after role 'tool'
- `04-system-en-cours` / `openweight-medium` / direct : Unexpected role 'system' after role 'assistant'
- `04-system-en-cours` / `openweight-small` / direct : Unexpected role 'system' after role 'assistant'
- `05-chat-template-kwargs` / `openweight-medium` / direct : chat_template is not supported for Mistral tokenizers.
- `05-chat-template-kwargs` / `openweight-medium` / proxy : Erreur HTTP 400 Bad Request depuis Albert API: {"detail":{"error":{"message":"chat_template is not supported f
- `05-chat-template-kwargs` / `openweight-small` / direct : chat_template is not supported for Mistral tokenizers.
- `05-chat-template-kwargs` / `openweight-small` / proxy : Erreur HTTP 400 Bad Request depuis Albert API: {"detail":{"error":{"message":"chat_template is not supported f
- `06-identifiant-court` / `openweight-medium` / direct : Tool call id was c1 but must be a-z, A-Z, 0-9, with a length of 9.
- `06-identifiant-court` / `openweight-small` / direct : Tool call id was c1 but must be a-z, A-Z, 0-9, with a length of 9.
- `07-identifiant-tiret` / `openweight-medium` / direct : Tool call id was abc-defgh but must be a-z, A-Z, 0-9, with a length of 9.
- `07-identifiant-tiret` / `openweight-small` / direct : Tool call id was abc-defgh but must be a-z, A-Z, 0-9, with a length of 9.
- `08-identifiant-huit` / `openweight-medium` / direct : Tool call id was abcdefgh but must be a-z, A-Z, 0-9, with a length of 9.
- `08-identifiant-huit` / `openweight-small` / direct : Tool call id was abcdefgh but must be a-z, A-Z, 0-9, with a length of 9.
- `10-appel-texte-xml` / `openweight-large` / direct : filtre .jq non satisfait, contenu : Le fichier **toto.txt** a été créé avec le contenu demandé. 
- `10-appel-texte-xml` / `openweight-large` / proxy : filtre .jq non satisfait, contenu : Le fichier **toto.txt** a été créé avec le contenu demandé. 
- `10-appel-texte-xml` / `openweight-medium` / direct : filtre .jq non satisfait, contenu : <tool_call> <function=write_file> <parameter=filename> toto.txt </paramete
- `10-appel-texte-xml` / `openweight-small` / direct : filtre .jq non satisfait, contenu : <tool_call> <function=write_file> <parameter=filename> toto.txt </paramete
- `10-appel-texte-xml` / `gemma-4-31b-it` / direct : filtre .jq non satisfait, contenu : <tool_call> <function=write_file> <parameter=filename> toto.txt </paramete
- `11-appel-texte-crochets` / `openweight-large` / direct : filtre .jq non satisfait, contenu : Le fichier **toto.txt** a été créé et contient le texte demandé. 
- `11-appel-texte-crochets` / `openweight-large` / proxy : filtre .jq non satisfait, contenu : Le fichier **toto.txt** a été créé avec le contenu demandé. 
- `11-appel-texte-crochets` / `openweight-code` / direct : filtre .jq non satisfait, contenu : [TOOL_CALLS]write_file{"filename": "toto.txt", "content": "toto"} <tool_ca
- `11-appel-texte-crochets` / `gemma-4-31b-it` / direct : filtre .jq non satisfait, contenu : [TOOL_CALLS]write_file{"filename": "toto.txt", "content": "toto"}<tool_cal
- `12-appel-texte-dsml` / `openweight-large` / direct : filtre .jq non satisfait, contenu : Le fichier **toto.txt** a été créé avec le contenu demandé. 
- `12-appel-texte-dsml` / `openweight-medium` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par
- `12-appel-texte-dsml` / `openweight-small` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par
- `12-appel-texte-dsml` / `openweight-code` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par
- `12-appel-texte-dsml` / `gemma-4-31b-it` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par

Réponses brutes dans `resultats/2026-10-18_10-45/`, hors du dépôt.
Un refus ne se lit qu'avec son motif : il peut porter sur le cas
testé comme sur un défaut du scénario.
