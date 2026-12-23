{
  description = "Yomeru development shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];

      # dx and wasm-bindgen only work with the exact library version the
      # workspace uses, so both are checked against Cargo.lock.
      lock = lib.importTOML ./Cargo.lock;
      lockedVersion = name: (lib.findFirst (p: p.name == name) null lock.package).version;
    in
    {
      # Everything but the Android build, which needs the SDK + NDK
      # (see app/android/podman-build.sh).
      devShells = lib.genAttrs systems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};

          bindgenVersion = lockedVersion "wasm-bindgen";
          bindgenAttr = "wasm-bindgen-cli_" + lib.replaceStrings [ "." ] [ "_" ] bindgenVersion;
          wasm-bindgen-cli =
            pkgs.${bindgenAttr}
              or (throw "nixpkgs has no wasm-bindgen-cli ${bindgenVersion} (Cargo.lock): run `nix flake update`");

          dioxusVersion = lockedVersion "dioxus";
          dioxus-cli =
            if pkgs.dioxus-cli.version == dioxusVersion then
              pkgs.dioxus-cli
            else
              throw "nixpkgs has dioxus-cli ${pkgs.dioxus-cli.version}, Cargo.lock has dioxus ${dioxusVersion}";
        in
        {
          default = pkgs.mkShell {
            packages = [
              # nixpkgs' rustc ships the wasm32-unknown-unknown target.
              pkgs.cargo
              pkgs.rustc
              pkgs.clippy
              pkgs.rustfmt
              pkgs.rust-analyzer
              pkgs.lld
              pkgs.pkg-config
              pkgs.openssl

              # Web app and extension
              dioxus-cli
              wasm-bindgen-cli
              pkgs.wasm-pack
              pkgs.binaryen
              pkgs.nodejs

              # cargo xtask grammar-audio
              pkgs.ffmpeg
            ];

            env.RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          };
        }
      );
    };
}
