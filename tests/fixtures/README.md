---
status: current
sources:
  - tests/fixtures/world.sh (the world itself; run it and look)
---

# The fixture world

Every transcript and integration test runs grove against a throwaway world built by
[`world.sh`](world.sh), never against a real home directory. It is built fresh for each test run with
fixed authors and dates, so commit IDs never change (the config commit is `448ebef`).

| checkout | state grove should report |
|---|---|
| `~/src/alpha` | `main`, clean, even with `origin/main`. Its remote has one more commit, which `grove sync` brings in (then `↓1`). Tag `@tools`. |
| `~/src/beta` | `main`, dirty (1 modified, 1 untracked), `↑2`. Tag `@tools`. |
| `~/src/delta` | `main`, clean, local only (no remotes). |
| `~/src/epsilon` | `main`, clean, has `origin` but no upstream and was never fetched. Its remote does not exist, so `grove sync` fails for it (exit 3). |
| `~/src/gamma` | `main`, clean, `↓1`. Tag `@infra`. **Production on host `testhost`**: observed only, never fetched. |
| `~/src/worktrees/gamma/feature` | gamma's worktree, branch `feature`, clean, no upstream. It is merged under gamma, which puts gamma in `@unpushed`. |
| `~/src/notes` | not a checkout: skipped silently. |
| `~/src/scratch` | a checkout matched by `ignore`: not shown. |
| `~/.workstation` | `grove/grove.toml` committed at `448ebef`, plus an uncommitted edit grove must not read. |

## The estate

`world.sh DIR estate` adds what `grove rollout` and `grove here` read (`rollout.md`, `here.md`):

| | |
|---|---|
| `~/src/kit` | provider: signed tags `v1.0.0`, `v1.1.0`; `v1.2.0` is unsigned, so not a release: one unreleased commit (`release.unreleased`), no `CHANGELOG.md` |
| `~/src/tool` | provider: signed tags `v0.1.0`, `v0.2.0` |
| `~/src/app` | pins kit `v1.0.0` (status/1): behind |
| `~/src/site` | pins kit `v1.1.0` through a mirror URL that `aliases.kit` names, and a pattern from a repository grove has no checkout of |
| `~/.workstation` | scanned; `flake.lock` pins tool `v0.1.0`, then `v0.2.0` at `HEAD`; `hosts.testhost.after` and `hosts.mac.after` name it; `[release]` sets `prepare` and `plans`; `grove/allowed_signers` holds mac's key |
| `~/.config/grove/activated/.workstation` | testhost activated the older commit, so it owes a switch |
| `~/.local/state/grove/hosts/` | `mac.json`, signed by mac's key (mac activated the older commit, so it owes a switch; its report carries its pot, with one row pot doctor marks), and `old-mac.json`, unsigned (grove 0.2.0's shape, no pot) |
| `stubs/tuteur` | prints `stubs/status/NAME.json` for `tuteur status -C .../NAME --json`, and `stubs/release/NAME.json` (release/1) for `tuteur release verify -C .../NAME --json TAG`: kit's `v1.1.0` passes, tool's `v0.2.0` is unknown |
| `stubs/pot` | prints doctor/1's `on.json` (`tests/contracts/doctor-1/`) for `pot doctor --json`, and `stubs/runs.json` (runs/1) for `pot runs --json`; it parses its arguments as pot does (a flag before or after the subcommand; anything else exits 2) |
| `~/records/landing/2026-11/` | landing plans (`release.plans`), committed: `2026-11-30-tool-0.3.0` unsigned (`plan.sign`); `2026-11-29-site-1.0.1` signed, its outcome stopped at the tag (`plan.land`); `2026-11-20-app` signed and landed (no item); `2026-11-01-alpha` expired, never signed (`plan.land`, manual); `index.md` is not a plan |
| `~/keys/person`, `~/.gitconfig` | a throwaway key made on each run, which signs the signed plans; `~/.gitconfig` names `~/keys/person.pub` as `user.signingkey` (`gpg.format = ssh`). The tests point `GIT_CONFIG_GLOBAL` at it |
| `stubs/runs.json` | pot's runs on testhost: `a1b2` in review in beta (2 commits, 1 unsigned); stops `c3d4` and then `e5f6` in alpha (one item: the newer supersedes the older); `0a0b` stopped in gamma but granted since; `1c1d` stopped in kit, then `2e2f` exited there; `3a3b` running in tool |

## Runners

`world.sh DIR runner` adds, to the plain world, what `runner.md` and `tests/runner.rs` read: pot runners' published
status (`pot-runner-status/1`).

| | |
|---|---|
| `~/src/meetings` | a checkout of `https://git.example.org/daniel/meetings`; the runners' jobs check it out as `http://10.0.0.5:9001/daniel/meetings` |
| `runner/pot-runner.json` | `tests/contracts/pot-runner-status-1/stopped.json` on testhost, observed now: a grant stop (`runner.stopped`, sign) |
| `runner/granted.json` | `granted-since.json` on testhost: granted since, no item |
| `runner/remote.json` | `stopped.json` on platform-vm: shown, never run here |
| `runner/oddname.json` | `stopped.json` on testhost, naming the repository `Meetings`: the step is manual |
| owner | the files are the test's user's, not root's: grove trusts them only when built with the `test-hooks` feature, which reads `GROVE_TEST_RUNNER_OWNER` (`World::env` sets it to the test's uid) |
| `~/.workstation` | a second commit of grove.toml adds `[hosts.testhost.runners.*]` for those four, one for `otherhost` (not read here), and `[forges.home]` with `hosts = ["10.0.0.5:9001"]` and no credential |

Keys are made with `ssh-keygen` on each run, so the estate's `~/.workstation` commit IDs change between runs.
`inbox.md` and `show.md` run in the estate too. `World::estate()` puts the tuteur and pot stubs and `ssh-keygen` on grove's `PATH`.

