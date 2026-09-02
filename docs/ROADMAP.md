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

Le TPM par modèle est livré : même rang, même garde-fou. L'avertissement sur
les plafonds sans nom de modèle ne sort plus que si le rattachement échoue.
- [ ] Surveiller l'issue #641 d'OpenGateLLM : elle remplace le système de types
  par des capacités et touche au concept de routeur dont dépend l'alignement.
- [ ] Libellé du TPD. Aucun refus journalier n'a encore été vu : le code
  accepte deux formes plausibles, `input tokens per day` et `tokens per day`.
  À réduire à une seule dès qu'un vrai refus en montre une.
- [ ] Assiette du comptage TPM. Etalab veut ne plus compter que les jetons
  recalculés par vLLM, sans date. Le témoin de `src/sluicer/journee/releve.rs`
  le signalera ; voir `docs/notes-techniques.md`.

## Contournements d'Albert : lesquels servent encore

Albert change ses modèles, le proxy garde des corrections écrites pour des
refus d'hier. Mesuré le 2026-09-02, une requête par cas en direct sur Albert,
sur openweight-large, -medium et -small.

Toujours nécessaire, ne pas toucher :

- Appels d'outils en texte : openweight-code répond en `<tool_call>`,
  openweight-medium en `[TOOL_CALLS]`. Seul openweight-large rend du JSON.
- Identifiants d'outil à 9 caractères : openweight-small refuse `c1`.
- Pont entre `tool` et `user`, repli des `system` en cours de conversation,
  pas de `chat_template_kwargs` : 400 sur medium et small (tokenizer Mistral).
- Traduction `/v1/messages` et `/v1/responses` : Albert répond 404.

Fréquence sur un agent réel, session Crush du 2026-09-02 : 7 requêtes, 7 ponts
`tool` -> `user` et 7 raccourcissements d'identifiants. Un agent à outils
déclenche les deux à chaque tour, pas de temps en temps.

Nuance : openweight-large accepte le `user` après `tool` et l'identifiant
long (mesuré 200 les deux). Ces deux rejets sont certains sur medium et
small, pas sur large. Le bilan de la page d'état ne le sait pas, il classe
sans regarder le modèle.

Ces corrections ne coûtent rien tant qu'elles ne se déclenchent pas. Une
variable à `false` par défaut casserait medium, small et code au premier
appel d'outil : pas d'interrupteur, on supprime quand la mesure dit obsolète.

- [ ] Supprimer la suppression de `tool_calls: []` : accepté aujourd'hui par
  les trois modèles.
- [ ] Réparation du JSON des arguments : sur le pi4, 9 déclenchements en un
  mois, tous irréparables, jamais une réussite. Garder l'avertissement,
  retirer la réparation ?
- [ ] Poser le script de mesure dans `scripts-test/` et le rejouer à chaque
  changement de modèles sur Albert.

Usage du pi4 depuis le 22 août : 199 appels, 195 sur openweight-large, aucune
correction déclenchée. Le proxy y sert de portillon de quota et de relais
audio. Un seul client (hermes-agent), un seul modèle : la preuve est la mesure
directe, pas ce journal.

## Prochaine publication

- [ ] Recompiler `docs/documentation.pdf` : trois passes, puis vérifier la
  table des matières.
- [ ] Dater la section `[Non publié]` du CHANGELOG.
