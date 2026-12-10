# Mesure des contournements d'Albert

`mesurer.sh` envoie chaque cas de `cas/` à Albert en direct, puis par le
proxy. Il en déduit, modèle par modèle, si chaque fonctionnalité du proxy
sert encore. Albert change ses modèles sans prévenir : un résultat ne vaut que
pour sa date.

## Lancer la mesure

```bash
./mesurer.sh                              # quatre modèles, trois passes
./mesurer.sh --publier                    # idem, puis met à jour ce fichier
./mesurer.sh --modele openweight-medium   # un seul modèle
./mesurer.sh --aide                       # toutes les options
```

Il faut un proxy en service (par défaut sur `http://127.0.0.1:8080`) et une
clé Albert, lue dans l'environnement ou dans le `.env` du dépôt. Le script
annonce sa durée au départ.

Le proxy doit tourner avec `STATUS_ENABLED=true` et toutes ses corrections
actives : `RETRAIT_TOOL_CALLS_VIDES`, `TOOL_CALL_ID_REWRITE` et
`TOOL_USER_BRIDGE` à `true`. Sinon un cas refusé des deux côtés passerait pour
"sans effet". Le script le vérifie dans `/status` et s'arrête sinon.

Seul `--publier` réécrit la partie "Résultats" de ce fichier. Il refuse
`--modele` : un tableau partiel effacerait les autres modèles. Chaque mesure
laisse ses réponses brutes et son résumé daté dans `resultats/`, hors du
dépôt.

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

<!-- mesurer.sh --publier réécrit tout ce qui suit. -->

## Résultats

Mesuré le 2026-12-10_19-23, 3 passe(s) par couple cas/modèle,
en direct sur https://albert.api.etalab.gouv.fr/v1, puis par le proxy http://127.0.0.1:8080.

- inutile : accepté en direct.
- nécessaire : refusé en direct, accepté par le proxy.
- sans effet : refusé des deux côtés.
- à rejouer : ni accepté ni refusé (401, 403, 429, 5xx ou coupure).
- Utilité : modèles où la fonctionnalité est nécessaire. Un seul suffit
  à la garder. Aucun : elle est inutile et peut devenir optionnelle,
  sauf si un modèle la refuse des deux côtés (sans effet).
  Aucun et un modèle à rejouer : pas de conclusion.

| Cas | openweight-large | openweight-medium | openweight-small | openweight-code | Utilité |
|---|---|---|---|---|---|
| `01-tool-calls-vides` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `02-identifiant-long` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `03-user-apres-tool` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `04-system-en-cours` | inutile | inutile | <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> | inutile | 1/4, <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> |
| `05-chat-template-kwargs` | inutile | inutile | sans effet | inutile | 0/4, sans effet |
| `06-identifiant-court` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `07-identifiant-tiret` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `08-identifiant-huit` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `09-appel-outil-xml` | inutile | inutile | inutile | inutile | 0/4, inutile |
| `10-appel-texte-xml` | instable direct 1/3 proxy 3/3 | <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> | <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> | inutile | 2/4, <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> |
| `11-appel-texte-crochets` | instable direct 2/3 proxy 3/3 | <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> | inutile | inutile | 1/4, <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> |
| `12-appel-texte-dsml` | instable direct 1/3 proxy 3/3 | <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> | <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> | inutile | 2/4, <mark><span style="color:#1a8f3c"><b>nécessaire</b></span></mark> |

### Motifs des refus, tels que le serveur les écrit

- `04-system-en-cours` / `openweight-small` / direct : Unexpected role 'system' after role 'assistant'
- `05-chat-template-kwargs` / `openweight-small` / direct : chat_template is not supported for Mistral tokenizers. (parameter=chat_template)
- `05-chat-template-kwargs` / `openweight-small` / proxy : Erreur HTTP 400 Bad Request depuis Albert API: {"detail":{"error":{"message":"chat_template is not supported f
- `10-appel-texte-xml` / `openweight-large` / direct : filtre .jq non satisfait, contenu : <tool_call> <function=write_file> <parameter=filename> toto.txt </paramete
- `10-appel-texte-xml` / `openweight-medium` / direct : filtre .jq non satisfait, contenu : <tool_call> <function=write_file> <parameter=filename> toto.txt </paramete
- `10-appel-texte-xml` / `openweight-small` / direct : filtre .jq non satisfait, contenu : <tool_call> <function=write_file> <parameter=filename> toto.txt </paramete
- `11-appel-texte-crochets` / `openweight-large` / direct : filtre .jq non satisfait, contenu : [TOOL_CALLS]write_file{"filename": "toto.txt", "content": "toto"} 
- `11-appel-texte-crochets` / `openweight-medium` / direct : filtre .jq non satisfait, contenu : [TOOL_CALLS]write_file{"filename": "toto.txt", "content": "toto"} 
- `12-appel-texte-dsml` / `openweight-large` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par
- `12-appel-texte-dsml` / `openweight-medium` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par
- `12-appel-texte-dsml` / `openweight-small` / direct : filtre .jq non satisfait, contenu : <｜DSML｜tool_calls> <｜DSML｜invoke name="write_file"> <｜DSML｜par

Réponses brutes dans `resultats/2026-12-10_19-23/`, hors du dépôt.
Un refus ne se lit qu'avec son motif : il peut porter sur le cas
testé comme sur un défaut du scénario.
