---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §1-§3 and §10, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - pot's contracts/runs-1.md (runs/1) and tuteur's contracts/status-1.md (status/1)
---

# grove inbox

`grove inbox [--json]` lists what needs you, as **items**: one thing to look at or do, with the command that does
it (`next`). The inbox is derived from facts each time it runs; nothing marks an item done. An item ends when the
facts that produced it change (the branch is pushed, the run is fetched).

G2 v1, slice 1 reads the local sources only:

| kind | from | one item per | next (class) |
|---|---|---|---|
| `git.unpushed` | git | branch ahead of its upstream, or with no upstream while the repository has a remote | `git -C PATH push` (push); with no upstream, `git -C PATH push -u REMOTE BRANCH` (push) |
| `git.behind` | git, as of the last fetch | clean branch behind its upstream, not ahead | `git -C PATH merge --ff-only @{u}` (local) |
| `git.dirty` | git | checkout with uncommitted changes | none: committing is yours |
| `run.review` | `pot runs --json` (runs/1) | pot run in `review` | `pot review ID --fetch` in its workspace (read) |
| `run.stopped` | `pot runs --json` (runs/1) | workspace whose newest run is a stop not granted since | pot's `fix`, when it is `pot grant …` (sign); otherwise its text (manual) |
| `pin.behind` | `tuteur status --json` (status/1), `flake.lock` | pin behind its provider's latest release, or off release (as `grove rollout`) | `tuteur upgrade …` or `nix flake update …` (local); a flake input that names its tag is manual |

Every item has:

- **`id`**, what the item is about (`KIND:HOST:…`), stable across refreshes; **`short`**, the first 6 hex
  digits of the id's SHA-256, which every command accepts (or any unique prefix of 4 or more); and **`rev`**,
  a digest of the facts whose change makes the item new.
- **`class`**: the highest class of its steps, `read` < `local` < `push` < `sign` < `merge` < `host`, or `manual`
  (grove cannot run it) or `none` (nothing to run).
- **`where`** and **`runs_here`**: the host it runs on, and whether it may run here. It may not when a step
  changes a production repository of this host, a step is manual, or grove is inside a pot run; `why_not` says
  which.
- **`facts`**, each with its `source` and `observed_at`, and `next`: steps of `{argv, cwd, class}` (run without
  a shell) or `{manual}`.

Items are grouped (`runs`, then `repos`), newest first within a group. grove only lists them in this slice: it
runs nothing (`grove do` comes later).

Exit codes: **10** when any item is listed (a person has to decide), **3** when a source could not be read (it
wins over 10: the list may be missing items), 0 when nothing needs you.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`, where
the `pot` stub prints the fixture's runs and `tuteur` prints its pins. Short handles of items whose id holds a
path change with the fixture's temporary directory, so they show as `[..]` here.

```console
$ grove inbox
? 10
runs
  40c7fd  run.review    beta: pot run a1b2 in review, 2 commits (1 unsigned)            read
    next: cd ~/src/beta && pot review a1b2 --fetch
  541a0c  run.stopped   alpha: pot run e5f6 stopped for a grant                         sign
    next: cd ~/src/alpha && pot grant agent

repos
  [..]  git.behind    gamma: main 1 behind origin/main                                local
    next: git -C ~/src/gamma merge --ff-only @{u}
    not here: gamma is production on testhost: observed only
  [..]  git.unpushed  beta: main 2 ahead of origin/main                               push
    next: git -C ~/src/beta push
  [..]  git.unpushed  epsilon: main has no upstream                                   push
    next: git -C ~/src/epsilon push -u origin main
  [..]  git.unpushed  gamma (~/src/worktrees/gamma/feature): feature has no upstream  push
    next: git -C ~/src/worktrees/gamma/feature push -u origin feature
    not here: gamma is production on testhost: observed only
  [..]  git.dirty     beta: 1 modified, 1 untracked                                   none
  [..]  pin.behind    app: pattern kit v1.0.0, latest v1.1.0                          local
    next: tuteur upgrade -C ~/src/app kit@v1.1.0

8 items: 2 runs, 6 repos; 2 cannot run here

```

`--json` gives each item in full:

```console
$ grove inbox --json
? 10
{
  "schema": "grove/1",
  "command": "inbox",
  "host": "testhost",
  "observed_at": "[..]",
  "items": [
    {
      "id": "run:testhost:a1b2:2026-11-20T09:00:00",
      "short": "40c7fd",
      "rev": "89815fcb827e",
      "kind": "run.review",
      "group": "runs",
      "title": "beta: pot run a1b2 in review, 2 commits (1 unsigned)",
      "repo": "git.example.org/daniel/beta",
      "at": "2026-11-20T09:30:00",
      "facts": {
        "attention": {
          "value": [
            "1 unsigned"
          ],
          "source": "pot",
          "observed_at": "[..]"
        },
        "commits": {
          "value": {
            "total": 2,
            "unsigned": 1
          },
          "source": "pot",
          "observed_at": "[..]"
        },
        "ended": {
          "value": "2026-11-20T09:30:00",
          "source": "pot",
          "observed_at": "[..]"
        },
        "run": {
          "value": "a1b2",
          "source": "pot",
          "observed_at": "[..]"
        },
        "started": {
          "value": "2026-11-20T09:00:00",
          "source": "pot",
          "observed_at": "[..]"
        },
        "state": {
          "value": "review",
          "source": "pot",
          "observed_at": "[..]"
        },
        "workspace": {
          "value": "[HOME]/src/beta",
          "source": "pot",
          "observed_at": "[..]"
        }
      },
      "class": "read",
      "where": "testhost",
      "runs_here": true,
      "why_not": null,
      "next": [
        {
          "argv": [
            "pot",
            "review",
            "a1b2",
            "--fetch"
          ],
          "cwd": "[HOME]/src/beta",
          "class": "read"
        }
      ],
      "ends_when": "the run is fetched or discarded"
    },
...
  "summary": {
    "items": 8,
    "runs_here": 5,
    "elsewhere": 0
  },
  "sources": {
    "git": {
      "state": "ok"
    },
    "tuteur": {
      "state": "ok"
    },
    "pot": {
      "state": "ok"
    }
  }
}

```
