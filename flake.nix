{
  description = "grove: keep your git checkouts in view (read only)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    { self, nixpkgs, crane }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      perSystem =
        pkgs:
        let
          inherit (pkgs) lib;
          craneLib = crane.mkLib pkgs;

          # Cargo sources plus what the tests read: the transcripts (docs/), fixtures (tests/), grove's own contracts
          # (contracts/), deny.toml.
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              (craneLib.fileset.commonCargoSources ./.)
              ./contracts
              ./docs
              ./tests
              ./deny.toml
            ];
          };

          commonArgs = {
            inherit src;
            strictDeps = true;
            # Forge reads use ureq with native-tls: OpenSSL on Linux (Security.framework on macOS).
            nativeBuildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.pkg-config ];
            buildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.openssl ];
            # Tests build throwaway git worlds and run grove against them.
            # rollout's estate signs tags and host reports with ssh-keygen.
            # The dashboard's signal test runs it in a real pty with script(1), from util-linux.
            nativeCheckInputs = [
              pkgs.git
              pkgs.openssh
            ]
            ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.util-linux ];
          };

          cargoArtifacts = craneLib.buildDepsOnly commonArgs;

          grove = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              doCheck = false; # tests run once, in checks.grove-test
              # grove's Rex module (docs/guides/rex.md), for a Rex config to require.
              postInstall = ''
                install -Dm644 ${./rex/grove.lua} $out/share/rex/grove.lua
              '';
              meta.mainProgram = "grove";
            }
          );
        in
        {
          package = grove;

          checks = {
            inherit grove;

            grove-clippy = craneLib.cargoClippy (
              commonArgs
              // {
                inherit cargoArtifacts;
                cargoExtraArgs = "--locked --features test-hooks";
                cargoClippyExtraArgs = "--all-targets -- --deny warnings";
              }
            );

            grove-fmt = craneLib.cargoFmt { inherit src; };

            # Advisories need the network, which the build sandbox does not have:
            # run `cargo deny check advisories` in `nix develop`.
            grove-deny = craneLib.cargoDeny {
              inherit src;
              cargoDenyChecks = "bans licenses sources";
            };

            # test-hooks: a pot runner's status file owned by the test's user stands in for a root-owned one, and
            # GROVE_TEST_TODAY (YYYY-MM-DD) pins today's date for the facts world's tasks.
            grove-test = craneLib.cargoTest (
              commonArgs
              // {
                inherit cargoArtifacts;
                cargoExtraArgs = "--locked --features test-hooks";
              }
            );

            # The Rex module's pure parts (rex/grove.lua), with a plain Lua 5.1 as Rex 1.0 runs it and dkjson for
            # rex.json.decode; the fixture is `grove inbox --json` in the estate (rex/test_grove.lua says how).
            rex-lua =
              pkgs.runCommand "grove-rex-lua"
                {
                  nativeBuildInputs = [ (pkgs.lua5_1.withPackages (ps: [ ps.dkjson ])) ];
                }
                ''
                  cd ${./rex}
                  lua test_grove.lua
                  touch $out
                '';

            # The CLI alone, without the dashboard's `tui` feature (ratatui, crossterm): it must build, pass clippy
            # and pass every transcript on its own.
            grove-cli-clippy = craneLib.cargoClippy (
              commonArgs
              // {
                inherit cargoArtifacts;
                cargoExtraArgs = "--locked --no-default-features --features test-hooks";
                cargoClippyExtraArgs = "--all-targets -- --deny warnings";
              }
            );
            grove-cli-test = craneLib.cargoTest (
              commonArgs
              // {
                inherit cargoArtifacts;
                cargoExtraArgs = "--locked --no-default-features --features test-hooks";
              }
            );
          };

          devShell = craneLib.devShell {
            checks = self.checks.${pkgs.stdenv.hostPlatform.system};
            packages = [ pkgs.cargo-deny ];
          };
        };
    in
    {
      packages = forAllSystems (pkgs: {
        default = (perSystem pkgs).package;
        grove = (perSystem pkgs).package;
      });
      checks = forAllSystems (pkgs: (perSystem pkgs).checks);
      devShells = forAllSystems (pkgs: {
        default = (perSystem pkgs).devShell;
      });
    };
}
