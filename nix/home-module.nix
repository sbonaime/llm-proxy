# flake-parts module: declare programs.llm-proxy and services.llm-proxy home-manager modules
{ self, inputs, ... }:
{
  flake.homeModules.llm-proxy = { config, lib, pkgs, system, ... }:
    let
      cfg = config.programs.llm-proxy;
      svc = config.services.llm-proxy;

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
          export ${s.env}="$(cat "$CREDENTIALS_DIRECTORY/${s.credential}")"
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

          apiKeyFile = lib.mkOption {
            type = lib.types.nullOr lib.types.path;
            default = null;
            description = ''
              File containing the bearer token required on the proxy's own API routes
              (checked as `Authorization: Bearer` or `x-api-key`).
              Unset: no check, anyone reaching the proxy can use it.
              Only applied to services.llm-proxy.
            '';
          };

          albertApiKeyFile = lib.mkOption {
            type = lib.types.nullOr lib.types.path;
            default = null;
            description = ''
              File containing the Albert API key. Required by services.llm-proxy.
              Only applied to services.llm-proxy.
            '';
          };

          anthropicApiKeyFile = lib.mkOption {
            type = lib.types.nullOr lib.types.path;
            default = null;
            description = ''
              File containing the Anthropic API key, required when passthroughEnabled is true.
              Only applied to services.llm-proxy.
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
      ];
    };
}
