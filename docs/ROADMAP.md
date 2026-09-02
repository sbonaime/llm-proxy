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
et proxy qui refuse en 407 : l'appel échoue sans repli en direct et les
identifiants ne fuient ni dans le journal ni dans la réponse.

Vérifié le 2026-09-02 : un 200 traverse un vrai proxy CONNECT, en réponse
directe comme en flux. Le journal du proxy montre un tunnel par client
`reqwest` et `ss` ne voit aucune connexion directe vers Albert.

## Quotas d'Albert

Livré le 2026-09-01 : prise de place sous verrou unique, quotas journaliers
appris des refus, relevé de la consommation du jour, plafond TPM en dur.

Le plafond RPM au démarrage est livré : le proxy le déduit du compte en
alignant les routeurs sur les modèles par rang de création. `ALBERT_RPM` ne
sert plus qu'à corriger une déduction fausse.

- [ ] Le même alignement donnerait le TPM par modèle, 128k contre 246k, et
  retirerait l'avertissement sur les plafonds TPM sans nom de modèle.
- [ ] Surveiller l'issue #641 d'OpenGateLLM : elle remplace le système de types
  par des capacités et touche au concept de routeur dont dépend l'alignement.
- [ ] Libellé du TPD. Aucun refus journalier n'a encore été vu : le code
  accepte deux formes plausibles, `input tokens per day` et `tokens per day`.
  À réduire à une seule dès qu'un vrai refus en montre une.
- [ ] Assiette du comptage TPM. Etalab veut ne plus compter que les jetons
  recalculés par vLLM, sans date. Le témoin de `src/sluicer/journee.rs` le
  signalera ; voir `docs/notes-techniques.md`.

## Prochaine publication

- [ ] Recompiler `docs/documentation.pdf` : trois passes, puis vérifier la
  table des matières.
- [ ] Dater la section `[Non publié]` du CHANGELOG.
