# Changelog

grove is pre-1.0: `grove/1` JSON grows by adding fields, and a minor version may add commands or config keys.

## 0.3.0

grove reads two new contracts: tuteur's `release/1` and pot's `doctor/1`.

- `grove rollout` checks each provider's latest release with `tuteur release verify -C PROVIDER --json TAG`
  (tuteur 0.3.1): a `release:` line under the provider gives tuteur's result, and the reason for each of the
  signature, the release branch and the mirrors that did not pass. JSON: `providers[].release`, a fact, and
  `sources.release`. With no tuteur, graft only, or a tuteur older than 0.3.1, the releases are unknown, said once
  (`? releases: …`), and the exit code is unchanged.
- `grove here --report` carries the host's pot, from `pot doctor --json` (pot 0.7.0): its version, root, whether
  it is on (`active`), whether `pot doctor` marks nothing (`ok`), the backend `pot CMD` runs under, and each
  backend's `works` and `selected`. No pot, or one older than 0.7.0, gives `pot.unknown` and the report is still
  made. Reports from grove 0.2.0 (no `pot`) still read.
- `grove rollout` shows each host's pot (`host mac: pot 0.7.0, on, runs under bubblewrap, as of 2h ago`), and
  `hosts[].pot` in JSON.
- The fixtures of both contracts are copied into `tests/contracts/`; the readers are tested against them.

## 0.2.0

G1: the convergence view and host reports.

- `grove rollout [PROVIDER]`: each provider's latest signed release (`vMAJOR.MINOR.PATCH` with a signature, from
  local tags) against every pin of it: tuteur patterns and tuteur itself (`status/1`), flake inputs
  (`flake.lock` at `HEAD`), and hosts. Each pin is `current`, `behind` (with the next command and where it runs)
  or `off release`.
- `grove here [--report]`: what this host owes (pull, bump, switch) for the config repositories in
  `hosts.HOST.after`, from the commit in `~/.config/grove/activated/REPO`. `--report` prints the host's report.
- Reports from other hosts are read from `~/.local/state/grove/hosts/HOST.json`, verified with
  `ssh-keygen -Y verify` against `grove/allowed_signers` in `~/.workstation` at `HEAD`; one that fails is unknown.
- grove.toml: `hosts.HOST.after.ADDRESS = "COMMAND"` and `aliases.ADDRESS = [URL, ...]`. A grove.toml that uses
  them is rejected by 0.1.0 (unknown keys), so upgrade grove before committing them.

## 0.1.0

G0: `ls`, `status`, `sync`, `open`, `config check`; pins from `tuteur status --json`, runs from `pot runs --json`.
