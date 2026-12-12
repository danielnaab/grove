---
status: draft
sources:
  - "grove watch, decided by Daniel 2026-12-08: OSC 7501 written by grove itself, as pot does; blocked on the
    needs-you tier only; a full read every 5 minutes ([watch] interval), the saved inbox about every 30 s; one watcher
    per Rex session, started from grove's Rex module"
  - "pot's terminal status (pot's core/status.py and the Terminal status section of its docs/reference/pot.md): the
    record's format, its limits, and when to write it (Rex outside tmux)"
  - "Rex's Program Status Protocol, https://www.superlogical.com/rex/docs/build/program-status (as pot cites it)"
  - "grove #36's review (2026-12-08): partial reads keep a state only from a young complete read; full reads are
    scheduled from the saved inbox's observed_at; a read that cannot save is a failure; where Rex shows the status
    today"
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - "Who acts first (docs/concepts/tiers.md §7.3, D11, D12): agents-only is idle, with its count in the title;
    inbox: agents; Daniel accepted 2026-12-12"
---

# grove watch

`grove watch [--interval SECONDS] [--session ID] [--once] [--json]` keeps grove's inbox in the terminal's **program
status**, so that Rex shows that something needs you: today in its session picker and on the headers of tabs that are
not focused, and to Lua event handlers. It is meant for a small background pane, and Rex's module starts one per
session
([Use grove from Rex](../../guides/rex.md#a-watcher-per-session)). It reads, and acts on nothing: what it writes is the
inbox grove saves anyway, in its own state.

## What it reports

grove writes one record of Rex's Program Status Protocol (`OSC 7501`), `id=grove-watch` and `app=grove` (pot's is
`id=pot`, so neither replaces the other). Each report replaces grove's last one:

| the inbox | `state` | title |
|---|---|---|
| an item of the needs-you tier is visible (`grove inbox` exit 10) | `blocked` | `grove: 3 need you` |
| nothing needs you, and an item for agents is visible (exit 11) | `idle` | `grove: nothing needs you · 2 for agents` |
| nothing needs you, housekeeping and other hosts' items or not (exit 0) | `idle` | `grove: nothing needs you` |
| partial (exit 3: a source could not be read), and something visible needs you | `blocked` | `grove: 2 need you` |
| partial, and nothing visible needs you | the last complete read's state, kept while that read is younger than twice the interval; `error` otherwise | as that state's; `grove: the inbox is partial` |
| the full read failed (exit 1, it ran 10 minutes, or it could not save what it read) | `error` | `grove: the inbox could not be read` |
| nothing saved yet, the first full read running | `working` | `grove: reading the inbox` |

The message (`msg`) is the line below: `grove inbox`'s summary line, the sources it could not read and why, and how
old the read is. Items for agents never make it `blocked`: the watcher reads blocked only for a person, and the
agents' count is in the title. A partial inbox is not reported `idle` as if all were clear: the items it lists are valid, so they
still make it `blocked`, but "nothing needs you" is only taken from a complete read, and only while that read is
younger than twice the interval; after that a source that stays unread makes it `error`, and the message names the
source. A failure stands until an inbox saved after it (by grove watch's next read, or one started elsewhere)
appears.

When grove watch ends (Ctrl-C, SIGTERM, SIGHUP, the pane closing), the read it started gets SIGTERM, which kills the
tools that read started, and grove clears its record (`state=clear`), so no `blocked` outlives the watcher.

**Where it is written.** On stdout, when stdout is a terminal inside Rex (`REX_BLOCK` set) and outside tmux, which
drops an OSC it does not know. `GROVE_STATUS=on` writes it whatever stdout is (a terminal that does not know it
ignores it), `GROVE_STATUS=off` never. These transcripts are not a terminal, so they show no record.

## When it reads

- **A full read `watch.interval` after the last one saved** (default 300 seconds; `--interval` overrides it),
  whoever read it: with a watcher in each of several sessions, or a read from Rex's `grove: Inbox…`, the host still
  reads about once an interval. The read is `grove inbox --no-wait --json` as a child, which saves the inbox it
  reads; one that ends well but leaves no newer saved inbox counts as failed. One full read runs at a time per state
  directory (`inbox.lock`): when one is already running (another watcher's, or the picker's background read), it ends
  at once, and the watcher reports what that read saves. A read still running when the next is due is not doubled.
- **The saved inbox about every 30 seconds** (or every interval, if shorter), and when its read ends, with the
  hidden items as they are now. So a read started elsewhere, a snooze or a dismissal shows within 30 seconds.
- In between it sleeps: until the next look or read, or a second at a time while its read runs.

A watcher keeps running the grove binary it started with: after grove is upgraded, restart it (close its pane, and
Rex's module opens a new one).

## Output

One line: the state, the summary, and how old the read is. At a terminal it is redrawn in place each time it looks;
otherwise it is printed when it changes. `--once` reads in full once, reports once, and exits as `grove inbox` would:

```console
$ grove watch --once
? 10
blocked · 6 need you: 3 release, 2 runs, 1 hosts; 1 cannot run here · for agents: 1 in 1 repository · elsewhere: 4 on 2 hosts · housekeeping: 6 in 4 repositories · read [..]

```

With `--json`, each report is one `grove/1` document on a line of its own (JSON Lines), printed when it changes:

```console
$ grove watch --once --json
? 10
{"schema":"grove/1","command":"watch","host":"testhost","state":"blocked","inbox":"needs_you","kept":false,"needs_you":6,"agents":1,"elsewhere":4,"housekeeping":6,"unread":[],"observed_at":"[..]","reading":false,"title":"grove: 6 need you","summary":"6 need you: 3 release, 2 runs, 1 hosts; 1 cannot run here · for agents: 1 in 1 repository · elsewhere: 4 on 2 hosts · housekeeping: 6 in 4 repositories"}

```

`inbox` is what the inbox said: `needs_you`, `agents` (nothing needs you, and an item for agents is visible),
`clear`, `partial`, `failed` or `reading`. `needs_you`, `agents`, `elsewhere` and `housekeeping` count the visible
items of each tier, as `grove inbox`'s `summary` does. `kept` is true when `state`
was kept from an earlier read (partial, nothing visible needs you). `unread` names the sources that could not be read,
as `grove inbox` names them (`runs`, `pins`, `forge`, …). A failed read adds `error` (`message`, `try`).

## One per session

`--session ID` makes the watcher one per ID on this host: it holds `watch-ID.lock` in grove's state (an exclusive
`flock`, released when it ends, however it ends). A second with the same ID says so and exits 0 at once, so a pane
opened twice closes itself:

```text
$ grove watch --session 9f2c --interval 600 &
$ grove watch --session 9f2c
grove watch is already running for session 9f2c on testhost
```

(The transcript cannot show a background process; `tests/watch.rs` runs this.)

## Errors and exit codes

Without `--once`, grove watch runs until it is told to stop, and dies of that signal (a shell reports 130 for
Ctrl-C). With `--once`: 10 when something needs you, 11 when nothing does and an item for agents is visible, 0 when neither,
3 when partial, 1 when the read failed.

```console
$ grove watch --interval 1
? 1
grove: --interval must be a number of seconds from 5 to 86400
  try: grove watch --help

```

Inside a pot run (`POT_POLICY` set) it refuses, exit 1: grove runs on the host, and its saved inbox is not used
there.
