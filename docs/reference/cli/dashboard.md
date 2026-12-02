---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §7 CLI parity, §8 The TUI and §9 Code layout, decided by Daniel 2026-12-01
  - grove forge model (docs/concepts/forge.md), decision 5 (the TUI refreshes forge facts every TTL while open)
  - tests/tui.rs (render snapshots in tests/snapshots/tui/, the key table, CLI parity in the estate)
---

# grove (the dashboard)

`grove` with no command, with a terminal on stdin and stdout, opens the dashboard: the [inbox](inbox.md) on the
left, the selected item in full on the right (what [`grove show`](show.md) prints), and the newest actions from the
[action log](log.md) on one line below. It is a view over the same library functions as the commands; every
action it takes is one of them.

```text
grove · testhost · 4 items (1 hidden) · read 3s ago · forge 4m ago
┌ inbox ──────────────────────────────────────────┐┌ plan.sign bd0f65 ─────────────────────────────┐
│release                                          ││plan.sign  bd0f65  plan 2026-12-01-tool-0.3.0: │
│▸ plan     plan 2026-12-01-tool-0.3.0: uns…  sign││  id         plan:2026-12-01-tool-0.3.0        │
│runs                                             ││  class      sign, runs here (testhost)        │
│  run      beta: pot run a1b2 in review, 2…  read││  next 1     cd ~/records/landing/2026-12 && … │
│repos                                            ││  signs      ~/records/landing/2026-12/…       │
│  unpushed alpha main: 2 commits not pushed  push││  ...                                          │
│hosts                                            ││                                               │
│  host     mac: ~/.workstation … elsewhere   host││facts                                          │
└─────────────────────────────────────────────────┘└───────────────────────────────────────────────┘
history 15:40 ✓ pot review a1b2 --fetch (read)   15:12 ✗ exit 1 git -C ~/src/alpha push (push)
⏎ run  c copy  s snooze  S snooze for  d dismiss  u unhide  a hidden  / filter  R release  h history  …
```

The exact screens are the snapshots in [tests/snapshots/tui/](../../../tests/snapshots/tui/).

| key | does | the command it is |
|---|---|---|
| `j` `k`, arrows, `g` `G`, PgUp PgDn | move | |
| Enter | run the item's steps: `read` and `local` at once; `push`, `sign`, `merge` and `host` open a dialog that repeats host, class, steps and what is signed, where only `y` runs | `grove do ITEM --rev REV` |
| `c` | copy the steps as a shell line (OSC 52, so it works over ssh and in tmux); the only action on another host's or a manual item | |
| `s`, `S` | snooze for a day; snooze for a duration you type (`Nh`, `Nd`, `Nw`) | `grove snooze ITEM [DUR]` |
| `d`, `u` | dismiss; unhide | `grove dismiss ITEM`, `grove unhide ITEM` |
| `a` | show hidden items too | `grove inbox --all` |
| `/` | filter by text (Enter keeps it, Esc clears it) | |
| `R` | only the release group | |
| `h` | the history as a pane | `grove log` |
| `r` | refresh now, the forges too | `grove forge --refresh` |
| `?`, `q` | help; quit (Ctrl-C quits from anywhere) | |

- **Running** leaves the dashboard for the normal screen, derives the inbox again and runs the item only if it is
  still what was shown (the same `rev`, steps and signed file; otherwise it says why, as `grove do --rev` does),
  prints what `grove do` prints, runs the steps with the terminal attached, logs them with `"via": "tui"`, and
  waits for a key. Keys typed while a step ran are dropped, so a stray `y` never answers a dialog.
- **Refresh:** local facts are read again on a background thread every 10 seconds, after every action and on
  `r`; the forges' cache is refreshed on another when the dashboard opens (if stale), every 5 minutes while it is
  open, and on `r`. Keys never wait for either. The title shows how old the snapshot and the forge facts are.
- **Inside a pot run** (`POT_POLICY` set) the dashboard shows the inbox and runs nothing, as `grove do`.
- The terminal is restored on every way out: `q`, an error, a panic, and SIGTERM, SIGHUP or SIGINT (which arrives
  only while a step runs; in the dashboard Ctrl-C is a key). After a signal, grove dies of it, so its shell sees
  128 + N (143 for SIGTERM, 129 for SIGHUP).

Without a terminal (stdin or stdout not a terminal), or with `--json`, `grove` is exactly [`grove inbox`](inbox.md):
the same output, exit codes (10 when items are visible, 3 when a source could not be read) and JSON (`"command":
"inbox"`). A build without the `tui` feature (`cargo build --no-default-features`) is the CLI alone, and `grove`
is `grove inbox` there at a terminal too.

```console
$ grove
? 10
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

5 items: 5 repos; 2 cannot run here
? runs: pot not found on PATH
? pins: tuteur not found on PATH

$ grove --json
? 10
{
  "schema": "grove/1",
  "command": "inbox",
  "host": "testhost",
...

```
