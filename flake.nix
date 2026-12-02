{
  description = "Yex Programming Language";
  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs?ref=nixos-unstable";
  };
  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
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
          pkgs.rustc
          pkgs.cargo
					pkgs.rustfmt
          pkgs.clippy
					pkgs.rust-analyzer
          pkgs.gcc
          pkgs.pkg-config
        ];
      };
    };
}
