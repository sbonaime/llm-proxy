# Module Nix / home-manager

Ce dossier découpe le flake en modules flake-parts, un par fichier :

- [`systems.nix`](systems.nix) : systèmes couverts par le flake.
- [`package.nix`](package.nix) : `packages.default` (paquet Rust) et
  `devShells.default`.
- [`home-module.nix`](home-module.nix) : `flake.homeModules.llm-proxy`, le
  module home-manager documenté ci-dessous.

Le module veut un nixpkgs récent : sur 25.05, `wrapper-modules` échoue sur
`pkgs.lndir`, qui n'y est pas encore au premier niveau. Vérifié le 2026-09-02.

## Utilisation

```nix
{
  inputs.llm-proxy.url = "git+https://codeberg.org/jbousquie/llm-proxy.git";

  outputs = { home-manager, llm-proxy, ... }: {
    homeConfigurations.moi = home-manager.lib.homeManagerConfiguration {
      modules = [
        llm-proxy.homeModules.llm-proxy
        {
          programs.llm-proxy = {
            enable = true;
            albertApiKeyFile = "/run/secrets/albert_api_key";
          };
          services.llm-proxy.enable = true;
        }
      ];
    };
  };
}
```

## `programs.llm-proxy`

Installe le paquet `llm-proxy` (`home.packages`), configuré par les
variables d'environnement listées dans [`.env.example`](../.env.example) et
récapitulées dans [`docs/documentation.pdf`](../docs/documentation.pdf)
(table 1).

| Option               | Variable              | Défaut                                 |
|----------------------|-----------------------|----------------------------------------|
| `host`               | `PROXY_HOST`          | `127.0.0.1`                            |
| `port`               | `PROXY_PORT`          | `8080`                                 |
| `albertApiUrl`       | `ALBERT_API_URL`      | `https://albert.api.etalab.gouv.fr/v1` |
| `logLevel`           | `RUST_LOG`            | `info`                                 |
| `retryEnabled`       | `RETRY_ENABLED`       | `true`                                 |
| `passthroughEnabled` | `PASSTHROUGH_ENABLED` | `false`                                |

`enable` seul installe le binaire pour un lancement manuel, sans clé Albert
fournie par le module : il faut l'exporter soi-même avant de lancer
`llm-proxy` (voir `services.llm-proxy` ci-dessous pour un service géré avec
la clé injectée automatiquement).

### `extraSettings`

Attrset `nom de variable → valeur`, fusionné tel quel dans l'environnement du
paquet, pour tout ce qui n'a pas d'option dédiée : `ALBERT_TIMEOUT_SECS`,
`STREAM_ENABLED`, `REASONING_POLICY`, les variables par palier
(`ALBERT_FALLBACK_HAIKU`, `REASONING_SONNET`...), `OTLP_ENABLED`/
`OTLP_ENDPOINT`, `STATUS_ENABLED`, `PROXY_NOM`, etc. Liste complète dans
[`.env.example`](../.env.example) à la racine du dépôt.

```nix
programs.llm-proxy.extraSettings = {
  STATUS_ENABLED = "true";
  STREAM_ENABLED = "true";
};
```

### `opencode`

Câble llm-proxy comme provider dans `programs.opencode.settings` (module
home-manager officiel).

| Option                    | Rôle                                                                                   | Défaut  |
|---------------------------|----------------------------------------------------------------------------------------|---------|
| `opencode.enable`         | active l'intégration                                                                   | `false` |
| `opencode.discoverModels` | installe `clients/opencode/albert-modeles.js`                                          | `true`  |
| `opencode.models`         | modèles déclarés à la main, fusionnés avec la découverte (les champs déclarés gagnent) | `{ }`   |
| `opencode.defaultModel`   | modèle Albert par défaut d'OpenCode, ex. `openweight-large`                            | `null`  |

Le nom du provider est fixé à `llm-proxy` : c'est la constante `PROVIDER`
codée en dur dans `albert-modeles.js`, pas une option. L'adresse que le
greffon essaie à son chargement l'est aussi (`URL_HABITUELLE`, port 8080) :
avec un autre `port`, le premier `opencode models` d'une instance neuve ne
montre que les modèles de `opencode.models`.

`opencode.enable` écrit le provider, éventuellement le plugin de découverte
et le modèle par défaut dans `programs.opencode.settings`. Il n'active pas
OpenCode lui-même : il faut par ailleurs mettre
`programs.opencode.enable = true`, option de son propre module, hors du
périmètre de celui-ci.

Avec `apiKeyFile`, le provider reçoit `apiKey = "{file:<chemin>}"` : OpenCode
lit le fichier à son lancement, seul le chemin passe par le store. Le plugin
de découverte présente le même jeton.

```nix
programs.opencode.enable = true;
programs.llm-proxy = {
  enable = true;
  albertApiKeyFile = "/run/secrets/albert_api_key";
  opencode = {
    enable = true;
    defaultModel = "openweight-large";
  };
};
```

## `services.llm-proxy`

Service systemd utilisateur (`systemd.user.services.llm-proxy`), démarré avec
la session et redémarré automatiquement. Requiert `programs.llm-proxy.enable
= true` (assertion).

Après cinq échecs en une minute, il reste en `failed` : une clé vide ne se
répare pas en redémarrant. Le relancer demande alors `systemctl --user
reset-failed llm-proxy` ou la prochaine session.

Le service a besoin de la clé Albert pour démarrer et éventuellement d'un
jeton pour ses propres routes ou d'une clé Anthropic (passthrough) : c'est
l'objet des options `*File` ci-dessous.

### Secrets (`*File`)

`apiKeyFile`, `albertApiKeyFile` et `anthropicApiKeyFile` prennent un chemin
vers un fichier contenant la valeur brute du secret (typiquement
`config.sops.secrets.<nom>.path`), jamais la valeur elle-même : une valeur
directe finirait en clair et lisible par tous dans le store Nix.

Le chemin est une chaîne, pas un littéral Nix : `"/run/secrets/albert_api_key"`
et non `./albert.key`, qui copierait le fichier dans le store. Le type `str`
rejette le second.

Le fichier doit être lisible par l'utilisateur du service. Un secret sops-nix
système est `root:root` en `0400` par défaut : sans `owner`, `LoadCredential`
échoue et le service ne démarre pas.

Le service systemd utilisateur de `services.llm-proxy` charge chaque fichier
avec `LoadCredential` au démarrage et exporte la variable correspondante
(`PROXY_API_KEY`, `ALBERT_API_KEY`, `ANTHROPIC_API_KEY`) juste avant
d'exécuter le binaire. La valeur ne transite donc jamais par le store Nix ni
par un fichier persistant. `apiKeyFile` sert aussi au provider OpenCode, qui
lit le fichier lui-même.

`albertApiKeyFile` est requis dès que `services.llm-proxy.enable = true`
(assertion). `anthropicApiKeyFile` est requis dès que `passthroughEnabled =
true`.
