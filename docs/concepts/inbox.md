---
status: draft
sources:
  - "potting-shed: session record 2026-11-30, grove G2 revised (Decisions 1-14 and Defaults): notebook/records/sessions/2026-11/2026-11-30-grove-dashboard.md"
  - "potting-shed: grove design 2026-11-19, §3 The surface and §4 Facts (notebook/records/sessions/2026-11/2026-11-19-grove-design/design.md)"
  - "potting-shed: release flow task and its stage 3 design §2-§6 (notebook/tasks/2026-11/release-flow.md, notebook/records/sessions/2026-11/2026-11-28-roadmap-team/design-release-flow.md)"
  - "potting-shed: tasks grove-inbox-model and grove-g2-v1 (notebook/tasks/2026-12/)"
  - "pot contracts/runs-1.md and doctor-1.md (pot 0.8.0); tuteur release/1 (0.3.1); asst land --plan and its outcome files (assistant f1fc5a1 and later)"
  - "grove 0.3.0 source and transcripts; real output of grove ls/status/rollout/here, pot runs --json, pot doctor --json, tuteur status --json on platform-vm, 2026-12-01"
---

# The inbox: items, identity and actions (G2 design)

G2 turns grove from a lens into Daniel's daily start: `grove` opens a full-screen dashboard of what needs him
across repositories and hosts, and a key runs an item's printed `next` as him. This note is the design G2 v1 is
built from, test-first. It applies the 2026-11-30 decisions (TUI with CLI parity, actions are `next` commands
confirmed by class, a JSONL log, cross-host items shown not run, forge reads in grove, triage plus release stage
3b first) and settles what they left open. Forge facts come from the forge adapters note; this note only consumes
them.

Three rules carry over unchanged from [facts](facts.md): every fact has `source` and `observed_at`; `unknown` is a
result and never acts; progress is derived, never stored.

## 1. Sources and the items they give (v1)

Each producer turns facts grove already reads (or will) into items. A producer, not a parser of strings, assigns
each step its action class, so grove never guesses a class from a command line.

| kind | source | one item per | next (class) | ends when |
|---|---|---|---|---|
| `git.unpushed` | git | checkout branch ahead of its upstream, or with no upstream while the repo has a remote | `git -C PATH push` (push); no upstream: `git -C PATH push -u origin BRANCH` (push) | branch level with upstream |
| `git.behind` | git, as of last fetch | clean checkout behind its upstream | `git -C PATH merge --ff-only @{u}` (local) | level, or ahead (then `git.unpushed`) |
| `git.dirty` | git | dirty checkout | none: `grove status REPO` on Enter (read) | tree clean |
| `run.review` | `runs/1` | run in `review` | `pot review ID --fetch` (read; decision 5's example) | fetched or discarded |
| `run.stopped` | `runs/1` | workspace whose newest run is a `stop` not `grantedSince` | `cd WS && pot grant` (see Decision 1) | a grant covers it, or a newer run of that workspace started |
| `pin.behind` | `status/1`, `flake.lock` (as `grove rollout`) | consumer pin behind or off release | `tuteur upgrade -C PATH P@vX` (local) | the pin is at the latest release |
| `host.step` | `grove here` (this host), host reports (others) | host, config repo, step (pull, bump, switch) | pull (local), bump (local or manual), switch: `hosts.HOST.after` as `sh -c` (host) | activated = HEAD and pins current |
| `host.report` | host reports | report unverified, or older than 2 days | manual: `grove here --report` on that host | a fresh verified report |
| `pot.doctor` | `doctor/1` (this host, and each report) | host, marked check | pot's `fix` text (manual) | the check is unmarked |
| `release.unreleased` | git: latest signed `vX.Y.Z`, `origin/main`, remote `agent/release-*` | provider with commits on `origin/main` after its latest release and no open plan | `release-prepare` on Daniel's key (push; Decision 3) | a plan for it exists, or the tag lands |
| `plan.sign` | landing records (`landing-plan/1`) | plan with no `.sig`, not expired | `ssh-keygen -Y sign …` then `asst land --plan … --dry-run --sign-tags --json` (sign) | a valid `.sig` exists |
| `plan.land` | landing records, `.sig`, `.outcome.json` | signed plan with no outcome, or a stopped one, not expired | `asst land --plan ID.md --sign-tags` in the plan's folder (merge) | outcome: every entry done |
| `forge.pr` | forge facts | open PR requesting Daniel's review, his own, or an agent's `agent/*` PR | `grove open REPO --pr N` (read) | closed or merged |
| `forge.ci` | forge facts | red CI on a default branch | `grove open REPO --ci` (read) | green, or a newer commit |

Notes on the choices:

- **Stopped runs collapse per workspace.** platform-vm holds 28 stopped runs today, nearly all superseded: only
  the newest run of each workspace matters. That turns 28 rows into about 3.
- **A dirty tree has no next.** Committing is the person's (or an agent's) work, not a command grove can print.
  It is an item so it is seen, and it can be dismissed.
