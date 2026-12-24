# grove: agent instructions

grove keeps a person's git checkouts in view. It reads facts read-only, and acts only by running an item's
printed `next` as the person at the terminal, on their key press (`grove do`). It is the first Rust code of a
tool family (grove, pot, tuteur). The conventions below are the family's shared dev kit. Follow them here, and copy
them when you start the next tool.

Orientation: [README.md](README.md). Design: [docs/concepts/](docs/concepts/). CLI behavior is specified by the
transcripts in [docs/reference/cli/](docs/reference/cli/), which are also the tests.

## Hard rules

- **Reads never change a repository; only `grove do` acts.** No command but `grove do` (and the TUI's run key,
  which calls it) may change HEAD, a branch, the index or the working tree of any repository, or write outside
  grove's state directory. `grove sync` runs `git fetch` and nothing else. grove's own code never merges, pulls,
  checks out, resets, stashes, commits or pushes, not even "to help"; `grove do` runs a producer's printed `next`
  argv, exactly as shown, with the class the producer assigned.
- **Reads must not write either.** Run `git status` and friends with `git --no-optional-locks`, because plain
  `git status` refreshes the index and takes `index.lock`. Run fetch with `GIT_TERMINAL_PROMPT=0` and
  `-c gc.auto=0 -c maintenance.auto=false`.
- **A person starts every action.** `grove do` shows host, class, argv and cwd first. `read` and `local` run on
  one key, or without a tty only with `--execute`. `push`, `sign`, `merge` and `host` need a fresh `y`, read from
  `/dev/tty`, one per invocation (several marked merges or lands may share one), and never run without one, nor
  while an agent marker (`CLAUDECODE`, `CODEX_SANDBOX`, `POT`, `POT_POLICY`) is set (exit 10). The marker check is
  a guard, not a boundary ([reserved steps](docs/concepts/reserved-steps.md)). An ask's steps are at least `push`,
  whatever the ask declares. A signing step signs only the bytes it showed.
  Cross-host items are shown, never run. Every step is appended to `actions.jsonl` (who, when, host, argv,
  exit); no output is kept.
- **Production repositories are observed only.** A repository listed in `hosts.<this host>.production` is never
  fetched, and `grove do` never runs a step that changes it.
- **No stored secrets; forge reads only, by a credential command.** grove holds no keys, tokens or push rights,
  and writes none to `grove.toml`, its state, its cache or its log. The one credential grove handles is a forge
  read credential: for each refresh it runs the argv in `[forges.NAME] credential` (such as `["gh", "auth",
  "token"]`), keeps the first line of its output in memory, sends it only in the `Authorization` header to that
  forge's API over HTTPS, and never prints, logs or caches it. Without a credential, forge facts are `unknown`
  and everything else works. The forge client sends `GET` requests and nothing else; forge writes exist only as
  `next` commands of their owners' tools (`fj`, `gh`, `asst land --plan`). Signing uses the person's key through
  `ssh-keygen -f PATH`; grove never reads a key. `grove config check` rejects values that look like secrets and
  never prints the value it rejected. Do not add any other feature that needs a credential.
- **grove runs on the host, never inside a pot run.** When `POT_POLICY` is set, `grove do` refuses (exit 1), and
  grove runs no credential command and reads no forge cache (forge facts are `unknown`, exit 0).
- **Config comes from the committed tree**: `git -C ~/.workstation show HEAD:grove/grove.toml`, never the working
  tree. `grove config check --file PATH` is the only way to read a file that is not committed, and it says so.
- **Tests never touch the real `~/src` or `~/.workstation`.** Every test builds a throwaway world with
  [`tests/fixtures/world.sh`](tests/fixtures/world.sh) and points `HOME` at it. Forge tests use the fake forge
  server on `127.0.0.1` (`tests/support/fake_forge.rs`); no test reaches a real forge.
- **No `unsafe`** (`unsafe_code = "forbid"` in `Cargo.toml`). **No async runtime.** Use `std::thread::scope` to
  run git calls in parallel.
- Exit code **125 belongs to pot**. Never return it.

## Family CLI conventions

1. **Human output is the default and is designed as UX.** Aligned columns, `~` for the home directory, a summary
   line, and nothing a person has to decode. No color unless stdout is a terminal and `NO_COLOR` is unset.
2. **`--json` on every command**, including errors. Every JSON document starts with `"schema": "grove/1"` (the
   tool name and a major version) and `"command"`. Adding a field is compatible. Renaming or removing one needs
   `grove/2`.
3. **Every fact carries `source` and `observed_at`.** A fact grove could not read is `unknown`, with a reason and
   an age. It is still a result, not an error.
4. **Errors say what failed and the exact command that helps**:

   ```text
   grove: <what failed, naming the thing>
     fix: <a command that fixes it>      (when one exists)
     try: <a command that shows more>    (otherwise)
   ```

