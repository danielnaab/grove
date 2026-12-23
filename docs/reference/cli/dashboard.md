---
status: draft
sources:
  - "Marked acted items (docs/concepts/inbox.md §18), agreed by Daniel 2026-12-08"
  - grove inbox model (docs/concepts/inbox.md, grove#4), §7 CLI parity, §8 The TUI and §9 Code layout, decided by Daniel 2026-12-01
  - grove forge model (docs/concepts/forge.md), decision 5 (the TUI refreshes forge facts every TTL while open)
  - tests/tui.rs (render snapshots in tests/snapshots/tui/, the key table, CLI parity in the estate)
  - "G2.1 UX pass, slice 1: two tiers, decided by Daniel 2026-12-01 (docs/concepts/inbox.md §12)"
  - "G2.1 UX pass, slice 2: verbs, the detail pane's lead, item menus (Daniel, 2026-12-01/02; docs/concepts/inbox.md §13)"
  - "G2.1 UX pass, slice 3: color by role, [theme], NO_COLOR, the mouse (Daniel, 2026-12-01; docs/concepts/inbox.md §15)"
  - "G2.1 UX pass, slice 4: rows as columns, z layouts, the status line, narrow terminals (Daniel, 2026-12-02; docs/concepts/inbox.md §16)"
  - "The dashboard writes the program status, and replaces the per-session watcher in practice (Daniel, 2026-12-10:
    one dashboard covers what the watchers showed, and has the actions)"
  - "grove watch's record and its rules (docs/reference/cli/watch.md, \"What it reports\")"
  - "Who acts first (docs/concepts/tiers.md §7.4, D9, D11): the for agents, elsewhere and housekeeping lines; the
    title's counts; agents-only is idle; Daniel accepted 2026-12-12"
---

# grove (the dashboard)

`grove` with no command, with a terminal on stdin and stdout, opens the dashboard: the [inbox](inbox.md) on the
left, the selected item in full on the right (what [`grove show`](show.md) prints), and the newest actions from the
[action log](log.md) on one line below. It is a view over the same library functions as the commands; every
action it takes is one of them.

```text
grove · testhost · 4 need you · 2 for agents · 1 elsewhere · 1 housekeeping (1 hidden) · read 3s ago · forge 4m ago
┌ inbox ───────────────────────────────────────────────────────────────┐┌ Open PR 67d974 ──────────────────────────────┐
│release                                                               ││Open PR · homelab #25: docs(monarch): plan a  │
│  Sign     plan 2026-12-01-tool-0.3.0: unsigned, expires 2099…    sign││read-only importer for the ledger and wire it │
│runs                                                                  ││into the nightly job (yours, CI success)      │
│  Review   beta     a1b2    in review, 2 commits (1 unsigned)     read││Pull request #25 is yours; CI is success. Open│
│forge                                                                 ││it to review.                                 │
│▸ Open   ● homelab  #25   ✓ docs(monarch): plan a read-only i…    read││                                              │
│  Open   ! grove    #7    ✗ Review the column layout              read││  cd ~/src/homelab                            │
│for agents                                                            ││  grove open . --pr 25                        │
│  + beta  1 red CI                                                    ││                                              │
│  + knowledge-base-kit  1 pull request                                ││read, runs here (testhost)                    │
│elsewhere                                                             ││ends when the fixture changes                 │
│  + mac  1 switch                                                     ││                                              │
│housekeeping                                                          ││i: details (ids, revs, facts)                 │
│  + alpha  1 unpushed                                                 ││                                              │
└──────────────────────────────────────────────────────────────────────┘└──────────────────────────────────────────────┘
history 15:40 ✓ pot review a1b2 --fetch (read)   15:12 ✗ exit 1 git -C ~/src/alpha push (push)
▸ homelab #25 · docs(monarch): plan a read-only importer for the ledger and wire it into the nightly job (yours, CI suc…
⏎ run  . more  i details  m mark  → ← open  c copy  s snooze  S snooze for  d dismiss  u unhide  a hidden  / filter  R r
```

Each row is **columns** ([§16](../../concepts/inbox.md)), modeled on gh-dash, lazygit and k9s:

| column | what | width |
|---|---|---|
| verb | what Enter does, in one short word (the table below) | the longest listed, at most 6 |
| whose | a pull request's: `●` yours, `◆` an agent's, `!` asks your review | 1, only when a row has one |
| repository | the repository's short name | the longest listed, at most 16, cut with `…` |
| reference | `#N` for a pull request, the branch for a checkout or a red branch, the run for a pot run, the host for a host or doctor item, the forge for a missing credential; empty otherwise | the longest listed, at most 10 |
| CI | a pull request's CI: `✓` success, `✗` failure, `•` pending, `·` none or unknown; `✗` on a red branch | 1, only when a row has one |
| title | the rest of the title, without what the columns say (the repository, `#N`, the CI state, whose): it takes the remaining width and is cut with `…` | the rest |
| class | the class as a short tag at the right edge, after `elsewhere` (another host's item, unless the reference names the host), `hidden` and `confirming` (a step ran on it after its facts were read: a forge item since the cache's refresh; the detail pane says `done N ago · confirming`) | 6 |

A row about no repository and no reference (a landing plan) has its title start in the repository's column. The
**status line** above the key bar is the selected row in full: `▸`, its repository and reference in the
selection's style, then its title uncut by the columns, to the screen's edge (`▸ homelab #25 · docs(monarch): …
(yours, CI success)`); on a folded line, its repository (or host), its summary and identity; the detail pane leads
with the same title and the plain sentence. [`grove inbox`](inbox.md) still prints the full verb and title: it
cuts nothing.

