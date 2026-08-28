{ ... }:
{
  perSystem = { config, pkgs, ... }: {
    packages.default = pkgs.rustPlatform.buildRustPackage {
      pname = "llm-proxy";
      version = (builtins.fromTOML (builtins.readFile ../Cargo.toml)).package.version;

      src = ../.;

      cargoLock = {
        lockFile = ../Cargo.lock;
      };

      # reqwest with default-tls needs openssl
      nativeBuildInputs = [ pkgs.pkg-config pkgs.cacert ];
      buildInputs = [ pkgs.openssl ];

      # reqwest::Client::new() needs a CA bundle even for local mock tests
      SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";

      meta = {
        description = "OpenAI-compatible reverse proxy for Albert LLM";
        license = pkgs.lib.licenses.mit;
        mainProgram = "llm-proxy";
      };
    };

    devShells.default = pkgs.mkShell {
      inputsFrom = [ config.packages.default ];
      packages = [ pkgs.rust-analyzer pkgs.clippy pkgs.rustfmt ];
    };
  };
}
