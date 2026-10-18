# Contournements d'Albert : ce que la mesure dit

Mesuré le 2026-10-17_08-08, 3 passe(s) par couple cas/modèle,
en direct sur https://albert.api.etalab.gouv.fr/v1, puis par le proxy http://127.0.0.1:8080.

- inutile : accepté en direct.
- nécessaire : refusé en direct, accepté par le proxy.
- sans effet : refusé des deux côtés.
- à rejouer : ni accepté ni refusé (401, 403, 429, 5xx ou coupure).
- Utilité : modèles où la fonctionnalité est nécessaire. Un seul suffit
  à la garder. Aucun : elle est inutile et peut devenir
  optionnelle, ou sans effet si un modèle refuse des deux côtés.
  Aucun et un modèle à rejouer : pas de conclusion.

| Cas | openweight-large | openweight-medium | openweight-small | openweight-code | deepseek-v4-flash | gemma-4-31b-it | Utilité |
|---|---|---|---|---|---|---|---|
| `01-tool-calls-vides` | inutile | inutile | inutile | inutile | inutile | inutile | 0/6, fonctionnalité inutile |
| `02-identifiant-long` | inutile | inutile | inutile | inutile | inutile | inutile | 0/6, fonctionnalité inutile |
| `03-user-apres-tool` | inutile | nécessaire | inutile | inutile | inutile | inutile | 1/6, fonctionnalité nécessaire |
| `04-system-en-cours` | inutile | nécessaire | nécessaire | inutile | inutile | inutile | 2/6, fonctionnalité nécessaire |
| `05-chat-template-kwargs` | inutile | sans effet | sans effet | inutile | inutile | inutile | 0/6, fonctionnalité sans effet |
| `06-identifiant-court` | inutile | nécessaire | nécessaire | inutile | inutile | inutile | 2/6, fonctionnalité nécessaire |
| `07-identifiant-tiret` | inutile | nécessaire | nécessaire | inutile | inutile | inutile | 2/6, fonctionnalité nécessaire |
| `08-identifiant-huit` | inutile | nécessaire | nécessaire | inutile | inutile | inutile | 2/6, fonctionnalité nécessaire |
| `09-appel-outil-xml` | inutile | inutile | inutile | inutile | inutile | inutile | 0/6, fonctionnalité inutile |

## Motifs des refus, tels que le serveur les écrit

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

Réponses brutes conservées à côté de ce fichier.
Un refus ne se lit qu'avec son motif : il peut porter sur le cas
testé comme sur un défaut du scénario.
