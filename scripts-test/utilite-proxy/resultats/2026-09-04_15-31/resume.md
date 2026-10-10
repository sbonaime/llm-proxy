# Contournements d'Albert : ce que la mesure dit

Mesuré le 2026-09-04_15-31, 3 passe(s) par couple cas/modèle,
en direct sur https://albert.api.etalab.gouv.fr/v1, sans passer par le proxy.

| Cas | openweight-large | openweight-medium | openweight-small | openweight-code | deepseek-v4-flash | gemma-4-31b-it |
|---|---|---|---|---|---|---|
| `01-tool-calls-vides` | accepté | accepté | accepté | accepté | accepté | accepté |
| `02-identifiant-long` | accepté | accepté | accepté | accepté | accepté | accepté |
| `03-user-apres-tool` | accepté | refusé | accepté | accepté | accepté | accepté |
| `04-system-en-cours` | accepté | refusé | refusé | accepté | accepté | accepté |
| `05-chat-template-kwargs` | accepté | refusé | refusé | accepté | accepté | accepté |
| `06-identifiant-court` | accepté | refusé | refusé | accepté | accepté | accepté |

## Motifs des refus, tels qu'Albert les écrit

- `03-user-apres-tool` / `openweight-medium` : Unexpected role 'user' after role 'tool'
- `04-system-en-cours` / `openweight-medium` : Unexpected role 'system' after role 'assistant'
- `04-system-en-cours` / `openweight-small` : Unexpected role 'system' after role 'assistant'
- `05-chat-template-kwargs` / `openweight-medium` : chat_template is not supported for Mistral tokenizers.
- `05-chat-template-kwargs` / `openweight-small` : chat_template is not supported for Mistral tokenizers.
- `06-identifiant-court` / `openweight-medium` : Tool call id was c1 but must be a-z, A-Z, 0-9, with a length of 9.
- `06-identifiant-court` / `openweight-small` : Tool call id was c1 but must be a-z, A-Z, 0-9, with a length of 9.

Réponses brutes conservées à côté de ce fichier.
Un refus ne se lit qu'avec son motif : il peut porter sur le cas
testé comme sur un défaut du scénario.
