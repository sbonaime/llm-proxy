# Feuille de route

Ce fichier ne garde que ce qui reste à faire. Les décisions déjà prises et
livrées sont dans le CHANGELOG et dans `docs/notes-techniques.md`.

## Fenêtre de contexte réellement servie

Mesuré le 2026-08-26 : Albert déclare 262 144 jetons pour `openweight-code`
(qwen3-coder), le modèle refuse vers 131 072. Le mécanisme de correction
existant ne mord pas, parce que le refus cite la fenêtre déclarée et non celle
qui est servie. Le pourcentage de contexte porte donc sur le double de la
limite réelle, et l'alerte à 85 % ne part jamais.

Règle retenue le 2026-08-27 :

- [ ] Garder par modèle le plus grand `usage.prompt_tokens` accepté. C'est le
  compte du tokeniseur d'Albert, disponible sur les deux chemins, y compris en
  flux. `estimer_tokens` reste cantonné à `/v1/messages/count_tokens`.
- [ ] Ce plancher remonte à chaque requête acceptée plus grande, sinon
  l'occupation dépasse 100 % et la fenêtre ne se rouvre jamais si Albert
  élargit.
- [ ] Sur refus : fenêtre = plancher s'il existe, sinon fenêtre citée. Plus
  besoin de comparer la fenêtre citée à la fenêtre déclarée, et le cas deepseek
  est rattrapé au passage.
- [ ] Le plancher survit à `remplir()` : c'est une observation, elle reste
  vraie. Le rabattement, lui, suit le régime actuel des corrections, perdu au
  rechargement horaire et réappris au prochain refus.
- [ ] Dans `corriger()`, le plancher prime sur la valeur citée : sans cela, le
  refus suivant réécrit la fenêtre déclarée par-dessus le rabattement.

Cas défavorable accepté : un refus alors que le plancher est bas rabat la
fenêtre trop bas pour une heure. À signaler dans le journal plutôt qu'à corriger
par un seuil de plausibilité, qui manquerait le cas qwen (48 % de la
déclaration).

Pi et jcode lisent `max_context_length` pour leur fenêtre déclarée (`pi.md`,
`jcode.md`), Crush et DBeaver l'ignorent. Le verrouillage jusqu'au rechargement
horaire est donc réel pour ces deux clients. Comportement de Claude Code
inconnu.

Ordre d'implémentation :

1. `fenetres_contexte/mod.rs` : champ `planchers` dans `Etat`, non vidé par
   `remplir()`. Méthode `observer(modele, prompt_tokens)` qui monte le plancher
   et relève la fenêtre sous tous les noms, même boucle que `corriger()`, à
   factoriser. Dans `corriger()`, la fenêtre prend le plancher s'il existe.
2. `albert_client/mod.rs`, `journaliser()` : appeler `observer()` avant de lire
   `fenetre_de()`. La lecture est aujourd'hui en tête de fonction, et la requête
   qui fait monter le plancher afficherait plus de 100 % dans le journal.
3. `corriger_fenetre_apres_refus()` : `fenetre_citee` ne sert plus qu'à
   reconnaître un refus de contexte. Sans lui, un 429 ou un 500 rabattrait la
   fenêtre. Message de journal à reformuler, il doit dire si la valeur vient du
   plancher ou du refus.
4. Tests dans `fenetres_contexte/tests.rs` et `tests/reprise_fenetres.rs`.

Rien à toucher dans `plafonner()`, la page d'état, `flux/accumulateur` ni
`context_log` : tous lisent `instantane()`.

## Jeton partagé sur l'API (`PROXY_API_KEY`)

Aujourd'hui c'est tout ou rien : boucle locale, ou `PROXY_HOST=0.0.0.0` et la
clé Albert servie à qui atteint le port, sans aucune identité. Monter un reverse
proxy authentifiant pour trois postes est disproportionné.

- [ ] `PROXY_API_KEY` absente, rien ne change. Présente, le proxy compare
  l'en-tête `Authorization` du client et refuse s'il ne correspond pas.
- [ ] Comparaison à temps constant : un `==` sur les octets laisse deviner le
  secret.
- [ ] Accepter `Authorization: Bearer` et `x-api-key`. Les clients OpenAI
  envoient le premier, et Claude Code envoie le second dès qu'il est configuré
  par `ANTHROPIC_API_KEY` plutôt que par `ANTHROPIC_AUTH_TOKEN`.
- [ ] 401 avec `WWW-Authenticate: Bearer`, même réponse que le jeton soit absent
  ou faux. Jamais journalisé.
- [ ] Le contrôle se pose en `route_layer` sur `routes_api()`, sous le
  `CorsLayer` : `layer` répondrait 401 sur un 404, et un CORS interne ferait
  refuser le préflight `OPTIONS` avant d'y répondre.

Décision, sans travail associé : les pages locales restent sur la boucle locale,
jeton valide ou non. Les gardes `is_loopback` le font déjà.

## Proxy sortant (réseau filtré)

Chantier sans objet : `reqwest` active `system-proxy` par défaut et lit
`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` et `NO_PROXY` dans l'environnement.
`dotenvy` posant les variables du `.env` avant la construction des clients,
`HTTPS_PROXY` dans le `.env` suffit pour les quatre clients du proxy, celui de
la vérification de version sur Codeberg compris. Les trois variables
`UPSTREAM_PROXY*` et la branche `origin/proxy-sortant` n'ont plus lieu d'être.

- [ ] Documenter `HTTPS_PROXY` dans `.env.example` et dans la documentation,
  identifiants dans l'URL compris.
- [ ] Vérifier avec un proxy local que le mot de passe n'apparaît ni au
  démarrage, ni dans un message d'erreur quand le proxy est injoignable.

## Prochaine publication

- [ ] Passer `Cargo.toml` de `0.10.0` à `0.10.1`. La couverture du PDF annonce
  déjà `v0.10.1`, anticipation volontaire : sans le bump, les deux divergent
  pour de bon.