- **Expired plans** become `plan.land` with a manual next ("ask the lead for a new plan from the remaining
  entries"), because only an agent rewrites a plan.
- **Forge facts** are assumed to arrive as `{forge, repo, kind: pr|ci, number?, branch?, head_sha, state, review_requested?,
  author, url, source, observed_at}` per item (an assumption; the forge note owns the shape). Forge writes stay
  `next` commands of `fj`, `gh` and `asst land --plan`.
- **Not in v1:** live agents (v2), recipe dispatch (after v2), steward issues and Alertmanager (asst attention keeps
  those).

## 2. Item identity

An item has two derived keys.

- **`id`**: what the item is about, never its state. Stable across refreshes and across hosts, because every part
  is an identity that does not move: a host name, an absolute path on that host, a forge `host/owner/name`, a run's
  id and start time, a plan id. Grammar: `KIND:PART:…`, colon-separated, the last part may contain anything.
- **`rev`**: the facts whose change makes the item new to Daniel. The first 12 hex of SHA-256 over the canonical
  JSON of those facts. It drives un-hiding (§5) and the guard in `grove do --rev` (§4).

| kind | id | rev covers |
|---|---|---|
| `git.*` | `git.unpushed:HOST:PATH:BRANCH`, `git.behind:HOST:PATH:BRANCH`, `git.dirty:HOST:PATH` | tip SHA and upstream SHA; dirty: the sorted changed paths |
| `run.review` | `run:HOST:ID:STARTED` (pot ids are four hex digits and repeat, so the start time is part of it) | state, `attention` |
| `run.stopped` | `stop:HOST:WORKSPACE_ID` (pot's `repo:…` identity) | the wanted kit digests |
| `pin.behind` | `pin:HOST:CONSUMER_PATH:VIA` (`VIA` as rollout prints it: `pattern kit`, `flake input tool`) | pin and latest tag |
| `host.step` | `host:HOST:STEP:REPO` | activated commit, HEAD |
| `host.report`, `pot.doctor` | `report:HOST`, `doctor:HOST:CHECK` | report time bucketed by day; check text |
| `release.unreleased` | `release:FORGE/OWNER/NAME` | `origin/main` SHA, latest tag |
| `plan.*` | `plan:PLAN_ID` | file digest, `.sig` present, outcome digest |
| `forge.*` | `pr:FORGE/OWNER/NAME#N`, `ci:FORGE/OWNER/NAME@BRANCH` | head SHA, CI state, review state |

A repository's `FORGE/OWNER/NAME` comes from its primary remote through `forge::parse` (an SSH port dropped, as
today); a repository with no forge remote uses `HOST:PATH` of its main checkout.

**Handles.** Typing ids is unpleasant, so each item also has `short`: the first 6 hex of SHA-256 of its `id`,
lengthened when two collide. Every command accepts a full id or a unique `short` prefix of at least 4. Because
`short` derives from `id`, it is as stable as the id.

**How an item ends.** Nothing marks an item done. Each refresh derives the inbox from facts; an item that the
producers no longer emit has ended. Two guards keep "ended" honest:

- **Unknown is not ended.** If a source cannot be read, its items are not dropped: forge items come from the cache
  with their age, and a local source that fails yields no items plus a `sources` entry saying so (exit 3). Hidden
  state (§5) is pruned only for sources that read fine.
- **`grove do` re-derives first.** It refreshes the item's source immediately before acting, as the lander
  re-reads; if the item is gone it says so and runs nothing.

## 3. The item in `grove/1`

`grove inbox --json` (and `grove show ITEM --json` for one item, with full facts):

```json
{
  "schema": "grove/1",
  "command": "inbox",
  "host": "platform-vm",
  "observed_at": "2026-12-01T16:02:11Z",
  "items": [
    {
      "id": "plan:2026-12-01-notebook-kit-3.2.0",
      "short": "c41e9a",
      "rev": "5d0f2b7c1a90",
      "kind": "plan.sign",
      "group": "release",
      "title": "landing plan 2026-12-01-notebook-kit-3.2.0: unsigned, expires in 21h",
      "repo": null,
      "at": "2026-12-01T14:58:40Z",
      "facts": {
        "plan": { "value": { "path": "/home/daniel/src/potting-shed/notebook/records/landing/2026-12/2026-12-01-notebook-kit-3.2.0.md", "expires": "2026-12-02T14:58:40Z", "entries": 2 }, "source": "landing plan", "observed_at": "2026-12-01T16:02:11Z" },
        "signature": { "value": "none", "source": "landing plan", "observed_at": "2026-12-01T16:02:11Z" }
      },
      "class": "sign",
      "where": "platform-vm",
      "runs_here": true,
      "why_not": null,
      "next": [
        { "argv": ["ssh-keygen", "-Y", "sign", "-f", "/home/daniel/.ssh/id_ed25519", "-n", "landing-plan", "2026-12-01-notebook-kit-3.2.0.md"],
          "cwd": "/home/daniel/src/potting-shed/notebook/records/landing/2026-12", "class": "sign" },
        { "argv": ["asst", "land", "--plan", "2026-12-01-notebook-kit-3.2.0.md", "--dry-run", "--sign-tags", "--json"],
          "cwd": "/home/daniel/src/potting-shed/notebook/records/landing/2026-12", "class": "read" }
      ],
      "signs": {
        "file": "/home/daniel/src/potting-shed/notebook/records/landing/2026-12/2026-12-01-notebook-kit-3.2.0.md",
        "sha256": "d7264978cbdcd5ccf5c10f7b2e9a782ab1203931052fd51913bfe194fb9dc022",
        "matches_head": true,
        "namespace": "landing-plan",
        "key": "/home/daniel/.ssh/id_ed25519",
        "principal": "daniel@routine",
        "entries": [
          "merge github.com/danielnaab/notebook-kit#5 main -> 6847c9b35aff",
          "tag github.com/danielnaab/notebook-kit v3.2.0 at 6847c9b35aff"
        ]
      },
      "hidden": null,
      "ends_when": "a valid ID.md.sig is beside the plan"
    },
    {
      "id": "run:platform-vm:9b0e:2026-12-01T09:12:44",
      "short": "7a03f1",
      "rev": "e19c44a0b2d7",
      "kind": "run.review",
      "group": "runs",
      "title": "pot run 9b0e in review: 3 commits on flexion-assistant (1 unsigned)",
      "repo": "platform-vm/daniel/flexion-assistant",
      "at": "2026-12-01T09:40:02Z",
      "facts": {
        "run": { "value": { "id": "9b0e", "state": "review", "attention": ["1 unsigned"] }, "source": "pot", "observed_at": "2026-12-01T16:02:11Z" }
      },
      "class": "read",
      "where": "platform-vm",
      "runs_here": true,
      "why_not": null,
      "next": [ { "argv": ["pot", "review", "9b0e", "--fetch"], "cwd": "/home/daniel/src/flexion-assistant", "class": "read" } ],
      "hidden": null,
      "ends_when": "the run is fetched or discarded"
    }
  ],
  "hidden": { "snoozed": 2, "dismissed": 1 },
  "summary": { "items": 2, "runs_here": 2, "elsewhere": 0 },
  "sources": { "git": { "state": "ok" }, "tuteur": { "state": "ok" }, "pot": { "state": "ok" }, "forge": { "state": "ok", "age": "4m" }, "landing": { "state": "ok" } }
}
```

Field rules:

- **`next` is a list of steps**, each `{argv, cwd, class}`; `argv` is exec'd without a shell. A command that is a
  shell string in `grove.toml` (`hosts.HOST.after`) becomes `["sh", "-c", STRING]`, shown as such. A step grove
  cannot express as argv is `{ "manual": "text" }`, and such an item never runs. Paths are absolute. `next: []`
  means there is nothing to run.
- **`class`** is the highest of the steps' classes: `read` < `local` < `push` < `sign` < `merge` < `host`, plus
  `manual` (cannot run) and `none` (nothing to run).
- **`where`** is the host the item must run on; `runs_here` is false when it is another host, a step is manual, a
  step changes a production repository (`hosts.HOST.production`), the item's source is unknown, or grove is inside
  a pot run. `why_not` says which, in words.
- **`signs`** is present when a step signs: the file and its SHA-256 at observation, whether it is byte-identical
  to the blob at its checkout's `HEAD` (`matches_head`), namespace, key path and principal, and what the file asks
  for (a plan's entries as the lander renders them). For `plan.land` the lander signs tags: `signs.tags` lists
  each `TAG at SHA` instead.
- `rollout` and `here` keep their `next` strings (renaming is `grove/2`). They are rendered from the same step
  lists, so text and argv cannot drift.

## 4. Actions: `grove do`

`grove do ITEM… [--rev REV] [--show] [--execute] [--json]` runs items' `next` **on this host, as the person at the
terminal**, in each step's `cwd`, with the person's environment and the terminal's stdin, stdout and stderr (so a
key touch, a passphrase or `gh`'s prompts work). It is the only command that changes anything.

1. **Resolve and re-derive.** Each ITEM is a full id or a unique `short` prefix. grove refreshes that item's
   source now. Gone: say so, exit 1 (`try: grove inbox`). Changed since `--rev`: show both and run nothing (10).
2. **Check it may run here.** `runs_here` false: print the steps, the host and the reason, exit 10. Cross-host
   items are shown, never run (until the remote protocol); the TUI copies them. Inside a pot run (`POT_POLICY`
   set): refuse, exit 1.
3. **Show.** Always print host, class, each step's argv and cwd before anything runs; for a signing step also
   `signs`. `--show` stops here (exit 0).
4. **Confirm by class** (Decision 5 of 2026-11-30):

   | class | with a tty | without a tty |
   |---|---|---|
   | `read`, `local` | runs on one key (TUI: Enter; CLI: runs at once) | prints the action, exit 10; runs with `--execute` (Decision 2) |
   | `push`, `sign`, `merge`, `host` | a fresh `y` to a prompt that repeats host, class, argv and `signs`; anything else declines (exit 10) | never runs: exit 10, the action as JSON |

   Several ITEMs are allowed only if all are `read` or `local`; a confirm-class item runs alone (one publishing
   step per invocation, design §6).
5. **Sign what was shown.** Immediately before a signing step, grove recomputes the file's SHA-256 and requires
   it to equal the one shown and the `HEAD` blob; otherwise it stops (exit 1) and signs nothing. After
   `ssh-keygen` writes `ID.md.sig`, the next step is the lander's dry run, which verifies the signature against the
   root's release signers and the plan's preflight; its JSON is shown. grove never reads the key: `-f` names the
   path from `git config user.signingkey` (Decision 4).
6. **Run** steps in order; stop at the first non-zero exit. Each step's start and end go to the log (§6). Output
   is not captured, so nothing secret reaches grove's state.
7. **Re-derive** the inbox and show whether the item ended.

Exit codes, within the family table:

| code | `grove do` | `grove inbox` |
|---|---|---|
| 0 | every step exited 0 (or `--show`) | nothing needs you |
| 1 | nothing ran (bad id, item gone, signed file changed, inside pot), or a step failed: JSON names the step and its exit | error |
| 3 | several items: some ran, some failed | some sources unreadable (wins over 10) |
| 10 | needs you: no tty, declined, cross-host, manual, production, `--rev` changed | at least one visible item (Decision 6) |

A step's own exit is never passed through: pot's 125 inside a step is recorded in the log and reported, and grove
returns 1.

`grove do --json` prints `{ schema, command: "do", results: [{ id, rev, ran: bool, steps: [{argv, cwd, exit}],
why_not }] }`.

## 5. Snooze and dismiss

- `grove snooze ITEM [DURATION]` hides an item until a time **or until its `rev` changes**, whichever comes first.
  `DURATION` is `Nh`, `Nd` or `Nw`; default `1d`.
- `grove dismiss ITEM` hides it **until its `rev` changes**, with no time limit: "I have seen this state".
- `grove unhide ITEM`; `grove inbox --all` shows hidden items with `hidden: {how, until, rev, at}`.

State file: `$XDG_STATE_HOME/grove/hidden.json`, beside `sync.json`, safe to delete (it is only a preference):

```json
{
  "hidden": 1,
  "items": {
    "run:platform-vm:9b0e:2026-12-01T09:12:44": { "how": "snooze", "rev": "e19c44a0b2d7", "until": "2026-12-02T16:05:00Z", "at": "2026-12-01T16:05:00Z" },
    "git.dirty:platform-vm:/home/daniel/src/agentic-coding-quickstart": { "how": "dismiss", "rev": "0b91c7e2f004", "until": null, "at": "2026-12-01T16:06:10Z" }
  }
}
```

An entry is dropped when it expires, when the item's `rev` differs from the stored one (the item reappears), or
when a refresh whose source read fine no longer produces the item (it ended; if it comes back, it is new). Writes
are read-modify-write under a lock file (`hidden.json.lock`, created exclusively) and an atomic rename, so the
TUI and a CLI call cannot lose each other's entries.

## 6. The action log

`$XDG_STATE_HOME/grove/actions.jsonl`, append-only, one JSON object per line, written with `O_APPEND` in a single
write. Two events per step, so an action killed mid-way still shows that it started:

```json
{"log":1,"event":"start","action":"20261201T160612Z-41823-1","at":"2026-12-01T16:06:12Z","who":"daniel","via":"tui","host":"platform-vm","item":"plan:2026-12-01-notebook-kit-3.2.0","rev":"5d0f2b7c1a90","class":"sign","confirmed":"answer","step":1,"of":2,"argv":["ssh-keygen","-Y","sign","-f","/home/daniel/.ssh/id_ed25519","-n","landing-plan","2026-12-01-notebook-kit-3.2.0.md"],"cwd":"/home/daniel/src/potting-shed/notebook/records/landing/2026-12","signs":{"file":"…/2026-12-01-notebook-kit-3.2.0.md","sha256":"d726…c022","namespace":"landing-plan","principal":"daniel@routine"},"grove":"0.4.0"}
{"log":1,"event":"end","action":"20261201T160612Z-41823-1","at":"2026-12-01T16:06:19Z","exit":0,"signal":null,"ms":7012}
```

- `action` is `TIME-PID-STEP`, unique per host. `who` is the OS user; `via` is `cli` or `tui`; `confirmed` is
  `key` (one-key classes), `answer` (a `y`), or `--execute`.
- Only what ran is logged: a declined or refused action ran nothing, and pot, git and the forges keep the
  authoritative records. No output, environment or credential is ever written.
- `grove log [--item ITEM] [--since 2d] [--json]` pairs start and end events, newest first; an unpaired start shows
  as `no end (killed?)`. `--json`: `{ schema: "grove/1", command: "log", actions: [{ action, item, at, who, via,
  host, class, argv, cwd, signs?, exit?, ms? }] }`. The file's own `log: 1` versions its lines; it is grove's to
  change. No rotation in v1 (a few hundred lines a month).

## 7. CLI parity

Every TUI function is one of these commands, and the TUI calls the same library function the command does.

| command | does | TUI |
|---|---|---|
| `grove` | the TUI on a tty; otherwise exactly `grove inbox` | - |
| `grove inbox [ADDRESS] [--all] [--json]` | items, newest first, grouped (release, runs, repos, hosts, forge) | the inbox pane |
| `grove show ITEM [--json]` | one item: facts with sources and ages, steps, class, where, `signs` | the detail pane |
| `grove do ITEM… [--rev] [--show] [--execute]` | §4 | Enter, and `y` in the confirm dialog |
| `grove snooze ITEM [DUR]`, `grove dismiss ITEM`, `grove unhide ITEM` | §5 | `s`, `d`, `u` |
| `grove log [--item] [--since] [--json]` | §6 | the history pane |
| `grove releases [ADDRESS] [--json]` | the release view (stage 3 design §6): latest, signed by, unreleased, prepared, plan, consumers | `R` filters to the release group |
| `grove forge [--refresh] [--json]` | the forge note's command | `r` refreshes it |

The release actions are items, not verbs: prepare, sign and land are `grove do` on `release:…` and `plan:…`
items. grove still wraps no tool's verbs; it runs their printed commands.

## 8. The TUI

```text
┌ grove · platform-vm · 9 items (3 hidden) · forge 4m ago ─────────────────────────────────────────┐
│ INBOX                                          │ plan 2026-12-01-notebook-kit-3.2.0       c41e9a  │
│ release                                        │ unsigned · expires in 21h                        │
│ ▸ plan   notebook-kit 3.2.0: sign        sign  │   landing plan, now                              │
│   rel    tuteur: 4 unreleased            push  │ signs  …/2026-12/2026-12-01-notebook-kit-3.2.0.md│
│ runs                                           │        sha256 d7264978…c022 = HEAD               │
│   run    9b0e review flexion-assistant   read  │        landing-plan as daniel@routine            │
│   stop   potting-shed needs pot grant    sign  │        merge notebook-kit#5 main -> 6847c9b35aff │
│ repos                                          │        tag notebook-kit v3.2.0 at 6847c9b35aff   │
│   pin    tuteur kbk v2.1.0 -> v3.0.1    local  │ on platform-vm, in …/landing/2026-12             │
│ hosts                                          │ 1 ssh-keygen -Y sign -f ~/.ssh/id_ed25519 -n …   │
│   host   flexion-mac switch  elsewhere  host   │ 2 asst land --plan … --dry-run --sign-tags --json│
├────────────────────────────────────────────────┴──────────────────────────────────────────────────┤
│ 16:06 ✓ ssh-keygen -Y sign … (sign, 7s)   15:40 ✓ pot review 9b0e --fetch (read)   15:12 ✗ exit 1 │
├───────────────────────────────────────────────────────────────────────────────────────────────────┤
│ ⏎ run  c copy  s snooze  d dismiss  a show hidden  r refresh  / filter  R release  ? help  q quit │
└───────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Panes:** the inbox (grouped, newest first, class in the last column, `elsewhere` for cross-host), the
  detail of the selected item (= `grove show`), and a one-line history from the log (= `grove log`; `h`
  expands it to a pane).
- **Keys:** `j`/`k` or arrows move; Enter runs (`read`/`local` at once; confirm classes open a dialog that
  repeats host, class, argv and `signs`, where only `y` runs); `c` copies the steps as a shell line (OSC 52, so it
  works over ssh and in tmux) and is the only action on a cross-host or manual item; `s` snoozes 1d (`S` asks a
  duration), `d` dismisses, `u` unhides, `a` toggles hidden; `/` filters by text; `R` the release group; `r`
  refreshes everything now, including the forge; `?` help; `q` quits.
- **Running:** the TUI leaves the alternate screen and raw mode, prints the header grove do prints, runs the steps
  in the foreground with the terminal attached, prints the exit, waits for a key, and redraws from a fresh
  refresh.
- **Refresh:** local facts (git, pot, tuteur, landing records, host reports) are re-read on a background thread
  (`std::thread`; no async runtime) after every action, on `r`, and every 10 s while the screen is open, not per
  keystroke (git over ~50 checkouts takes 1-2 s). The screen draws from the latest snapshot and the title shows
  its age. Forge facts come from the cache with their ages and refresh on `r` or by the forge note's TTL.

## 9. Code layout: the TUI is a thin view

One package, a library and the binary (a workspace adds Cargo ceremony for no gain at this size):

```text
src/lib.rs           pub mod inbox, act, hide, log, releases; the 0.3 modules move under it unchanged
src/main.rs          clap; `grove` with no command and a tty -> tui::run, else commands::inbox
src/inbox/mod.rs     Item, Id, Rev, Class, Step; collect(ctx, setup) -> Inbox (items, sources, hidden)
src/inbox/{git,runs,pins,hosts,doctor,release,plans,forge}.rs   one producer per source: facts -> items
src/sources/landing.rs   landing-plan/1 files, .sig, .outcome.json; the lander's --dry-run --json
src/act.rs           resolve, rederive, may_run(item, host) -> Result<Plan, WhyNot>, confirm policy, run(plan, Confirm)
src/hide.rs          hidden.json: snooze, dismiss, unhide, prune
src/log.rs           actions.jsonl: append, read, pair
src/commands/{inbox,show,do_,hide,log,releases}.rs   thin: parse, call the library, print
src/tui/{app,view,keys,term}.rs   app: snapshot + selection + mode; view: pure render of a snapshot;
                                   keys: key -> Intent (each an inbox/act/hide/log call); term: suspend, resume
```

- `tui/` may use only `inbox`, `act`, `hide`, `log`, `releases` and `output`; a test checks its `use crate::`
  lines. It decides nothing: classes, `runs_here`, confirm rules and the refusal reasons all come from `act`.
- The confirm prompt is one function in `act` with two front ends (a line prompt, a dialog), so the CLI and the TUI
  cannot disagree about what needs a `y`.
- New dependencies (each justified in its commit): `ratatui` and `crossterm` (behind a default `tui` feature, so a
  build without them is the CLI alone), and `sha2` for ids, revs and the signed file's digest (std has no SHA-256;
  the lander's outcome uses SHA-256, so grove shows the same digest).

## 10. Test plan (G2 v1)

Transcripts first, in the [fixture world](../../tests/fixtures/README.md), each failing before its code exists:

1. **`docs/reference/cli/inbox.md`:** the estate with a dirty, an unpushed and a behind checkout, the `runs/1`
   fixtures (one `review`, stops collapsing per workspace), a pin behind, testhost's switch, a cross-host step from
   `mac`'s report; human output, `--json` item shape, exit 10; `? pot` line and exit 3 with pot failing.
2. **`show.md`:** by full id and by `short`; an ambiguous prefix (exit 1 with the candidates).
3. **`do.md`:** no tty: a `read` item exits 10 and prints the action; `--execute` runs a stub `pot` on `PATH`
   (exit 0, log written); a `push` item with `--execute` still exits 10; a cross-host item exits 10 naming the
   host; `--rev` stale exits 10; a gone item exits 1; a failing step exits 1 naming it; a step returning 125
   gives 1.
4. **`snooze.md`:** snooze hides, `--all` shows, dismiss holds until a fixture commit changes the `rev`.
5. **`log.md`:** `grove log --json` after the `do.md` runs.
6. **`releases.md`:** a provider with unreleased commits, a plan without `.sig`, one signed with the fixture key,
   one with a stopped outcome; their items.

Integration tests (`tests/*.rs`): `inbox`, `show`, `releases` and `log` change no repository (hash before and
after, as `read_only.rs`); `do` refuses a production repository's step; a sign step refuses when the plan file
changes between show and sign; concurrent `snooze` calls keep both entries; snooze expiry with a past `until`;
stable `id`/`short` across two refreshes and across `GROVE_HOST` values for host-scoped kinds. Last, the TUI:
ratatui `TestBackend` snapshots of the inbox, a sign confirm dialog and the history pane, and a table test of
key -> Intent.

## 11. AGENTS.md changes (Daniel's)

AGENTS.md is an authority file; these are proposals, applied by Daniel with G2 v1. [read only](read-only.md) and
[JSON and exit codes](../reference/json-and-exit-codes.md) change with them in the implementation.

**Opening paragraph**, replace "It is **read only**, and it is the first Rust code" with:

> grove reads facts read-only, and acts only by running an item's printed `next` as the person at the terminal,
> on their key press (`grove do`). It is the first Rust code

**Hard rules**, replace the first, third and fourth bullets with:

> - **Reads never change a repository; only `grove do` acts.** No command but `grove do` (and the TUI's run key,
>   which calls it) may change HEAD, a branch, the index or the working tree of any repository, or write outside
>   grove's state directory. `grove sync` runs `git fetch` and nothing else. grove's own code never merges, pulls,
>   checks out, resets, stashes, commits or pushes; `grove do` runs a producer's printed `next` argv, exactly as
>   shown, with the class the producer assigned.
> - **A person starts every action.** `grove do` shows host, class, argv and cwd first. `read` and `local` run on
>   one key, or without a tty only with `--execute`. `push`, `sign`, `merge` and `host` need a fresh `y` on a tty,
>   one per invocation, and never run without one (exit 10). A signing step signs only the bytes it showed. Cross-
>   host items are shown, never run. Every step is appended to `actions.jsonl` (who, when, host, argv, exit); no
>   output is kept.
> - **Production repositories are observed only.** A repository listed in `hosts.<this host>.production` is never
>   fetched, and `grove do` never runs a step that changes it.
> - **No stored secrets.** grove holds no keys, tokens or push rights and writes none to `grove.toml`, its state,
>   its cache or its log. Forge reads use a credential by command reference (`gh auth token`, fj's keyring),
>   asked per refresh, kept in memory and never printed. Signing uses the person's key through `ssh-keygen -f
>   PATH`; grove never reads a key. Forge writes exist only as `next` commands of their owners' tools (`fj`, `gh`,
>   `asst land --plan`). `grove config check` rejects values that look like secrets and never prints the value
>   it rejected.
> - **grove runs on the host, never inside a pot run.** `grove do` refuses when `POT_POLICY` is set.

**Family CLI conventions**, exit table row 10:

> | 10   | needs you: a person has to decide (`grove inbox` with visible items; `grove do` without a tty, declined, cross-host, manual or production) |

**Dev kit**, the dependency sentence:

> Current runtime dependencies: clap, serde, serde_json, toml, glob, sha2; ratatui and crossterm behind the
> default `tui` feature.

**Contracts grove reads**, replace the first bullet with:

> - `runs/1` from `pot runs --json` and `doctor/1` from `pot doctor --json` (pot 0.7.0); `status/1` from `tuteur
>   status --json` (graft's, when tuteur is not on `PATH`: tuteur 0.1.x reads graft's layout, so grove picks the
>   tool by `PATH`, not per checkout) and `release/1` from `tuteur release verify --json` (tuteur 0.3.1);
>   `landing-plan/1` plans with their `.sig` and `.outcome.json` from the landing records, and `asst land --plan
>   FILE --dry-run --json` as their preflight (asst's); forge facts from grove's own read-only adapters
>   (`grove forge --json`). Their JSON Schemas and golden fixtures live in their owners' repositories. grove treats
>   them as data: it parses them leniently, ignores unknown fields, and turns a missing or unreadable source into
>   `unknown` facts.
> - The release-flow conventions (a `CHANGELOG.md` section per tag, signed `vX.Y.Z` tags, pot's `release.json`)
>   are called "release conventions" in grove, not `release/1`, which is tuteur's `release verify` contract.

## Decisions for Daniel

1. **`pot grant` from grove** (the `run.stopped` next). It writes grants in Daniel's name, a trust decision.
   Recommend: offer it, as a confirm-class action (`sign`: shown, then a fresh `y`). Alternative: shown with the
   copy key only, never run by grove.
2. **`grove do --execute` without a tty** for `read` and `local` items (the lead agent, and transcript tests).
   Recommend: allow it, logged as `confirmed: --execute`; confirm classes never run without a tty. Alternative: no
   tty, no action ever (tests then need a pty harness, and the lead runs the owners' commands itself).
3. **What `release-prepare` runs** before the pot recipe exists. Recommend: a `grove.toml` key, `[release] prepare
   = [ARGV with {repo} and {version}]`, read from the committed tree like everything else, class `push`.
   Alternative: hard-code `pot dispatch --detach` of a potting-shed recipe once it exists, and leave the item
   without a runnable next until then.
4. **The signing key.** Recommend: the path from `git config user.signingkey` (what `asst land --sign-tags` already
   uses, so plan and tags are signed by the same key). Alternative: a `[release] signing_key` path in grove.toml.
5. **Where plans are read.** Recommend: `[release] plans = "~/src/potting-shed/notebook/records/landing"`, read
   from that checkout's `HEAD` tree, and signing allowed only when the working file equals the `HEAD` blob (Daniel
   signs what was reviewed and merged). Alternative: read the working tree and sign whatever is there.
6. **`grove inbox` exits 10 when items are visible.** Recommend: yes, as 10 was reserved for (3 wins over it).
   Alternative: always 0 and leave "needs you" to the JSON.
7. **The `release/1` name clash.** tuteur's contract `release/1` (`tuteur release verify`) and the release flow's
   conventions share a name. Recommend: grove calls the conventions "release conventions" (the AGENTS.md text
   above). Alternative: ask tuteur to rename its contract (`release-verify/1`), a tuteur release.
8. **Item handles.** Recommend: `short` = 6 hex of SHA-256 of the id, stable everywhere. Alternative: row numbers
   per listing (shorter, but they shift on every refresh and are unsafe for `grove do`).