| verb | word | | verb | word |
|---|---|---|---|---|
| Push | Push | | Grant | Grant |
| Fast-forward | Sync | | Upgrade pin | Bump |
| See changes | Look | | Switch | Switch |
| Clean up | Clean | | Report | Report |
| Review run | Review | | Fix | Fix |
| Prepare release | Prep | | Sign plan | Sign |
| Land plan | Land | | Open PR, Open CI | Open |
| Land | Land | | Land and tag | Tag |
| Add token | Token | | Look | Look |
| Read task | Task | | | |

**Layouts.** The list has 60% of the width and the detail pane 40% by default; `z` gives the list 75%, then the
detail pane the whole main area (the list hidden: `j` and `k` still move the selection, and the status line says
which row it is on), then back. The title says the layout when it is not the default (`list 75/25 (z)`, `detail
only (z)`). Below **120 columns** the detail pane is under the list, in the same proportions of the height. A
narrow list drops columns to keep at least 20 characters of the title: first the class tag, then the whose column,
then the reference, then it cuts the repository to 8.

The **detail pane** leads with the verb and title, one plain sentence (what happened, what
you would do), and the command in bold: `cd DIR` on a line of its own, and a long argv broken between words with
` \` (never inside a quoted word), so it still reads as one command. Then the class, where it runs, when it ends,
and the alternatives. `i` adds the details: kind, handle, id, what is signed with its SHA-256, `rev`, and the facts
with their sources and ages (all of it is [`grove show`](show.md)).

The list has the inbox's [four tiers](inbox.md#four-tiers): what needs you, item by item, then **for agents**, one
line per repository (`+ beta  1 red CI`), **elsewhere**, one line per host (`+ mac  1 switch`), and
**housekeeping**, one line per repository (`+ alpha  1 unpushed`). Opening a line (`-`) lists its items under it,
each one an item like any other; while a filter is typed every line with a match is open. With a line selected, the
right pane lists its items, and the status line says its repository or host and its summary. The title counts
each tier's visible items (`4 need you · 2 for agents · 1 elsewhere · 1 housekeeping`), leaving out a folded tier
with none.

The exact screens are the snapshots in [tests/snapshots/tui/](../../../tests/snapshots/tui/); the screen above is
`lines-closed-120.txt`, less its empty rows.

| key | does | the command it is |
|---|---|---|
| `j` `k`, arrows, `g` `G`, PgUp PgDn | move | |
| →, space; ← | open a line (for agents, elsewhere, housekeeping); close it (from the line or one of its items) | `grove inbox --tier TIER` |
| Enter | on a line, open or close it; on an item, run the item's steps: `read` and `local` at once; `push`, `sign`, `merge` and `host` open a dialog that repeats host, class, steps and what is signed, where only `y` runs | `grove do ITEM --rev REV` |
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
| `z` | the layout: list 60/40, list 75/25, the detail pane alone | |
| `r` | refresh now, the forges too | `grove forge --refresh` |
| `?`, `q` | help; quit (Ctrl-C quits from anywhere) | |

- **Color**, by role and sparingly, in the terminal's own 16 ANSI colors unless grove.toml's
  [`[theme]`](../config.md#theme) says otherwise: the title's `grove` and the group headings in the accent (cyan);
  each class tag in its class's color (read and local blue, push and host yellow, sign and merge magenta, manual
  cyan); the CI column: ✓ green, ✗ red, •
  yellow (pending), a dim · without CI; the whose mark in the accent and the reference dim; in the status line and
  the detail pane, `CI failure` red, `CI success` green, `CI pending` yellow; ✓ green and ✗ red in the history;
  the folded tiers' lines, hidden items, ages and hints dim; the selected row reversed, as one solid bar (its CI mark, marker and class tag drop their colors there, which
  reversed would otherwise show as colored blocks; a `[theme]` selection with a background keeps them). With `NO_COLOR` (any non-empty
  value) or `TERM=dumb` there is no color at all: the same text, with bold headings, dim hints and the selected
  row reversed and marked `▸`.
- **The mouse:** in every layout and at every width, a click on a row selects it, and a double click is Enter (a confirm class still opens its dialog);
  a click on a line (for agents, elsewhere, housekeeping) opens or closes it; the wheel moves the selection over the list and scrolls the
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
- **Program status:** after each refresh the dashboard writes the inbox as the terminal's program status, one
  OSC 7501 record (Rex's Program Status Protocol, as [`grove watch`](watch.md#what-it-reports) writes it), with
  `id=grove-dashboard` and `app=grove`: `blocked` (`grove: 3 need you`) while an item of the needs-you tier is
  visible, `idle` (`grove: nothing needs you`, or `grove: nothing needs you · 2 for agents` when items for agents
  are visible) when none is, hidden items not counted; `working` until the first
  refresh; `error` when a refresh failed (`grove: the inbox could not be read`), or when a source could not be read,
  nothing visible needs you, and the last complete read is 10 minutes old or more (`grove: the inbox is partial`;
  younger, its state is kept). The message is `grove inbox`'s summary line, and the sources it could not read. So a
  dashboard left open in a Rex tab marks that tab's header (while another tab is focused) and its session in the
  picker when something needs you. Where it is written follows `GROVE_STATUS` as for `grove watch` (by default: in
  Rex, outside tmux); it is cleared on every way out listed below.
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
housekeeping (grove inbox --tier housekeeping lists it)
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
