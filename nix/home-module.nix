# flake-parts module: declare programs.llm-proxy and services.llm-proxy home-manager modules
{ self, inputs, ... }:
{
  flake.homeModules.llm-proxy = { config, options, lib, pkgs, ... }:
    let
      system = pkgs.stdenv.hostPlatform.system;
      # An option that does not exist is refused even under mkIf: without this
      # guard, importing the module breaks on a home-manager without opencode.
      aOpencode = options.programs ? opencode;
      cfg = config.programs.llm-proxy;
      svc = config.services.llm-proxy;
      ocCfg = cfg.opencode;

      # Must match the PROVIDER constant hardcoded in clients/opencode/albert-modeles.js.
      opencodeProviderName = "llm-proxy";

      wrapped = inputs.wrapper-modules.lib.wrapPackage ({ ... }: {
        inherit pkgs;
        package = self.packages.${system}.default;
        env = {
          PROXY_HOST          = cfg.host;
          PROXY_PORT          = toString cfg.port;
          ALBERT_API_URL      = cfg.albertApiUrl;
          RUST_LOG            = cfg.logLevel;
          RETRY_ENABLED       = if cfg.retryEnabled then "true" else "false";
          PASSTHROUGH_ENABLED = if cfg.passthroughEnabled then "true" else "false";
        } // cfg.extraSettings;
      });

      # Secrets are loaded by systemd from their file at service start (LoadCredential),
      # never baked into the wrapper script or the Nix store.
      secrets = lib.filter (s: s.file != null) [
        { env = "PROXY_API_KEY"; credential = "llm-proxy-api-key"; file = cfg.apiKeyFile; }
        { env = "ALBERT_API_KEY"; credential = "llm-proxy-albert-api-key"; file = cfg.albertApiKeyFile; }
        { env = "ANTHROPIC_API_KEY"; credential = "llm-proxy-anthropic-api-key"; file = cfg.anthropicApiKeyFile; }
      ];

      startScript = pkgs.writeShellScript "llm-proxy-start" ''
        ${lib.concatMapStrings (s: ''
          ${s.env}="$(cat "$CREDENTIALS_DIRECTORY/${s.credential}")"
          if [ -z "${"$" + s.env}" ]; then
            echo "llm-proxy: ${s.file} is empty, refusing to start with an empty ${s.env}" >&2
            exit 1
          fi
          export ${s.env}
        '') secrets}exec "${wrapped}/bin/llm-proxy"
      '';
    in
    {
      options = {
        programs.llm-proxy = {
          enable = lib.mkEnableOption "llm-proxy";

          host = lib.mkOption {
            type = lib.types.str;
            default = "127.0.0.1";
            description = "Address the proxy listens on.";
          };

          port = lib.mkOption {
            type = lib.types.port;
            default = 8080;
            description = "Port the proxy listens on.";
          };

          albertApiUrl = lib.mkOption {
            type = lib.types.str;
            default = "https://albert.api.etalab.gouv.fr/v1";
            description = "Albert API base URL.";
          };

          logLevel = lib.mkOption {
            type = lib.types.enum [ "trace" "debug" "info" "warn" "error" ];
            default = "info";
            description = "RUST_LOG level.";
          };

          retryEnabled = lib.mkOption {
            type = lib.types.bool;
            default = true;
            description = "Enable adaptive retry with backoff on Albert 429 errors.";
          };

          passthroughEnabled = lib.mkOption {
            type = lib.types.bool;
            default = false;
            description = "Relay requests for models matching the passthrough prefix straight to the real Anthropic API instead of translating them to Albert. Requires anthropicApiKeyFile.";
          };

          # str and not path on the three key files: a path literal
          # (./albert.key) would be copied into the store, readable by all.
          apiKeyFile = lib.mkOption {
            type = lib.types.nullOr lib.types.str;
            default = null;
            example = "/run/user/1000/secrets/llm-proxy-token";
            description = ''
              Path, as a string, to the file containing the bearer token required on the
              proxy's own API routes (checked as `Authorization: Bearer` or `x-api-key`).
              Unset: no check, anyone reaching the proxy can use it.
              Only applied to services.llm-proxy.
            '';
          };

          albertApiKeyFile = lib.mkOption {
            type = lib.types.nullOr lib.types.str;
            default = null;
            example = "/run/user/1000/secrets/albert-api-key";
            description = ''
              Path, as a string, to the file containing the Albert API key.
              Required by services.llm-proxy. Only applied to services.llm-proxy.
            '';
          };

          anthropicApiKeyFile = lib.mkOption {
            type = lib.types.nullOr lib.types.str;
            default = null;
            example = "/run/user/1000/secrets/anthropic-api-key";
            description = ''
              Path, as a string, to the file containing the Anthropic API key, required
              when passthroughEnabled is true. Only applied to services.llm-proxy.
            '';
          };

          extraSettings = lib.mkOption {
            type = lib.types.attrsOf lib.types.str;
            default = { };
            example = {
              ALBERT_TIMEOUT_SECS = "300";
              STREAM_ENABLED = "true";
              REASONING_POLICY = "defaut";
              OTLP_ENABLED = "true";
            };
            description = ''
              Extra environment variables passed verbatim to llm-proxy, for settings that
              have no dedicated option (per-tier fallback/reasoning overrides, OTLP export,
              status page, Anthropic passthrough tuning...). See the project's .env.example
              for the full list.
            '';
          };

          opencode = {
            enable = lib.mkEnableOption "automatic llm-proxy provider setup in programs.opencode";

            discoverModels = lib.mkOption {
              type = lib.types.bool;
              default = true;
              description = ''
                Install the clients/opencode/albert-modeles.js plugin, which queries
                GET /v1/models on the proxy at startup and adds the Albert models to
                OpenCode's model list, context window included.
              '';
            };

            models = lib.mkOption {
              type = lib.types.attrsOf lib.types.anything;
              default = { };
              example = {
                openweight-large = {
                  name = "openweight-large";
                  limit = { context = 131072; output = 32768; };
                };
              };
              description = ''
                Models declared by hand under the llm-proxy provider, merged with the
                ones discovered by the albert-modeles.js plugin (declared fields win).
                Use this to set reasoning capabilities, which the plugin cannot discover.
              '';
            };

            defaultModel = lib.mkOption {
              type = lib.types.nullOr lib.types.str;
              default = null;
              example = "openweight-large";
              description = "Albert model set as OpenCode's default model, e.g. openweight-large.";
            };
          };
        };

        services.llm-proxy.enable = lib.mkEnableOption "llm-proxy systemd user service";
      };

      config = lib.mkMerge [
        (lib.mkIf cfg.enable {
          home.packages = [ wrapped ];
        })
        (lib.mkIf svc.enable {
          assertions = [
            {
              assertion = cfg.enable;
              message = "services.llm-proxy.enable requires programs.llm-proxy.enable = true";
            }
            {
              assertion = pkgs.stdenv.hostPlatform.isLinux;
              message = "services.llm-proxy.enable requires a Linux system (it declares a systemd user service)";
            }
            {
              assertion = cfg.albertApiKeyFile != null;
              message = "services.llm-proxy.enable requires programs.llm-proxy.albertApiKeyFile to be set";
            }
            {
              assertion = !cfg.passthroughEnabled || cfg.anthropicApiKeyFile != null;
              message = "programs.llm-proxy.passthroughEnabled requires programs.llm-proxy.anthropicApiKeyFile to be set";
            }
          ];

          systemd.user.services.llm-proxy = {
            Unit = {
              Description = "LLM proxy for Albert API";
              After = [ "network.target" ];
              # Avoids the cycle drkonqi 6.8.2 (KDE) closes through basic.target.
              # https://bugs.kde.org/show_bug.cgi?id=528003
              DefaultDependencies = false;
              Conflicts = [ "shutdown.target" ];
              Before = [ "shutdown.target" ];
              # Without a window wider than RestartSec, the burst is never
              # reached: a misconfigured proxy would restart every 5 s forever.
              StartLimitIntervalSec = "60s";
              StartLimitBurst = 5;
            };
            Service = {
              ExecStart = "${startScript}";
              LoadCredential = map (s: "${s.credential}:${s.file}") secrets;
              Restart = "on-failure";
              RestartSec = "5s";
            };
            Install = {
              WantedBy = [ "default.target" ];
            };
          };
        })
        (lib.mkIf ocCfg.enable ({
          assertions = [
            {
              assertion = cfg.enable;
              message = "programs.llm-proxy.opencode.enable requires programs.llm-proxy.enable = true";
            }
            {
              assertion = aOpencode;
              message = "programs.llm-proxy.opencode.enable requires a home-manager providing programs.opencode.";
            }
          ];

        } // lib.optionalAttrs aOpencode {
          programs.opencode.settings = lib.mkMerge [
            {
              provider.${opencodeProviderName} = lib.mkDefault (
                {
                  npm = "@ai-sdk/openai-compatible";
                  name = opencodeProviderName;
                  options = {
                    baseURL = "http://${cfg.host}:${toString cfg.port}/v1";
                    # OpenCode reads the file itself at startup: only the path
                    # ends up in the store, never the token.
                    apiKey = if cfg.apiKeyFile != null then "{file:${cfg.apiKeyFile}}" else "";
                  };
                }
                // lib.optionalAttrs (ocCfg.models != { }) { models = ocCfg.models; }
              );
            }
            (lib.mkIf (ocCfg.defaultModel != null) {
              model = lib.mkDefault "${opencodeProviderName}/${ocCfg.defaultModel}";
            })
            (lib.mkIf ocCfg.discoverModels {
              plugin = [ ../clients/opencode/albert-modeles.js ];
            })
          ];
        }))
      ];
    };
}