5. **Stable exit codes**:

   | code | meaning |
   |------|---------|
   | 0    | ok |
   | 1    | error: nothing useful was produced (including bad usage; clap's 2 is mapped to 1) |
   | 3    | partial: the output is valid, but some sources were unreadable or some remotes failed |
   | 10   | needs you: a person has to decide (`grove inbox` with visible items; `grove do` without a tty, declined, cross-host, manual or production) |
   | 11   | for agents: no person has to decide, and an agent has work (`grove inbox` with visible agents items and no needs-you item) |
   | 125  | pot's. Never used. |

6. Addresses are a short name, `owner/name`, a path, `.`, or `@group`. There is no query language.

## Dev kit

- `nix develop` gives cargo, rustc, clippy, rustfmt and cargo-deny. `nix flake check` is the gate: it runs the
  build, `cargo clippy -- --deny warnings` (pedantic), `cargo fmt --check`, `cargo deny check bans licenses
  sources`, and `cargo test`.
- Advisories need the network: run `cargo deny check advisories` in the dev shell.
- Keep dependencies few. Before adding a crate, check whether std or an existing dependency covers it, and say why
  in the commit message. Current runtime dependencies: clap, serde, serde_json, toml, glob, sha2 (SHA-256 for item
  ids, revs and signed-file digests; std has none) and ureq (blocking HTTP for forge reads, `native-tls-no-default`:
  no async runtime, and no license outside `deny.toml`'s list; OpenSSL on Linux through the Nix build), rustix
  (`flock` and killing a tool's process group without `unsafe`) and signal-hook (kill those groups on SIGINT, SIGTERM
  and SIGHUP; both already in the tree through crossterm). G2 adds
  ratatui and crossterm behind the default `tui` feature, in the commit that first needs them.
- Version: see `Cargo.toml`. Stay pre-1.0 until the `grove/1` output and the contracts grove reads are stable.

## Tests: behavior first

- **Transcripts** are Markdown files under `docs/reference/cli/`. Each `console` block is run by
  [trycmd](https://docs.rs/trycmd): `$ command`, an optional `? <exit code>`, then the expected stdout and stderr.
  `[..]` matches the rest of a line and `...` matches any number of lines. `[HOME]` is the fixture home. They are
  the reference docs, so write them for a reader first.
- Update expected output on purpose with `TRYCMD=overwrite cargo test`, then review the diff like code.
- **Integration tests** (`tests/*.rs`) cover what a transcript cannot show: `.` and path addressing from inside a
  checkout, worktrees outside the scan globs, ambiguous names, concurrency, and the guarantee that no repository's
  HEAD, index or working tree changes (hash them before and after).
- Test behavior through the binary. Do not test private functions unless the logic is hard to reach from the CLI
  (for example, secret patterns and forge URL parsing).
- Write the test first and watch it fail.

## Contracts grove reads

- `runs/1` from `pot runs --json` and `doctor/1` from `pot doctor --json` (pot 0.7.0); `status/1` from `tuteur
  status --json` (graft's, when tuteur is not on `PATH`: tuteur 0.1.x reads graft's layout, so grove picks the
  tool by `PATH`, not per checkout) and `release/1` from `tuteur release verify --json` (tuteur 0.3.1);
  `landing-plan/1` plans with their `.sig` and `.outcome.json` from the landing records, and `asst land --plan
  FILE --dry-run --json` as their preflight (asst's); forge facts from grove's own read-only adapters
  (`grove forge --json`); `pot-runner-status/1` from the pot runner's published status file (homelab's;
  `[hosts.HOST.runners.NAME] status`). Their JSON Schemas and golden fixtures live in their owners' repositories. grove
  treats them as data: it parses them leniently, ignores unknown fields, and turns a missing or unreadable
  source into `unknown` facts.
- Repository facts: committed `*.facts.json` documents read at a repository's `HEAD`
  ([repository facts](docs/concepts/repository-facts.md)), and git notes on `HEAD^{tree}` in `refs/notes/facts/*`
  ([step 2](docs/concepts/commit-facts.md)), behind `FactStore` in `src/sources/facts.rs`. The contracts grove has
  producers for are notebook-kit's `tasks/1` (`task.review`) and pot's `exports/1` and `check/1` (`check.failed`,
  `check.unrun`; `check/1` read from git notes, `src/sources/facts/notes.rs`); a document or note of another contract
  is listed, not read into items. A document or note supplies values, never a command.
- `grove-ask/1` is grove's own, the first contract grove produces: the asks agents file with `grove ask add`
  (`contracts/grove-ask-1.schema.json`).
- The release-flow conventions (a `CHANGELOG.md` section per tag, signed `vX.Y.Z` tags, pot's `release.json`)
  are called "release conventions" in grove, not `release/1`, which is tuteur's `release verify` contract.
- The readers live in `src/sources/` behind one boundary (`Sources`). Nothing else in grove knows the contracts'
  shapes. Tests drive them with the golden fixtures through stub `pot`, `tuteur` and `graft` scripts on `PATH`.
- The schemas and golden fixtures are copied into [tests/contracts/](tests/contracts/), with the commit each
  came from noted there. Copy them again when a contract changes.

## Docs

The docs follow knowledge-base-kit conventions. `README.md` is for orientation. `docs/concepts/` explains why,
`docs/guides/` explains how, and `docs/reference/` is exact. Every page starts with frontmatter that has a
`status` (`draft`, `current` or `superseded`) and a `sources` list. Claims about decisions cite where they were
made.

## Working here

- Commit in small steps that each build and pass.
- Pushes and merges go through the grove process ([reserved steps](docs/concepts/reserved-steps.md); Daniel,
  2026-12-10). Push only your own `agent/*` branch, and open a pull request; never push to `main`. Whose merge it
  is follows the note's rule (§1.1: branch protection and authority paths). Merge it yourself only when that rule
  says it is an agent's, after CI is green. Otherwise it is Daniel's: it reaches him as a grove item, which he
  confirms with `y`. Never merge a change to an authority path (`AGENTS.md`, `CLAUDE.md`, `.claude/`, `.pi/`).
- Never make or push a release tag. A release goes out through a landing plan that Daniel signs through grove
  (`plan.sign`, `plan.land`).
- If pot denies something (a package, a path, a host), stop and report `pot why <item>`. Do not work around it.
