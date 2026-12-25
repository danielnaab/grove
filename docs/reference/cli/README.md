---
status: draft
sources:
  - grove design record (quoted in the G0 brief, 2026-11-21)
  - tests/fixtures/README.md (the world these transcripts run in)
---

# CLI reference

Each page is a transcript: commands as you would type them, their exit code (`? N`, when not 0), and their
exact output. The pages are also grove's tests (see [develop and test grove](../../guides/develop.md)). They
run in the [fixture world](../../../tests/fixtures/README.md), on host `testhost`, where `tuteur` and `pot` are
not installed. That is why pins and runs show as `?`.

- [`grove`](dashboard.md): the dashboard, at a terminal (the inbox, an item in full, the history; every action
  one of the commands below)
- [`grove ls`](ls.md): list repositories
- [`grove status`](status.md): one repository, fact by fact
- [`grove facts`](facts.md): the facts documents repositories commit (`*.facts.json` at `HEAD`), as committed, and
  `grove status`'s facts section (runs in a world of its own)
- [`grove sync`](sync.md): fetch everything, merge nothing
- [`grove open`](open.md): the forge page
- [`grove rollout`](rollout.md): each provider's latest release against its consumers and hosts (the
  convergence view; runs in the [estate](../../../tests/fixtures/README.md#the-estate))
- [`grove here`](here.md): what this host owes, and its report for other hosts
- [`grove inbox`](inbox.md): what needs you, as items with their next command (G2; runs in the estate)
- [`grove show`](show.md): one inbox item in full
- [`grove do`](do.md): run an item's steps as you, confirmed by class (the only command that changes anything)
- [`grove snooze`, `grove dismiss`, `grove unhide`](snooze.md): hide an item until a time or until it changes
- [`grove log`](log.md): what `grove do` ran
- [`grove inbox`'s tasks](tasks.md): `task.review` items from notebook-kit's `tasks/1` repository facts (runs in the
  facts world)
- [Gate results](checks.md): `check/1` notes on trees and `exports/1`, in `grove status`, `grove facts` and the
  inbox (`check.failed`, `check.unrun`, `facts.unpushed`; runs in the checks world)
- [`grove inbox`'s runner grants](runner.md): a pot runner's stops, from the status its host publishes (runs in a
  world of its own)
- [`grove ask`](ask.md): a step an agent files for you to run, as an inbox item (at least `push`, expires within
  7 days)
- [`grove forge`](forge.md): pull requests, review requests and CI from the forges, read only (runs against
  fake forges on `127.0.0.1`)
- [`grove watch`](watch.md): the inbox as the terminal's program status (OSC 7501), for a background Rex pane
  (runs in the estate)
- [`grove config check`](config-check.md): validate grove.toml

```console
$ grove --help
Keep your git checkouts in view. Read only.

Usage: grove [OPTIONS] [COMMAND]

Daily:
  grove    The dashboard at a terminal; otherwise, or with --json, grove inbox
  inbox    What needs you: items from git, pot runs, pins and hosts, each with its next command
  show     One inbox item: what happened, the command, then its details and facts
  do       Run items' next steps on this host, as you, confirmed by class
  log      What grove do ran, newest first, from the action log

Look:
  ls       List repositories: branch, tree, ahead/behind, pins, runs
  status   Everything grove knows about one repository, with sources and ages
  facts    The facts documents repositories commit (*.facts.json at HEAD), as committed
  forge    Open pull requests, review requests and CI from the forges in [forges], read only
  rollout  Each provider's latest release against every pin of it, in repositories and on hosts
  here     What this host owes: pull, bump, switch, with the commands
  open     Open a repository's forge page

Hide:
  snooze   Hide an item until a time (default 1d) or until it changes
  dismiss  Hide an item until it changes
  unhide   Show a snoozed or dismissed item again

Other:
  ask      File a step for a person to run as an inbox item (agents), list asks, withdraw or decline one
  sync     Fetch every remote, in parallel. Never merges
  watch    Report the inbox as the terminal's status (OSC 7501) for Rex: blocked while something needs you
  config   Check grove.toml
  help     Print this message or the help of the given subcommand(s)

Options:
      --json     Print JSON (schema grove/1)
  -h, --help     Print help
  -V, --version  Print version

$ grove --version
grove 0.15.0

```

A usage error exits 1. grove maps clap's 2 to 1, so the exit codes stay 0, 1, 3 and 10:

```console
$ grove frobnicate
? 1
error: unrecognized subcommand 'frobnicate'

Usage: grove [OPTIONS] [COMMAND]

For more information, try '--help'.

```