Remotes are bare repositories under `remotes/`. Checkouts name them by forge URL
(`https://git.example.org/daniel/NAME.git`), and a repo-local `url.<remotes>/.insteadOf` maps that URL to the
bare repository. So `grove open` sees a forge URL, and `grove sync` fetches offline.

## Facts

`world.sh DIR facts` adds repositories that commit `*.facts.json` documents ([repository
facts](../../docs/concepts/repository-facts.md)), for `facts.md`, `tasks.md`, `tests/facts.rs` and `tests/tasks.rs`. Their
dates are read against a pinned today, 2027-01-05 (`GROVE_TEST_TODAY`, read only with the `test-hooks` feature), so
the transcripts do not age.

| repository | facts at `HEAD` |
|---|---|
| `notebook` | a clone of `daniel/notebook`. `notebook/tasks/tasks.facts.json` (`tasks/1`): `orchestrator-sampling` (review today), `publish-guide` (due 2027-01-02, overdue 3 d), `write-notes` (due today), `try-search` (review 2027-01-20, not yet), `pick-host/README.md` (completed), and their task files; `build/info.facts.json` (`build-info/1`, a contract grove does not know). Its working tree edits the tasks document without committing, and its worktree `~/src/worktrees/notebook/draft` commits another one: neither is read |
| `broken` | local only: `bad.facts.json` (not JSON), `big.facts.json` (over 1 MiB), `notebook/schema.facts.json` (`tasks/1` without its tasks): each unknown, so the read is partial |
| `stray` | a clone of `daniel/stray`: a valid `tasks/1` whose surfaced tasks name `../../.ssh/id_ed25519` and a file that is not there: items without a step |
| `plain` | local only, no facts files |

## Checks

`world.sh DIR checks` adds repositories with gate results as git notes on trees (`check/1` in
`refs/notes/facts/check-1`, written with plain `git notes add`) and committed `exports.facts.json` documents (`exports/1`),
for `checks.md` and `tests/checks.rs` ([commit facts](../../docs/concepts/commit-facts.md)). Nothing depends on pot.

| repository | facts |
|---|---|
| `gated` | a clone of `daniel/gated`. `exports/1` (`exports-1/gate.json`). `HEAD` is a `--no-ff` merge of an up-to-date branch: its tree is the gated commit's, so the notes carry. Local note: gate failed on testhost (`0a1b`, 09:00); origin's (fetched): gate passed on platform-vm (`7c1e`, 10:03), a pass after the fail: no check item. Each notes ref has a commit the other lacks: `facts.unpushed`, merge then push |
| `failing` | a clone of `daniel/failing`. `exports/1`: `gate` and `lint` produce `check/1`. Local note, never pushed (origin has no notes ref: `facts.unpushed`, push only): `check-1/hosts.jsonl` (platform-vm passed, then mac failed, `a03f`: `check.failed`, manual) and lint failed on testhost (`0b2d`: `check.failed`, `pot runs 0b2d`) |
| `unrun` | a clone of `daniel/unrun`. `exports/1`: `gate` (`check/1`), `deploy` (`check/1`, a required param without a default), `bad name` (`check/1`, fails the name pattern), `review` (`review/1`), `status` (none). Its note is on a merged branch's tree, not `HEAD`'s: `gate` is `check.unrun`, `bad name` is too but without a step. Notes pushed and fetched: nothing to push |
| `oddnotes` | local only, no exports. `check-1` on `HEAD`'s tree: lint passed, a line that is not `check/1` (pass with exit 1: partial), and a fail on testhost with run `ZZZZ` (`check.failed` without a step); `review-1` (unknown contract: listed, no items); `Odd` (not `NAME-MAJOR`: unknown); `big-1` (over 1 MiB: unknown) |

In the plain world, alpha's remote also holds a `check/1` note on its newest commit's tree, which `grove sync` fetches
to `refs/notes/remotes/origin/facts/check-1` (`sync.md`).

## How the tests run it

`tests/transcripts.rs` does this:

1. Build one world in a temporary directory for the read-only transcripts, and others for `sync.md` (which
   fetches and changes remote-tracking refs), the estate's transcripts, `runner.md` (`world.sh DIR runner`) and
   `facts.md` and `tasks.md` (`world.sh DIR facts`; these two, and `runner.md`, only with the `test-hooks` feature).
2. Run grove with this environment: `HOME=<world>/home`, `GROVE_HOST=testhost`, `PATH` holding only a
   symlink to `git` (so `tuteur`, `graft`, `pot` and `xdg-open` are absent), `BROWSER=`, `NO_COLOR=1`, `TZ=UTC`,
   `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=<world>/home/.gitconfig` (absent outside the estate), `GIT_CONFIG_COUNT=0` and an empty `GIT_CONFIG_PARAMETERS`, `XDG_STATE_HOME` inside the world, and for the `test-hooks` feature
   `GROVE_TEST_RUNNER_OWNER` (the test's uid) and `GROVE_TEST_TODAY=2027-01-05`. trycmd
   inherits the test's environment otherwise, so every variable that could reach outside the world is set.
3. Register the `[HOME]` substitution and run `trycmd` over `docs/reference/cli/*.md`. Each `NAME.in/`
   directory next to a transcript (for example `config-check.in/`) is copied into a sandbox and becomes the
   working directory.

The integration tests (`tests/*.rs`, helpers in `tests/common/`) build the same world and run grove with
`env_clear()` and the same environment. `tests/contracts.rs` adds stub `pot`, `tuteur` and `graft` scripts to `PATH` that
print the golden `runs/1` and `status/1` fixtures, so the `pins` and `runs` columns stop being `?`.
