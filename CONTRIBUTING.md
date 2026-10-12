# Contribuer à llm-proxy

Merci de votre intérêt pour le projet. Les contributions sont les bienvenues :
correction de bug, amélioration de la documentation, nouvelle fonctionnalité.

## Signaler un bug ou proposer une amélioration

Ouvrez une [issue sur Codeberg](https://codeberg.org/jbousquie/llm-proxy/issues).
Pour un bug, décrivez le comportement attendu et le comportement observé, la
version du proxy (affichée dans la bannière au démarrage), le client utilisé
(OpenCode, Claude Code, Vibe...) et, si possible, les logs obtenus avec
`RUST_LOG=debug`.

## Proposer un changement

1. Forkez le dépôt sur Codeberg, puis clonez votre fork.
2. Créez une branche depuis `master` :
   `git switch -c feat/ma-fonctionnalite master`.
3. Avancez par petites étapes, en vérifiant la compilation et les tests à chaque
   étape.
4. Ouvrez une pull request vers la branche `master` du dépôt principal.

## Environnement de développement

Prérequis : Rust 1.70 ou plus récent (`rustup` recommandé).

```bash
cargo build      # compiler
cargo run        # lancer le proxy (voir .env.example pour le .env)
```

## Tests

```bash
cargo test       # tests unitaires et d'intégration
```

Codeberg n'exécute aucune intégration continue (pas d'Actions) : lancez donc
impérativement `cargo build` et `cargo test` en local avant d'ouvrir une pull
request, rien ne les vérifiera automatiquement. Des scripts de test manuels sont
aussi fournis, listés dans [scripts-test/README.md](scripts-test/README.md).

`./scripts-test/avant-commit/qualite.sh` enchaîne fmt, clippy (avec et sans les tests),
les tests, les tests JS de la page d'état et des vérifications de style
(panic-safety hors tests, ponctuation, longueur des commentaires) ; il ne
corrige rien, lancez-le avant de commiter. `--rapide` saute les commandes
cargo/node et ne fait que les vérifications de style, en quelques secondes.

Le tag local `revue-ok` marque le dernier commit relu ; la revue suivante
porte sur `git diff revue-ok..HEAD`. Pour le déplacer :
`git tag -f revue-ok <hash>`.

## Style de code

- Formatez avec `cargo fmt` avant de commiter et visez un `cargo clippy` sans
  avertissement.
- Écrivez un code simple et lisible, commenté en français : un commentaire
  au-dessus de chaque fonction explique son rôle.
- Ne codez pas de valeur en dur : passez par la configuration.
- Pour le trajet d'une requête, voir
  [docs/architecture.md](docs/architecture.md) ; pour la carte des modules et
  les choix techniques, `docs/documentation.pdf` et `docs/PLAN.md`.

## Langue et typographie

- La documentation et les commentaires sont rédigés en français, correctement
  accentués (y compris sur les majuscules).
- Ponctuation ASCII uniquement : guillemets droits (`"`), pas de guillemets
  courbes ni de guillemets français ; tiret simple (`-`) et jamais de tiret
  long ; trois points (`...`) plutôt que le caractère de points de suspension.

## Messages de commit

Adoptez le style conventionnel `type(scope): description`, à l'impératif et
concis. Types courants : `feat`, `fix`, `docs`, `chore`, `refactor`, `test` ;
le scope entre parenthèses est optionnel.

```
fix(albert): raccourcir les identifiants de tool calls trop longs
docs(readme): corriger le nombre d'endpoints exposés
```

## Journal des modifications

Ajoutez une entrée sous la section `## [Non publié]` du
[CHANGELOG.md](CHANGELOG.md), au format
[Keep a Changelog](https://keepachangelog.com/fr/1.0.0/) (rubriques Ajouté,
Modifié, Corrigé, Documentation...).

Une ligne par changement : cette section devient les notes de la version
publiée. Quand un comportement change, la ligne dit ce que l'utilisateur doit
régler pour garder l'ancien.

## Publication d'une release (mainteneurs)

Codeberg n'exécute pas d'Actions : rien n'est compilé ni publié
automatiquement. Les binaires Linux et Windows sont donc produits en local
(cross-compilation via la cible `x86_64-pc-windows-gnu`) puis attachés à la
release avec `tea`. Voir le script `releases.sh`.

Ils sont publiés sous forme d'archives (`.tar.gz` pour Linux, `.zip` pour
Windows) contenant l'exécutable, `docs/documentation.pdf`, `.env.example` et
`LICENSE.md`. Le PDF est lu au commit publié et la version imprimée sur sa
page de garde est comparée à celle gravée dans chaque exécutable : il faut
donc l'avoir recompilé et commité, sans quoi le script refuse de publier.

Les notes de version sont la section de la version dans le CHANGELOG. Si elle
est trop longue, écrivez une note à la main dans
`docs/notes-de-version/<TAG>.md` : le script la préfère, le README de ce
dossier en donne les règles.

## Licence

En contribuant, vous acceptez que votre contribution soit publiée sous la
Licence Ouverte 2.0 (Etalab), comme le reste du projet (voir
[LICENSE.md](LICENSE.md)).
