{
  description = "llm-proxy — OpenAI-compatible HTTP proxy for Albert";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-parts.url = "github:hercules-ci/flake-parts";
    import-tree.url = "github:vic/import-tree";
    wrapper-modules.url = "github:BirdeeHub/nix-wrapper-modules";
    # Sinon le lock embarque un second nixpkgs complet, retéléchargé à chaque
    # évaluation sans cache.
    wrapper-modules.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; }
      (inputs.import-tree ./nix);
}
