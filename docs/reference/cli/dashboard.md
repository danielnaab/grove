---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §7 CLI parity, §8 The TUI and §9 Code layout, decided by Daniel 2026-12-01
  - grove forge model (docs/concepts/forge.md), decision 5 (the TUI refreshes forge facts every TTL while open)
  - tests/tui.rs (render snapshots in tests/snapshots/tui/, the key table, CLI parity in the estate)
  - "G2.1 UX pass, slice 1: two tiers, decided by Daniel 2026-12-01 (docs/concepts/inbox.md §12)"
  - "G2.1 UX pass, slice 2: verbs, the detail pane's lead, item menus (Daniel, 2026-12-01/02; docs/concepts/inbox.md §13)"
  - "G2.1 UX pass, slice 3: color by role, [theme], NO_COLOR, the mouse (Daniel, 2026-12-01; docs/concepts/inbox.md §15)"
---

# grove (the dashboard)

`grove` with no command, with a terminal on stdin and stdout, opens the dashboard: the [inbox](inbox.md) on the
left, the selected item in full on the right (what [`grove show`](show.md) prints), and the newest actions from the
[action log](log.md) on one line below. It is a view over the same library functions as the commands; every
action it takes is one of them.

```text
grove · testhost · 3 need you · 1 housekeeping (1 hidden) · read 3s ago · forge 4m ago
┌ inbox ─────────────────────────────────────────┐┌ Review run 40c7fd ────────────────────────────────┐
│release                                         ││Review run · beta: pot run a1b2 in review, 2 commi…│
│  Sign plan   plan 2026-12-01-tool-0.3.0: …  sign││pot run a1b2 ended with 2 commits waiting for      │
│runs                                            ││review. Fetch them into your checkout to look at   │
│▸ Review run  beta: pot run a1b2 in review…  read││them (pot review).                                 │
│hosts                                           ││                                                   │
│  Switch      mac: ~/.workstation … elsewhere host││  cd ~/src/beta                                    │
│housekeeping                                    ││  pot review a1b2 --fetch                          │
│  + alpha  1 unpushed                           ││                                                   │
│                                                ││read, runs here (testhost)                         │
│                                                ││ends when the run is fetched or discarded          │
│                                                ││also (.): Show run · Run log · Discard run         │
│                                                ││                                                   │
│                                                ││i: details (ids, revs, facts)                      │
└────────────────────────────────────────────────┘└───────────────────────────────────────────────────┘
history 15:40 ✓ pot review a1b2 --fetch (read)   15:12 ✗ exit 1 git -C ~/src/alpha push (push)
⏎ run  . more  i details  → ← open  c copy  s snooze  S snooze for  d dismiss  u unhide  a hidden  / filter  …
```

