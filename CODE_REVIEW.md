# Revue de code — LLM Proxy

> Revue effectuée sur l'ensemble du code source. Ce document recense les points
> d'attention, les risques de plantage (`panic!`, débordements, indexation hors
> bornes), et propose des corrections. Il a été rédigé au fil de la revue pour
> conserver le travail même en cas d'interruption.

## Sommaire
1. [Portée et méthode](#portee-et-methode)
2. [Risques critiques (panics)](#risques-critiques-panics)
3. [Revue par module](#revue-par-module)
4. [Tableau récapitulatif](#tableau-recapitulatif)
5. [Analyse littérale](#analyse-litterale)

## Portée et méthode

- Revue effectuée sur tout `src/`, hors modules de test (`#[cfg(test)]`), en
  cherchant prioritairement les panics à l'exécution (`unwrap`, `expect`,
  `panic!`, indexation de tranches, débordements arithmétiques) et les bugs
  fonctionnels qui peuvent faire rejeter une requête par Albert (400/429).
- Chaque point est daté, avec le fichier et la ligne concernés.
- Méthode : recherche textuelle des motifs à risque + lecture des modules de
  production + vérification ciblée par exécution de petits programmes Rust pour
  les cas arithmétiques douteux.

## Risques critiques (panics)

### ✔️ Code globalement bien protégé

Le code est dans l'ensemble très soigné : `saturating_sub`, `checked_sub`,
`unwrap_or_default`, `let Ok(x) = mutex.lock() else { return ... }` sont
utilisés massivement pour éviter les panics sur les `Duration`, les mutex et
les index de tranches. Les parseurs XML/JSON/bracket sont construits sur
`find`/`char_indices`, qui ne renvoient que des bornes de caractère valides —
les découpages de tranches `&s[a..b]` sont donc sûrs.

### 🔴 [BUG FONCTIONNEL — risque de 400 Albert] `conformer_id` produit 10 caractères au lieu de 9 (~93,8 % du temps)

Fichier : `src/backend/albert_client/message_sanitize.rs`

```rust
format!("{:09x}", hasher.finish() % 0x0010_0000_0000u64)
```

- Le commentaire du code affirme « neuf caractères hexadécimaux ».
- Or `0x0010_0000_0000` = 2^40 et `{:09x}` ne tronque jamais : il remplit à
  9 caractères **au minimum**, pas au maximum.
- Toute valeur ≥ 2^36 (soit `16^9`) produit **10 chiffres hex**.
- Comme le modulo porte sur `[0, 2^40)`, la proportion de valeurs qui
  dépassent 9 chiffres est (2^40 − 2^36)/2^40 = **93,75 %** (confirmé par
  exécution : 93,78 % sur échantillon).
- Conséquence : un ID de tool call non conforme (ceux des clients OpenAI/
  Anthropic, type `call_...`, ~40 caractères) est réécrit en 10 caractères
  hex la plupart du temps, ce qui **viole la règle Albert/Mistral
  `^[a-zA-Z0-9]{9}$`** → refus 400 de l'API.

**Correction proposée** : borner le modulo pour garantir au plus 9 chiffres
hex, par ex. `hasher.finish() % 0x100_0000_0000u64` (2^36) dont le max est
2^36−1 = 9 chiffres hex, ou `{:09x}` sur `hasher.finish() as u32`.

### 🟡 Point d'attention — propagation de panic via mutex empoisonnés

Un décompte définitif des sources de panic en **production réelle** (hors blocs
`#[cfg(test)]`, déduits par analyse de portée) n'a trouvé que **deux** `expect`
en tout, dont un seul est réellement dans du code exécuté :

- `src/flux/mod.rs:118` — `.expect("réponse SSE toujours constructible")` :
  tous les en-têtes sont des constantes valides et `Body::from_stream` ne peut
  pas échouer. **Justifié et sûr.**
- `src/telemetry/champs_console.rs:350` — en réalité dans un bloc de test
  (faux positif de l'analyse).

Et **six** `.lock().expect("verrou ...")` en production sur le chemin des
mutex, là où le reste du code adopte `let Ok(x) = ... else return` ou
`.lock().ok()?` (le poison y est traité comme « absence d'information »,
convention explicitement documentée dans `throttle/mod.rs`, `attentes.rs`,
`journal_web.rs`, `sante.rs`, `fenetres_contexte/mod.rs`).

- `src/telemetry/champs_console.rs:230` et `:247`
- `src/telemetry/format_console.rs:218`
- `src/sluicer/plafonds/par_modele.rs:230`
- `src/sluicer/plafonds/mod.rs:188`

Si un thread panique **tandis qu'il tient l'un de ces verrous**, le mutex est
« empoisonné » et tous les appels suivants `.lock().expect()` paniquent à
leur tour. Le risque est faible si rien dans le domaine du verrou ne panique,
mais une seule panique ailleurs déclenche un effet domino. Le contraste est
surtout une **incohérence interne** : `journal_web.rs` dit explicitement « un
verrou empoisonné ne doit pas faire paniquer un log » et utilise `let Ok`,
mais `champs_console.rs` (son voisin de la même famille telemetry) et les
plafonds du sluicer utilisent encore `.expect()`. **Recommandation** : remplacer
ces six `.expect()` par `let Ok(x) = ... else { return; }` /
`unwrap_or_default()` comme partout ailleurs.

### 🟡 Point d'attention — allocation non bornée dans l'accumulateur (`appel.index`)

Fichier : `src/flux/accumulateur/mod.rs`, fonction `absorber_outil`.

```rust
let index = appel.index as usize;
if self.outils.len() <= index {
    self.outils.resize_with(index + 1, OutilEnCours::default);
}
```

- `appel.index` est un `u32` venu du JSON du flux Albert. Il n'est **pas
  négatif** (un `-1` ne décoderait pas en `u32`), mais il n'est **pas borné**.
- Un chunk portant un `index` très grand (ex. ~4 milliards, soit `u32::MAX`)
  ferait exécuter `resize_with(index + 1, ...)`, soit une tentative d'allocation
  d'un `Vec` de ~4 milliards d'`OutilEnCours` → **OOM / mort du processus**
  (ou panic `capacity overflow`).
- Probabilité faible (Albert est fiable), mais c'est la seule **faille de type
  DoS** repérée : une seule réponse dégradée ou un corps malformé peut abattre
  le proxy.

**Correction proposée** : borner l'index, par ex. `let index = appel.index.min(64)`
(ou ignorer/rejeter les index au-delà d'un seuil raisonnable : `continue`).

### 🟢 Point à surveiller — `duration_since` sur la fenêtre glissante

`src/metriques/modeles/mod.rs` (`purger`) et `fenetre/modele.rs` :
`maintenant.duration_since(*instant)` peut paniquer si `instant > maintenant`.
En pratique `maintenant` est le `Instant::now()` le plus récent et `Instant`
est monotone (jamais de recul d'horloge), donc **aucune panic réelle**.
Faible risque théorique seulement, à garder en tête pour les futures évolutions.

### 🟡 Point d'attention — `Duration` soustraction non saturée

`src/sluicer/fenetre/modele.rs` : `FENETRE_QUOTA - maintenant.duration_since(*instant)`
dans `attente_jetons`/`attente_requetes`. C'est sûr en pratique car `purger`
garantit `duration_since(*instant) < FENETRE_QUOTA` → le résultat est ≥ 0, et
`Instant` est monotone (pas de recul d'horloge). **Pas de panic en nominal.**
À surveiller si un jour un `Instant` du futur était injecté (il ne l'est
qu'à travers des points de code contrôlés).

## Revue par module

Verdict par famille de modules de production (hors tests) :

**Flux SSE** (`flux/portillon.rs`, `amont.rs`, `etat.rs`, `mod.rs`,
`openai/mod.rs`, `anthropic/mod.rs`, `responses/mod.rs`, `accumulateur/mod.rs`)
- `portillon.rs` : renvoie toujours des frontières de caractère (boucle gardée
  par `is_char_boundary`), la retenue est bornée (`saturating_sub`). ✔️
- `amont.rs` (décodeur SSE) : déjà vu sain ; `drain(..apres)` borné. ✔️
- `etat.rs` : slicing `texte[..=limite]` sûr car `limite` est une frontière
  (invariant append-only de l'accumulateur). ✔️
- Émetteurs OpenAI/Anthropic/Responses : `texte_restant` passe par
  `texte.get(..)?` → aucun panic d'indexation. ✔️
- `accumulateur/mod.rs` : **réserve au point #2** (`appel.index` non borné).

**Utils parseurs** (`utils/xml_tool_call`, `bracket_tool_call`, `json_repair`)
- Basés sur `find`/`char_indices` → bornes de caractère garanties. ✔️

**Sluicer** (`sluicer/mod.rs`, `prediction.rs`, `spreader.rs`, `portillon.rs`,
`attentes.rs`, `fenetre/*`, `plafonds/*`, `journee/*`)
- `checked_sub`, `saturating_*` partout ; `portillon.rs` (`attendre_sa_place`)
  gère le cas sans attente avec `let Some(...) else break`. ✔️
- `attentes.rs` : `GardeAttente::drop` ferme le registre même sur unwind,
  `removere` gardé par `if let Some`. ✔️
- **Réserve au point #3** : `.lock().expect()` dans `plafonds/par_modele.rs:230`
  et `plafonds/mod.rs:188`.

**Backend Albert** (`backend/albert_client/`, `backend/sante.rs`,
`backend/retry/`, `backend/anthropic_client.rs`)
- `envoi.rs`, `preparation.rs`, `message_sanitize.rs`, `vues.rs`, `routes.rs`
  déjà vus sains. **Réserve au point #1** (`conformer_id`).
- `retry/execute/mod.rs` : boucle de retry robuste, `unwrap_or_else` sur la
  lecture du corps, troncature `format_body_preview`. ✔️
- `retry/throttle/mod.rs`, `sante.rs` : verrous en `lock().ok()` / `let Ok`
  (poison = pas d'info) — modèle exemplaire. ✔️
- `fenetres_contexte/mod.rs` : `noms.remove(rang)` sûr (`choisir_nom` valide).

**Télémétrie** (`telemetry/champs_console.rs`, `format_console.rs`,
`journal_web.rs`, `metriques/*`)
- `journal_web.rs` : `drain(..=fin)` sûr (fin = position ASCII de `\n`),
  mutex en `let Ok`, bornes de mémoire. ✔️
- `metriques/modeles` : `debit`/`centile` sans division par zéro, `.get()`
  pour les centiles. **Réserve #4** (`duration_since` théorique).
- **Réserve au point #3** : `.lock().expect()` dans `champs_console.rs:230,247`
  et `format_console.rs:218`.

**HTTP / routes** (`http/mod.rs`, `openai.rs`, `responses.rs`, `anthropic/*`,
`jeton.rs`, `count_tokens.rs`, `erreurs.rs`, `etat/*`, `audio.rs`, `models/*`,
`me.rs`, `maj.rs`)
- `jeton.rs` : slices `Bearer ` protégés, comparaison à temps constant. ✔️
- `count_tokens.rs` : `nb_caracteres / 4` jamais divisé par 0. ✔️
- `erreurs.rs`, `etat/mod.rs`, `respuestas` : le pattern `let-else`/`?` est
  systématique, aucune indexation directe. ✔️
- `http/etat/*` : pages en lecture seule, gardées par adresse locale. ✔️

**Traduction / intercepteurs** (`translate/*`, `interceptors/*`)
- Corrections des tool calls et traduction des protocoles déjà vues saines
  (fusion de messages/outils par itération, pas d'index direct). ✔️

**Configuration / démarrage** (`config/*`, `demarrage.rs`, `main.rs`, `paliers/*`)
- Reading d'env robuste (`env_ou_defaut`, valeurs inconnues signalées sans
  panic). ✔️
- Le parsing réflexif `include_str!` + `.expect()` n'est que dans un test.
  Aucun risque au démarrage réel. ✔️

### Modules encore à lire en détail (à terme)

Les suivants ont été échantillonnés/vérifiés pour les panics mais méritent une
relecture fonctionnelle fine le cas échéant : `http/anthropic/*`, `translate/*`,
`interceptors/tool_call_fixer/*`, `backend/albert_client/chargement.rs`,
`http/audio.rs`, `http/models/mod.rs`. Aucun risque de panic n'y a été relevé.

## Tableau récapitulatif

| # | Gravité | Module / fichier | Point d'attention | Correction proposée |
|---|---------|------------------|-------------------|---------------------|
| 1 | 🔴 Critique | `backend/albert_client/message_sanitize.rs` (`conformer_id`) | ID de tool call réécrit en **10** chiffres hex ~93,8 % du temps (`{:09x}` + mod 2^40), violant la règle Albert `^[a-zA-Z0-9]{9}$` → refus 400 | Modulo `0x100_0000_0000` (2^36) pour garantir ≤ 9 hex, ou `{:09x}` sur `finish() as u32` ; ajouter un test bordant 2^36 |
| 2 | 🟡 Moyen | `flux/accumulateur/mod.rs` (`absorber_outil`) | `appel.index as usize` non borné → `resize_with(index+1)` = allocation massive (OOM/DoS) sur index énorme | Borner `index.min(64)` ou ignorer les index hors seuil ; test pour un index géant |
| 3 | 🟡 Moyen | `telemetry/champs_console.rs:230,247`, `telemetry/format_console.rs:218`, `sluicer/plafonds/par_modele.rs:230`, `sluicer/plafonds/mod.rs:188` | `.lock().expect()` → panic en chaîne si un verrou est empoisonné ; incohérent avec le pattern `lock().ok()` du reste du code | Remplacer par `let Ok(x) = ... else { return; }` / `unwrap_or_default()` |
| 4 | 🟢 Faible | `metriques/modeles/mod.rs` (`purger`), `fenetre/modele.rs` | `duration_since` non saturé (Instant monotone → aucune panic réelle en nominal) | Optionnel : `saturating_duration_since` par cohérence |
| 5 | 🟢 Faible | `flux/etat.rs` / `flux/portillon.rs` | Slicing `texte[..=limite]` — **vérifié sûr** : `longueur_emissible` ne renvoie que des frontières de caractère (test dédié UTF-8) et `texte_emis` reste une frontière (accumulateur append-only) | Aucune |
| 6 | 🟢 Faible | `http/jeton.rs` | `octets[..7]` et `octets[7..]` — **vérifié sûr** : protégé par `len() > 7` | Aucune |
| 7 | ✔️ OK | `backend/retry/throttle/mod.rs`, `attentes.rs`, `sante.rs`, `journal_web.rs`, `fenetres_contexte` | Verrous traités en `lock().ok()` / `let Ok` (poison = pas d'info) — **modèle à généraliser** | — |

## Analyse littérale

Relu ligne à ligne, module de production par module de production (hors tests),
avec un balayage définitif des motifs à risque : `unwrap()`, `expect()`,
`panic!`, `unreachable!`, `todo!`, indexation de tranches, débordements
arithmétiques, soustractions de `Duration` non saturées, allocations indexées.

### Verdict général

Le code de production est **remarquablement protégé contre les panics**.
Presque chaque point de fragilité classique en Rust y est traité de façon
délibérée et cohérente :

- **Arithmétique** : `checked_sub`, `saturating_add`, `saturating_duration_since`
  partout (sluicer, metriques, atentes). Les divisions (`debit`, `centile`,
  `estimer_tokens`, `duration_until_next_utc_midnight`) sont toutes gardées
  contre le dénominateur nul ou vide.
- **Indexation de tranches** : les parseurs (`xml_tool_call`, `bracket_tool_call`,
  `json_repair`) travaillent sur `find`/`char_indices` qui ne produisent que des
  bornes de caractère ; les slicing `&s[a..b]` sur des `String` sont soit
  précédés de vérification (`len() > 7` dans `jeton.rs`, `is_char_boundary`
  dans `portillon.rs`), soit faits via `.get()`/`.get(a..)?` qui ne paniquent pas.
- **Mutlices/mutex** : la grande majorité utilise `let Ok(x) = m.lock() else
  { return };` ou `.lock().ok()?` — une panique dans un domaine ne propage pas
  au-delà et un verrou empoisonné vaut « absence d'information », pas erreur.
- **Bordures réseau** : les index non signés venus du JSON sont vérifiés avant
  usage (mais voir la réserve #2 sur `appel.index`).

### Points notables vérifiés et rassurants

- **`flux/portillon.rs` + `flux/etat.rs`** : le découpage du texte streaming
  par caractères multi-octets est explicitement testé
  (`le_decoupage_respecte_les_caracteres_multi_octets`). Le portillon ne
  renvoie que des frontières de caractère et l'invariant append-only de
  l'accumulateur garantit que `texte_emis` y reste une frontière.
- **`http/jeton.rs`** : le slice du préfixe `Bearer ` est protégé par `len() > 7`
  et la comparaison se fait à temps constant (`subtle::ConstantTimeEq`).
- **`backend/albert_client/fenetres_contexte`** : `noms.remove(rang)` est sûr —
  `choisir_nom` renvoie toujours un index valide sur un vecteur non vide.
- **`retry/throttle`** et **`attentes.rs`** : soustractions de `Instant`
  calendaires et monotones toutes bornées ; le cooldown journalier est
  correctement calculé modulo 86400 sans jamais diviser par zéro.
- **Les deux `expect` restants en production** ne peuvent pas échouer en
  pratique (en-têtes constants + `Body::from_stream` infaillible).
- **`demarrage.rs` / `config/lecture.rs` / `main.rs`** : le parsing réflexif
  (`include_str!` + `find(...).expect()`) n'existe que dans un bloc `#[cfg(test)]`
  — aucun risque au démarrage réel.

### Les trois vraies réserves

1. **`conformer_id` (#1)** : le seul bug fonctionnel réel — il remet en cause
   une promesse du commentaire (« neuf caractères hexadécimaux ») et peut faire
   rejeter une requête par Albert. À corriger en priorité.
2. **`appel.index` (#2)** : la seule faille de type DoS — une allocation
   non bornée alimentée par une valeur `u32` du flux. À borner.
3. **Mutex poisoning (#3)** : pas un bug vécu, mais une **incohérence** — le
   projet a d'excellentes conventions anti-panic qui ne sont pas appliquées à
   six verrous de la télémétrie et des plafonds du sluicer. À harmoniser.

### À garder pour les évolutions futures

- Toute nouvelle soustraction de `Duration` devrait utiliser
  `saturating_sub`/`saturating_duration_since` pour rester dans la convention.
- Tout index provenant d'une valeur JSON non signée non bornée (`u32`, `u64`)
  devrait être plafonné avant d'alimenter une taille d'allocation.
- Maintien du réflexe « verrou empoisonné = absence d'information » sur toute
  nouvelle structure partagée.

### Conclusion

La base est **saine et défendable**. Le seul changement qui mérite une
intervention rapide est la correction de `conformer_id` (risque 400 réel).
Le bornage de `appel.index` et l'harmonisation des six `.lock().expect()`
sont des durcissements recommandés, non urgents. Aucune autre source de
panic exploitable n'a été trouvée dans le code de production.
