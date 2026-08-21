# Feuille de route

## Jeton partagé sur l'API (`PROXY_API_KEY`)

- [ ] Aujourd'hui c'est tout ou rien : boucle locale, ou `PROXY_HOST=0.0.0.0` et la clé Albert servie à qui atteint le port, sans aucune identité. Monter un reverse proxy authentifiant pour trois postes est disproportionné.
- [ ] `PROXY_API_KEY` absente, rien ne change. Présente, le proxy compare l'en-tête `Authorization` du client et rend 401 s'il ne correspond pas.
- [ ] Comparaison à temps constant : un `==` sur les octets laisse deviner le secret.
- [ ] **À trancher** : les pages locales restent-elles sur la boucle locale même avec un jeton valide ? Je les y laisserais, elles n'ont pas à sortir de la machine.
- [ ] **À trancher** : quel code quand le jeton manque, 401 ou 403 ? Et ne jamais le journaliser.

## Proxy sortant (réseau filtré)

- [ ] Atteindre l'API Albert à travers un proxy sortant, pour les postes derrière le filtrage d'un rectorat ou d'une université. Trois variables : `UPSTREAM_PROXY`, `UPSTREAM_PROXY_USER`, `UPSTREAM_PROXY_PASSWORD`.
- [ ] La branche `origin/proxy-sortant` (commit du 2026-06-22) porte déjà ce travail, mais elle est **à réimplémenter, pas à rebaser** : elle part de 129 commits en arrière et modifie `src/backend/albert_client.rs`, qui est devenu un répertoire depuis le découpage des fichiers de plus de 200 lignes.
- [ ] **À trancher** : le passthrough Anthropic doit-il passer par ce proxy ? La branche d'origine ne touchait que le client Albert, mais `src/backend/anthropic_client.rs` existe depuis et se heurterait au même filtrage.
- [ ] **À trancher** : que faire quand le proxy sortant est injoignable ? Et ne jamais journaliser le mot de passe, ni dans l'URL affichée au démarrage.

## Préfixe des modèles

- [x] Le préfixe `anthropic-albert/` exposé par `/v1/models` est conservé : Claude Code ignore, dans son sélecteur `/model`, tout identifiant qui ne commence pas par `claude` ou `anthropic`. Le renommer aurait cassé la découverte automatique des modèles Albert côté Claude Code.
- [x] `/v1/chat/completions` retire désormais ce préfixe au même titre que `/v1/messages`. Un client OpenAI qui réutilise tel quel l'identifiant renvoyé par `/v1/models` fonctionne donc sans avoir à le retirer lui-même.
- [x] Documentation de la configuration Hermes Agent ajoutée, voir `docs/clients/hermes-agent.md`.
- [ ] Le préfixe fait disparaître les modèles de la liste déroulante de DBeaver, qui ne retient que les identifiants commençant par `gpt-` ou par `o`. Le contournement documenté est la saisie manuelle du modèle. Exposer aussi les alias nus sur `/v1/models` doublerait chaque entrée pour tous les clients afin de contenter celui-ci : **à trancher** si un deuxième client se heurte à la même heuristique.

## Dette technique

- [x] `cargo fmt --check` échouait sur de nombreux fichiers préexistants (aucun `rustfmt.toml`, aucune intégration continue ne l'imposait). Le dépôt a été reformaté en un commit dédié `style: cargo fmt`, séparé de tout changement fonctionnel. Le contrôle est désormais imposé par `releases.sh`, qui exécute `cargo fmt --check`, `cargo clippy -D warnings` et `cargo test` avant toute publication.
