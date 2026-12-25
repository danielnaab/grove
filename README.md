---
status: draft
sources:
  - grove design record, as quoted in the G0 brief (2026-11-21)
  - stack decisions, Daniel (2026-11-20)
---

# grove

grove keeps your git checkouts in view. It lists every checkout under `~/src` with its branch, uncommitted
changes, ahead/behind, tuteur pins and pot runs, and it can fetch them all at once. It reads; it never changes
a branch, index or working tree on its own, and `grove sync` only fetches. The one way it acts is `grove do`,
which runs an inbox item's printed command as you, after you confirm it.

```console
$ grove ls
REPO       BRANCH   TREE   SYNC         PINS  RUNS  FETCHED
alpha      main     clean  even         ?     ?     4s ago
beta       main     dirty  ↑2           ?     ?     4s ago
delta      main     clean  local only   ?     ?     -
epsilon    main     clean  no upstream  ?     ?     never
gamma      main     clean  ↓1           ?     ?     4s ago
└ feature  feature  clean  no upstream  ?     ?

5 repos: 1 dirty, 3 unpushed, 1 behind
? pins: tuteur not found on PATH
? runs: pot not found on PATH
```

| command | what it does |
|---|---|
| `grove` | at a terminal, the dashboard: the inbox, the selected item in full, the history; Enter runs an item as `grove do` would (a confirm class asks for a fresh `y` in a dialog), `s`/`d`/`u` hide and unhide, `r` refreshes. Forges refresh every 5 minutes in the background. Without a terminal, or with `--json`, exactly `grove inbox` |
| `grove ls [ADDRESS] [--path]` | every checkout, or those in a group: branch, tree, sync state, pins, runs |
| `grove status [ADDRESS]` | one repository: everything grove knows, each fact with its source and age |
| `grove facts [ADDRESS] [--contract NAME/MAJOR]` | the facts documents repositories commit (`*.facts.json` at the main checkout's `HEAD`), as committed, and the git notes on its tree (`refs/notes/facts/*`, such as pot's gate results), each with its source and commit; `grove status` lists them with a summary |
| `grove sync [ADDRESS]` | fetch every remote in parallel, with its facts notes (`refs/notes/remotes/REMOTE/facts/*`). Never merges. Skips this host's production repositories |
| `grove open ADDRESS [--pr N \| --ci]` | open the forge page, a pull request, or the CI runs |
| `grove rollout [PROVIDER]` | the convergence view: each provider's latest signed release against every pin of it, in repositories and on hosts, with the next command for each pin behind |
| `grove here [--report]` | what this host owes (pull, bump, switch) with the commands; `--report` prints its report for another host |
| `grove inbox [ADDRESS] [--all]` | what needs you, as items: unreleased work and landing plans to sign or land, unpushed, behind and dirty checkouts, pot runs in review or stopped, pins behind, host switches, stale host reports and rows `pot doctor` marks, pull requests and red CI from the forges; each with its next command (exit 10 when any is visible) |
| `grove show ITEM` | one item in full: facts with sources, steps, class, where it may run |
| `grove do ITEM… [--show] [--execute]` | run an item's steps on this host, as you, confirmed by class: `read` and `local` at once, `push`, `sign`, `merge` and `host` only on a fresh `y`; a signing step signs only the SHA-256 it showed. The only command that changes anything; each step goes to the action log |
| `grove snooze ITEM [DUR]`, `grove dismiss ITEM`, `grove unhide ITEM` | hide an item until a time or until it changes |
| `grove log [--item ITEM] [--since DUR]` | what `grove do` ran |
| `grove forge [ADDRESS] [--refresh \| --cached]` | open pull requests, review requests and CI from the forges in `[forges]`, read only, cached 5 minutes |
| `grove watch [--interval SECONDS] [--session ID] [--once]` | for a small background pane: keep the inbox in the terminal's program status (OSC 7501), so Rex shows `blocked` (in its session picker and on unfocused tabs) while something needs you, `idle` when nothing does. A full read every 5 minutes (`watch.interval`, shared by all watchers), the saved inbox every 30 s; Rex's module starts one per session |
| `grove config check` | validate `grove.toml` and show which line set each value |

An ADDRESS is a name (`beta`), `owner/name`, a path, `.`, or a group (`@tools`, `@dirty`, `@unpushed`,
`@behind`). Every command takes `--json` (schema `grove/1`).

## Status

**G1, pre-1.0 (0.3.0).** Every command in the table is built and passes its transcript in
[docs/reference/cli/](docs/reference/cli/). pins and runs come from tuteur's `status/1` and pot's `runs/1`; `grove rollout` checks each provider's latest release with tuteur's `release/1`, and host reports carry pot's `doctor/1`
contracts, tested against their golden fixtures in [tests/contracts/](tests/contracts/). G1 added `rollout` and
`here`, with host reports; the design's other G1 asks (`tuteur release verify`, `pot doctor --json`) belong to
those tools. G2 v1 adds the inbox, `show`, `do`, `snooze`/`dismiss`/`unhide`, `log`, `forge` and the dashboard (`grove`
at a terminal; the `tui` feature, on by default: `--no-default-features` builds the CLI alone).

## Docs

- Concepts (why): [read only](docs/concepts/read-only.md), [facts and sources](docs/concepts/facts.md),
  [repositories, worktrees and addresses](docs/concepts/repositories.md),
  [the inbox: items, identity and actions](docs/concepts/inbox.md) (G2 design),
  [forge reads: the read-only adapters](docs/concepts/forge.md) (G2 design),
  [Daniel's steps: Merge, runner grants and asks](docs/concepts/reserved-steps.md) (v0.11 design),
  [who acts first: the agents tier, other hosts, and items that end](docs/concepts/tiers.md) (v0.12 design),
  [repository facts: data a repository commits](docs/concepts/repository-facts.md) (step 1 design);
  [step 2: facts about a tree, from git notes](docs/concepts/commit-facts.md)
- Guides (how): [set up grove](docs/guides/setup.md), [use grove from Rex](docs/guides/rex.md) (the inbox picker;
  the dashboard, `grove here` and `grove rollout` in floating panes; a watcher per session), [develop and test grove](docs/guides/develop.md)
- Reference (exact): [CLI transcripts](docs/reference/cli/), [the dashboard](docs/reference/cli/dashboard.md), [grove.toml](docs/reference/config.md),
  [JSON output and exit codes](docs/reference/json-and-exit-codes.md)
- For agents working on grove: [AGENTS.md](AGENTS.md)
