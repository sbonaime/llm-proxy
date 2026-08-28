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
          PROXY_HOST     = cfg.host;
          PROXY_PORT     = toString cfg.port;
          ALBERT_API_URL = cfg.albertApiUrl;
          RUST_LOG       = cfg.logLevel;
          RETRY_ENABLED  = if cfg.retryEnabled then "true" else "false";
        };
      });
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
            default = false;
            description = "Enable adaptive retry with backoff on Albert 429 errors.";
          };
        };

        services.llm-proxy.enable = lib.mkEnableOption "llm-proxy systemd user service";
      };

      config = lib.mkMerge [
        (lib.mkIf cfg.enable {
          home.packages = [ wrapped ];
        })
        (lib.mkIf svc.enable {
          assertions = [{
            assertion = cfg.enable;
            message = "services.llm-proxy.enable requires programs.llm-proxy.enable = true";
          }];

          systemd.user.services.llm-proxy = {
            Unit = {
              Description = "LLM proxy for Albert API";
              After = [ "network.target" ];
            };
            Service = {
              ExecStart = "${wrapped}/bin/llm-proxy";
              EnvironmentFile = [ config.sops.templates."llm-proxy.env".path ];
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
