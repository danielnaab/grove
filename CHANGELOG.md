# Changelog

grove is pre-1.0: `grove/1` JSON grows by adding fields, and a minor version may add commands or config keys.

## Unreleased

G2 v1, slice 1: the inbox, read only (design: `docs/concepts/inbox.md`, grove#4).

- `grove inbox [--json]`: items from git (`git.unpushed`, `git.behind`, `git.dirty`), pot's runs
  (`run.review`; `run.stopped`, one per workspace whose newest run is a stop not granted since) and pins
  (`pin.behind`, as `grove rollout` reads them). Each item has an `id`, a `short` handle, a `rev`, its facts
  with sources, its `next` steps as argv with a class, and whether it may run here. Exit 10 when any item is
  listed, 3 when a source could not be read.
- `grove show ITEM [--json]`: one item by id or handle prefix.
- New dependency: sha2.

G2 v1, slice 2: acting on items, hiding them, and host items.

- `grove do ITEM… [--rev REV] [--show] [--execute] [--json]` runs items' steps on this host, as the person at the
  terminal, after re-deriving the inbox: `read` and `local` at once at a terminal (without one only with
  `--execute`); `push`, `sign`, `merge` and `host` only on a fresh `y` at a terminal, never without one. A stopped
  run's `pot grant` is offered as class `sign`. Another host's, manual, production and changed (`--rev`) items
  are shown and not run (exit 10); inside a pot run `grove do` refuses (exit 1). A failing step exits 1 (pot's
  125 inside a step too); several items with some failing exit 3.
- The action log, `~/.local/state/grove/actions.jsonl`: a start and an end event per step, never output.
  `grove log [--item ITEM] [--since DUR] [--json]` lists it, newest first.
- `grove snooze ITEM [DUR]`, `grove dismiss ITEM`, `grove unhide ITEM`, with `~/.local/state/grove/hidden.json`:
  hidden until a time or until the item's `rev` changes. `grove inbox --all` lists hidden items; items carry
  `hidden`, and the inbox `hidden: {snoozed, dismissed}`. Exit 10 counts visible items only.
- Host items: `host.step` (a host's config repository whose activated commit is not `HEAD`; next:
  `hosts.HOST.after` as `sh -c`, class `host`; another host's is shown, never run) and `host.report` (a report
  not verified, or older than 2 days). The inbox's `sources` gain `hosts`.
- `grove inbox ADDRESS`: only the items about the repositories an address names.
- The contract fixtures and the setup guide use neutral names.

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