Each row starts with the item's **verb**, what Enter does (`Review run`, `Push`, `Grant`), and ends with its
class as a short tag. The **detail pane** leads with the verb and title, one plain sentence (what happened, what
you would do), and the command in bold: `cd DIR` on a line of its own, and a long argv broken between words with
` \` (never inside a quoted word), so it still reads as one command. Then the class, where it runs, when it ends,
and the alternatives. `i` adds the details: kind, handle, id, what is signed with its SHA-256, `rev`, and the facts
with their sources and ages (all of it is [`grove show`](show.md)).

The list has the inbox's [two tiers](inbox.md#two-tiers): what needs you, item by item, then **housekeeping**, one
line per repository (`+ alpha  1 unpushed`). Opening a line (`-`) lists its items under it, each one an item like
any other; while a filter is typed every line with a match is open. With a line selected, the right pane lists its
items.

The exact screens are the snapshots in [tests/snapshots/tui/](../../../tests/snapshots/tui/).

| key | does | the command it is |
|---|---|---|
| `j` `k`, arrows, `g` `G`, PgUp PgDn | move | |
| →, space; ← | open a housekeeping line; close it (from the line or one of its items) | `grove inbox --housekeeping` |
| Enter | on a housekeeping line, open or close it; on an item, run the item's steps: `read` and `local` at once; `push`, `sign`, `merge` and `host` open a dialog that repeats host, class, steps and what is signed, where only `y` runs | `grove do ITEM --rev REV` |
| `.` | the item's menu: Enter's action, then its alternatives from the commands of the tool that owns it (pot's `show`, `log`, `discard` for a run in review; `git log` of a branch's commits; `git status`; `tuteur status`). Enter or the entry's number chooses, and it runs as Enter would (by its class); Esc closes. No free-form command | `grove do ITEM --alt KEY` |
| `i` | show or hide the details in the detail pane | `grove show ITEM` |
| `m` | mark a pull request to land (`*` before its verb); Enter then lands every marked one after one `y`, one push each, in a dialog that repeats each push; Esc clears the marks | `grove do A B --alt land` |
| `c` | copy the steps as a shell line (OSC 52, so it works over ssh and in tmux); the only action on another host's or a manual item | |
| `s`, `S` | snooze for a day; snooze for a duration you type (`Nh`, `Nd`, `Nw`) | `grove snooze ITEM [DUR]` |
| `d`, `u` | dismiss; unhide | `grove dismiss ITEM`, `grove unhide ITEM` |
| `a` | show hidden items too | `grove inbox --all` |
| `/` | filter by text (Enter keeps it, Esc clears it) | |
| `R` | only the release group | |
| `h` | the history as a pane | `grove log` |
| `r` | refresh now, the forges too | `grove forge --refresh` |
| `?`, `q` | help; quit (Ctrl-C quits from anywhere) | |

- **Color**, by role and sparingly, in the terminal's own 16 ANSI colors unless grove.toml's
  [`[theme]`](../config.md#theme) says otherwise: the title's `grove` and the group headings in the accent (cyan);
  each class tag in its class's color (read and local blue, push and host yellow, sign and merge magenta, manual
  cyan); a CI mark before each pull request's title, so CI shows even when the title is cut: ✓ green, ✗ red, •
  yellow (pending), a dim · without CI (a red branch's `forge.ci` row has ✗ too); in titles, `CI failure` red, `CI
  success` green, `CI pending` yellow; ✓ green and ✗ red in the history;
  housekeeping lines, hidden items, ages and hints dim; the selected row reversed. With `NO_COLOR` (any non-empty
  value) or `TERM=dumb` there is no color at all: the same text, with bold headings, dim hints and the selected
  row reversed and marked `▸`.
- **The mouse:** a click on a row selects it, and a double click is Enter (a confirm class still opens its dialog);
  a click on a housekeeping line opens or closes it; the wheel moves the selection over the list and scrolls the
  text over the detail pane; a click on a key in the key bar (`⏎ run`, `. more`, `m mark`, `q quit`, …) is that
  key. A click never answers a dialog: while a dialog, a menu or a prompt is open the mouse does nothing, and only
  a typed `y` runs a confirm class (a click closes the help).
- **Selecting text:** while the dashboard is open it captures the mouse, so a plain drag no longer selects text.
  Hold Option (iTerm2) or Shift (most other terminals, and tmux) while dragging to select as usual; `c` copies an
  item's command. The terminal gets its mouse back whenever a step runs and on every way out.
- **Running** leaves the dashboard for the normal screen, derives the inbox again and runs the item only if it is
  still what was shown (the same `rev`, steps and signed file; otherwise it says why, as `grove do --rev` does),
  prints what `grove do` prints, runs the steps with the terminal attached, logs them with `"via": "tui"`, and
  waits for a key. Keys typed while a step ran are dropped, so a stray `y` never answers a dialog.
- **Refresh:** local facts are read again on a background thread every 10 seconds, after every action and on
  `r`; the forges' cache is refreshed on another when the dashboard opens (if stale), every 5 minutes while it is
  open, and on `r`. Keys never wait for either. The title shows how old the snapshot and the forge facts are.
- **Inside a pot run** (`POT_POLICY` set) the dashboard shows the inbox and runs nothing, as `grove do`.
- The terminal is restored on every way out (raw mode, the alternate screen, mouse capture): `q`, an error, a panic, and SIGTERM, SIGHUP or SIGINT (which arrives
  only while a step runs; in the dashboard Ctrl-C is a key). After a signal, grove dies of it, so its shell sees
  128 + N (143 for SIGTERM, 129 for SIGHUP).

Without a terminal (stdin or stdout not a terminal), or with `--json`, `grove` is exactly [`grove inbox`](inbox.md):
the same output, exit codes (10 when an item that needs you is visible, 3 when a source could not be read, else 0) and JSON (`"command":
"inbox"`). A build without the `tui` feature (`cargo build --no-default-features`) is the CLI alone, and `grove`
is `grove inbox` there at a terminal too.

```console
$ grove
housekeeping (grove inbox --housekeeping lists it)
  beta     1 unpushed · 1 dirty
  epsilon  1 unpushed
  gamma    1 unpushed · 1 behind

nothing needs you · housekeeping: 5 in 3 repositories
? runs: pot not found on PATH
? pins: tuteur not found on PATH

$ grove --json
{
  "schema": "grove/1",
  "command": "inbox",
  "host": "testhost",
...

```
