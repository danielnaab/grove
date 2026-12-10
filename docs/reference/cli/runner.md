---
status: draft
sources:
  - "grove reserved-steps note (docs/concepts/reserved-steps.md, grove#45), §2 pot-runner grants; Decisions 6 and 7, decided by Daniel 2026-12-09"
  - "homelab: docs/contracts/pot-runner-status-1.md (pot-runner-status/1) and nixos/modules/pot-runner.nix (pot-runner-grant, pot-runner-status.service)"
  - tests/fixtures/README.md, "Runners" (the world this transcript runs in)
---

# Runner grants: `runner.stopped`

A pot runner (a Forgejo Actions host runner whose jobs start pot runs, such as homelab's `pot-run` runner) keeps its
runs and grants in its own home, which nobody else can read. When a job stops because a kit changed since its
grant, grove cannot see the stop in your `pot runs`. Instead it reads the status the runner's host publishes:
a root-owned, world-readable file that a timer writes every 5 minutes from the runner's `pot runs --json`. Its shape
is homelab's contract **`pot-runner-status/1`** ([homelab `docs/contracts/pot-runner-status-1.md`][contract]).

[contract]: https://git.crushingpennies.com/daniel/homelab/src/branch/main/docs/contracts/pot-runner-status-1.md

Name each runner's status file in grove.toml, under the host it runs on ([config](../config.md#hostshostrunnersname)):

```toml
[hosts.platform-vm.runners.pot-runner]
status = "/var/lib/pot-runner-status/status.json"
```

grove reads the runners of the host it runs on, and no others. For each repository in a status whose newest run
stopped for a grant that no grant has covered since (`stop.reason` is `grant`, `granted_since` is false), the inbox
has one **`runner.stopped`** item:

| | |
|---|---|
| verb | `Grant`, group `runs`, tier needs you |
| id | `runner:HOST:RUNNER:REPO`, with the status's host, the runner's name from grove.toml and the repository's canonical identity: the status's `url` rewritten to a configured forge's, so its host must be one of that forge's `hosts` (`10.0.0.5:9001` here, `192.168.1.51:9001` on platform-vm) |
| rev | the kits the run wanted, with their digests and source trees. Not the commit: the item does not come back each time the checkout moves |
| facts | `runner` (its name, the status file, `observed_at`, the runner's pot), `run`, `started`, `reason`, `wanted`, `fix`, `granted_since`, and from this host: `checkout` (grove's checkout of the repository) and `commit` (its `HEAD`) |
| next | `pot-runner-grant grant NAME --from CHECKOUT --commit SHA` in `~`, class **`sign`**: it grants in your name |
| alternatives | `status`: `pot-runner-grant status` (read) |
| where | the status's `host`; on another host it is shown, never run |
| ends when | the runner's newest run of the repository is not stopped for a grant, or it is granted since (the next scheduled job starts it; there is nothing to restart) |

grove builds that argv from its own reads: NAME is the status's name only when it matches `[a-z0-9][a-z0-9-]*`
(else the step is manual), CHECKOUT is grove's checkout and SHA its `HEAD`, read when the item is derived (so
`grove do`, which derives again, shows the current one). Without a checkout of the repository on this host the step
says to clone or pull it first. `pot-runner-grant` (homelab's) bundles that commit, checks it out as the runner,
and runs the runner's `pot grant`, which asks you on your terminal; grove's `y` comes first. Bundling only reads the
checkout, so it runs in a production checkout too.

grove trusts only a status root alone could have written: a regular file, not a symlink, owned by root, that neither
its group nor others may write. Text from it (the repository's name, the run, the reason) is escaped in the title:
control and bidirectional formatting characters show as `\u{…}`.

A status file that is missing, untrusted, does not parse, is not `pot-runner-status/1`, or was observed more than an
hour ago or more than 5 minutes in the future gives no items: the inbox's `runner` source is unknown (`? runner: …`, exit 3). With no runners in grove.toml for
this host, nothing is said.

## In this world

This world's status files belong to the test's user, not root; grove built with the `test-hooks` feature (tests only)
trusts that user instead (`GROVE_TEST_RUNNER_OWNER`).

Four runners on `testhost` publish a status for `meetings`, a checkout of `git.example.org/daniel/meetings` whose
runners' jobs check it out as `http://10.0.0.5:9001/daniel/meetings`. `pot-runner` stopped for a grant; `granted`
stopped too, but was granted since, so it has no item; `remote`'s status says its host is `platform-vm`; `oddname`
names the repository `Meetings`, which no `pot-runner-grant` takes.

```console
$ grove inbox meetings
? 10
runs
  6ebecc  Grant  meetings: remote's pot run 8b3f stopped for a grant      sign
    next: cd ~ && pot-runner-grant grant meetings --from ~/src/meetings --commit 421f3f7a2a99136206b2757fa0e57f8d0a415790
    not here: it runs on platform-vm; grove shows it and never runs it here
  36f408  Grant  Meetings: oddname's pot run 8b3f stopped for a grant     manual
    next: the runner names the repository "Meetings", which is not [a-z0-9][a-z0-9-]*: look with pot-runner-grant status on testhost
    not here: a step is for a person to do
  f24909  Grant  meetings: pot-runner's pot run 8b3f stopped for a grant  sign
    next: cd ~ && pot-runner-grant grant meetings --from ~/src/meetings --commit 421f3f7a2a99136206b2757fa0e57f8d0a415790

3 need you: 3 runs; 2 cannot run here
? runs: pot not found on PATH
? pins: tuteur not found on PATH
? forge: home: no credential configured

```

`grove show` leads with what you would do, then the facts, each with where it came from:

```console
$ grove show f24909
Grant · meetings: pot-runner's pot run 8b3f stopped for a grant
pot-runner's pot run 8b3f stopped: it needs a grant. Grant its kits as pot-runner from your checkout here (pot asks you on this terminal); its next scheduled job then starts.

  cd ~
  pot-runner-grant grant meetings --from ~/src/meetings --commit 421f3f7a2a99136206b2757fa0e57f8d0a415790

sign, runs here (testhost)
ends when the runner's newest run of the repository is not stopped for a grant, or a grant covers it since

also (grove do f24909 --alt KEY)
  status  Runner status  read  cd ~ && pot-runner-grant status

details
  kind   runner.stopped
  short  f24909
  id     runner:testhost:pot-runner:git.example.org/daniel/meetings
  repo   git.example.org/daniel/meetings
  at     2026-12-09T14:45:02
  rev    d1ed628c1706

facts
  checkout       ~/src/meetings  [..]
  commit         421f3f7a2a99136206b2757fa0e57f8d0a415790  [..]
  fix            pot grant meetings  [..]
  granted_since  false  [..]
  reason         grant  [..]
  run            8b3f  [..]
  runner         name pot-runner, observed_at [..], pot 0.11.1, status [ROOT]/runner/pot-runner.json  [..]
  started        2026-12-09T14:45:02  [..]
  wanted         repo:10.0.0.5:9001/daniel/meetings sha256-4f0aea7a9c1d tree 4b1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e, root:claude-code@work sha256-77aa01 tree 9c8b7a6f5e4d3c2b1a09f8e7d6c5b4a392817160  [..]

```

The grant is class `sign`, so it never runs without a fresh `y` at a terminal; another host's grant never runs here:

```console
$ grove do f24909
? 10
runner.stopped  f24909  meetings: pot-runner's pot run 8b3f stopped for a grant
  on testhost, class sign
  1  cd ~ && pot-runner-grant grant meetings --from ~/src/meetings --commit 421f3f7a2a99136206b2757fa0e57f8d0a415790
not run: sign steps need a fresh y at a terminal, and never run without one

$ grove do 6ebecc
? 10
runner.stopped  6ebecc  meetings: remote's pot run 8b3f stopped for a grant
  on platform-vm, class sign
  1  cd ~ && pot-runner-grant grant meetings --from ~/src/meetings --commit 421f3f7a2a99136206b2757fa0e57f8d0a415790
not run: it runs on platform-vm; grove shows it and never runs it here

```
