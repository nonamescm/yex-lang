{
  description = "Yex Programming Language";
  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs?ref=nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
  };
  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      system = "x86_64-linux";
      overlays = [ (import rust-overlay) ];
      pkgs = import nixpkgs { inherit system overlays; };
    in
    {
      packages.${system}.default =
        with import nixpkgs { system = system; };
        stdenv.mkDerivation {
          name = "yex";
          src = self;
          nativeBuildInputs = [
            pkgs.rust
            pkgs.gcc
            pkgs.pkg-config
          ];
          buildPhase = ''
            runHook preBuild
            cargo build --release
            runHook postBuild
          '';
          installPhase = ''
            runHook preInstall
            mkdir -p $out/bin
            cp target/release/yex $out/bin/
            runHook postInstall
          '';
        };
      devShells.${system}.default = pkgs.mkShell {
        buildInputs = [
          pkgs.rust-bin.nightly.latest.default
          pkgs.cargo
          pkgs.cargo-valgrind
          pkgs.rustfmt
          pkgs.clippy
          pkgs.rust-analyzer
          pkgs.gcc
          pkgs.pkg-config
          pkgs.perf
          pkgs.heaptrack
        ];
      };
    };
}
