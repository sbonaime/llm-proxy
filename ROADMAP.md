# ROADMAP

## Prefixe des modeles

- [x] Le prefixe 'anthropic-albert/' expose par /v1/models est conserve : Claude Code ignore, dans son selecteur /model, tout identifiant qui ne commence pas par claude ou anthropic. Le renommer aurait casse la decouverte automatique des modeles Albert cote Claude Code.
- [x] /v1/chat/completions retire desormais ce prefixe au meme titre que /v1/messages. Un client OpenAI qui reutilise tel quel l'id renvoye par /v1/models fonctionne donc sans avoir a le retirer lui-meme.
- [x] Documentation de la configuration Hermes Agent ajoutee, voir docs/clients/hermes-agent.md.

## Dette technique

- [ ] `cargo fmt --check` échoue sur de nombreux fichiers préexistants (aucun rustfmt.toml, aucune CI ne l'impose). À traiter en un commit dédié `style: cargo fmt`, séparé de tout changement fonctionnel, pour ne pas polluer les diffs de revue avec du bruit de mise en forme.
