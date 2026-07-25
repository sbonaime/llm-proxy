# Feuille de route

## Préfixe des modèles

- [x] Le préfixe `anthropic-albert/` exposé par `/v1/models` est conservé : Claude Code ignore, dans son sélecteur `/model`, tout identifiant qui ne commence pas par `claude` ou `anthropic`. Le renommer aurait cassé la découverte automatique des modèles Albert côté Claude Code.
- [x] `/v1/chat/completions` retire désormais ce préfixe au même titre que `/v1/messages`. Un client OpenAI qui réutilise tel quel l'identifiant renvoyé par `/v1/models` fonctionne donc sans avoir à le retirer lui-même.
- [x] Documentation de la configuration Hermes Agent ajoutée, voir `docs/clients/hermes-agent.md`.

## Dette technique

- [x] `cargo fmt --check` échouait sur de nombreux fichiers préexistants (aucun `rustfmt.toml`, aucune intégration continue ne l'imposait). Le dépôt a été reformaté en un commit dédié `style: cargo fmt`, séparé de tout changement fonctionnel. Le contrôle est désormais imposé par `releases.sh`, qui exécute `cargo fmt --check`, `cargo clippy -D warnings` et `cargo test` avant toute publication.
