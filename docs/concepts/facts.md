---
status: current
sources:
  - "Repository facts, step 1 (docs/concepts/repository-facts.md §1-§3: the facts:PATH source), Daniel 2026-12-23"
  - grove design record, "Facts" (quoted in the G0 brief, 2026-11-21)
  - "grove forge adapters note (docs/concepts/forge.md), §2 and §7, decided by Daniel 2026-12-01"
---

# Facts and sources

Everything grove reports is a **fact**: a value, where it came from (`source`), and when it was observed
(`observed_at`) (design record, "Facts").

| source | facts |
|---|---|
| `git` | branch, tree (modified, staged, untracked, conflicted), upstream and ahead/behind, worktrees |
| `git config` | remotes, as written in the config, before `insteadOf` |
| `FETCH_HEAD` | when the repository was last fetched, by anyone |
| `grove.toml:LINE` | tags and production, with the line that set them |
| `grove sync` | the last fetch outcome per remote, from grove's state |
| `tuteur` | pins (`tuteur status --json`, contract `status/1`). `graft` when grove asked graft, because tuteur is not on `PATH` |
| `pot` | runs (`pot runs --json`, contract `runs/1` or `runs/2`) |
| `tuteur release verify` | a provider's latest release, checked: signature, release branch, mirrors (`tuteur release verify --json`, contract `release/1`, tuteur 0.3.1) |
| `pot doctor --json` | a host's pot, in its report: version, root, on or off, backends (contract `doctor/1`, pot 0.7.0) |
| `facts:PATH` | a repository's own documents (`*.facts.json`) at its main checkout's `HEAD`, under a contract such as notebook-kit's `tasks/1`; `facts` for the listing as a whole ([repository facts](repository-facts.md)) |
| `forgejo`, `github` | open pull requests, review requests, CI on pull requests and default branches, and the credential's login, read by grove's own read-only adapters ([forge](forge.md)) |

## Unknown is a result

When grove cannot read a source, the fact is `unknown`, with the reason and the time grove tried. It is shown
as `?`. It is not an error to act on (design record, "Facts"):

- If a tool is **absent** (not on `PATH`), its facts are unknown and the exit code stays 0. A machine without pot
  is not a broken machine.
- If a source **failed** (the tool errored, or its output did not match its contract), its facts are unknown and
  the exit code is 3 (partial). The output is still complete for everything else.
- A forge whose credential command is not installed is like an absent tool (exit 0); a forge that refuses, fails or
  times out is partial (exit 3). Inside a pot run every forge fact is unknown, and that is not partial.

## Ages

A fact read during this invocation shows as `now`. A fact from grove's state, such as the last sync outcome,
shows its real age (`5m ago`). `FETCH_HEAD`'s age is a value in its own right: how long ago the repository was
last fetched.

Forge facts come from grove's forge cache, refreshed when it is older than 5 minutes. Their `observed_at` is when
the forge last confirmed them (a 200, or a 304 to a conditional request). When a refresh fails, the cached facts
are still shown, known, with their old ages, and the failure is beside them: an item does not vanish because a
forge was unreachable.
