# Installation via Nix

Le dépôt fournit un flake Nix (`flake.nix`, modules dans `nix/`) : un paquet
`llm-proxy` et un module home-manager pour l'intégrer à sa session (voir
[nix/README.md](../nix/README.md)).

## Lancer sans installation

```bash
nix run git+https://codeberg.org/jbousquie/llm-proxy.git
```

Le binaire cherche un fichier `.env` dans le répertoire courant, comme
n'importe quelle installation (voir `.env.example`). Sans lui, il faut passer
au moins `ALBERT_API_KEY` en variable d'environnement :

```bash
ALBERT_API_KEY=votre_cle_api_ici nix run git+https://codeberg.org/jbousquie/llm-proxy.git
```

## Installer dans son profil

```bash
nix profile install git+https://codeberg.org/jbousquie/llm-proxy.git
```

## Compiler

```bash
git clone https://codeberg.org/jbousquie/llm-proxy.git
cd llm-proxy
nix build
```

Le binaire est produit dans `result/bin/llm-proxy`. `nix develop` ouvre un
environnement de développement avec `rust-analyzer`, `clippy` et `rustfmt`.

## home-manager

`flake.homeModules.llm-proxy` déclare `programs.llm-proxy` et
`services.llm-proxy` (service systemd utilisateur), avec une intégration
optionnelle à `programs.opencode`. Détails et exemple dans
[nix/README.md](../nix/README.md).

### Un `.env` local n'a aucun effet sur le binaire installé par le module

`programs.llm-proxy` fige `PROXY_HOST`, `PROXY_PORT`, `ALBERT_API_URL` et le
reste dans le script du binaire installé (`home.packages`), en dur, pas en
valeur par défaut. `dotenvy` (le chargeur de `.env` du proxy) n'écrase
jamais une variable déjà présente dans l'environnement : ces valeurs
l'emportent donc toujours sur le `.env` du dossier de lancement, y compris en
lancement manuel. Pour changer un réglage, passez par les options du module
(`extraSettings` pour celles sans option dédiée), pas par un `.env` local.
