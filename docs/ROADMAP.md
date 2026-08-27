# Feuille de route

Ce fichier ne garde que ce qui reste à faire. Les décisions déjà prises et
livrées sont dans le CHANGELOG et dans `docs/notes-techniques.md`.

## Fenêtre de contexte réellement servie

Livrée. Le plancher observé, plus grand `usage.prompt_tokens` accepté, sert de
fenêtre au refus suivant et survit au rechargement horaire.

- [ ] Observer en usage réel : un refus alors que le plancher est bas rabat la
  fenêtre trop bas pour une heure. Les clients qui lisent `max_context_length`
  s'y tiennent et ne la font pas remonter. Pi et jcode le lisent, Crush et
  DBeaver l'ignorent, Claude Code n'a pas été sondé.

## Proxy sortant (réseau filtré)

Sans objet, `reqwest` lit `HTTPS_PROXY` nativement. Documenté dans
`.env.example` et `docs/securite.md`. Vérifié sur deux cas, proxy injoignable
et proxy qui refuse en 407 : l'appel échoue sans repli en direct, et les
identifiants ne fuient ni dans le journal ni dans la réponse.

- [ ] Prouver qu'un 200 traverse un vrai proxy CONNECT. Les deux cas d'échec
  sont couverts, le passage ne l'est pas.

## Prochaine publication

- [ ] Recompiler `docs/documentation.pdf` : trois passes, puis vérifier la
  table des matières.
- [ ] Dater la section `[Non publié]` du CHANGELOG.
