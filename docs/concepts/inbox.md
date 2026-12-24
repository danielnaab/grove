---
status: current
sources:
  - "Repository facts, step 1 (docs/concepts/repository-facts.md §5: task.review), Daniel 2026-12-23"
  - "Repository facts, step 2 (docs/concepts/commit-facts.md §5: check.failed, check.unrun, facts.unpushed), Daniel 2026-12-24"
  - "potting-shed: session record 2026-11-30, grove G2 revised (Decisions 1-14 and Defaults): notebook/records/sessions/2026-11/2026-11-30-grove-dashboard.md"
  - "potting-shed: grove design 2026-11-19, §3 The surface and §4 Facts (notebook/records/sessions/2026-11/2026-11-19-grove-design/design.md)"
  - "potting-shed: release flow task and its stage 3 design §2-§6 (notebook/tasks/2026-11/release-flow.md, notebook/records/sessions/2026-11/2026-11-28-roadmap-team/design-release-flow.md)"
  - "potting-shed: tasks grove-inbox-model and grove-g2-v1 (notebook/tasks/2026-12/)"
  - "Decisions: Daniel took every recommendation, 2026-12-01 (potting-shed: notebook/records/sessions/2026-12/2026-12-01-roadmap-streams.md)"
  - "grove forge adapters note, docs/concepts/forge.md (grove#5): canonical forge identity and the forge facts' shape"
  - "pot contracts/runs-1.md and doctor-1.md (pot 0.8.0); tuteur release/1 (0.3.1); asst land --plan and its outcome files (assistant f1fc5a1 and later)"
  - "grove 0.3.0 source and transcripts; real output of grove ls/status/rollout/here, pot runs --json, pot doctor --json, tuteur status --json on platform-vm, 2026-12-01"
  - "Daniel's decision, 2026-12-16 (potting-shed: task grove-backlog, item 1): upgrade-bot pull requests are for agents, and their pins fold under them (§12; tiers note §2.4)"
  - "G2.1 UX pass (potting-shed: task grove-ux-pass and session record 2026-12-01): Daniel decided the inbox gets two tiers, 2026-12-01; real grove inbox on platform-vm, 103 items (§12)"
  - "potting-shed: task grove-backlog (notebook/tasks/2026-12/grove-backlog.md), item 2, 2026-12-16: four clean landed worktrees out of view, and a landed worktree reported as unpushed and as old (§12)"
  - "G2.1 UX pass, slice 2 (potting-shed: task grove-ux-pass, Decisions 2026-12-01/02): a plain detail pane, a verb per item, item menus drawn from the owning tool's commands, grove --help grouped (§13)"
  - "pot's docs/reference/pot.md (pot review RUN, --fetch, --discard; pot runs ID): the commands a run's menu offers"
  - "potting-shed tasks grove-ux-pass (No lander; Land is plain git, 2026-12-02), tuteur-release-check and release-tags-yubikey: Land, Land and tag, the signing key (§14)"
  - "tuteur release-check/1: contracts/release-check-1.md, its schema and fixtures (tuteur PR #10, branch agent/release-check, c6b29bf); the lead's decision that grove reads the owner's shape, 2026-12-02 (§14)"
  - "G2.1 UX pass, slice 3 (potting-shed: task grove-ux-pass, Decisions 2026-12-01): color by role in the terminal's ANSI colors, [theme], NO_COLOR, the mouse (§15)"
  - "G2.1 UX pass, slice 4 (potting-shed: task grove-ux-pass; Daniel, 2026-12-02, modeled on gh-dash, lazygit and k9s): rows as columns, z layouts, the status line, narrow terminals (§16)"
  - "Read your writes, marked acted items and Write plan (§18): Daniel's report after Prepare release for tuteur and knowledge-base-kit and the landing of tuteur v0.5.0 through the Rex picker (\"after acting on an item, it seems the old state is still cached\"), and the design he agreed, 2026-12-08"
  - "Daniel's decision, 2026-12-10 (grove inbox cleanup): `release.unreleased` counts only non-merge commits since the latest release"
---

# The inbox: items, identity and actions (G2 design)

G2 turns grove from a lens into Daniel's daily start: `grove` opens a full-screen dashboard of what needs him
across repositories and hosts, and a key runs an item's printed `next` as him. This note is the design G2 v1 is
built from, test-first; its open questions were decided on 2026-12-01 (end of this note). It applies the 2026-11-30 decisions (TUI with CLI parity, actions are `next` commands
confirmed by class, a JSONL log, cross-host items shown not run, forge reads in grove, triage plus release stage
3b first) and settles what they left open. Forge facts come from the forge adapters note (`forge.md`, in review as
[grove#5](https://github.com/danielnaab/grove/pull/5)); this note only consumes them.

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
| `run.stopped` | `runs/1` | workspace whose newest run is a `stop` not `grantedSince` | `pot grant` in the workspace (sign; Decision 1) | a grant covers it, a newer run of that workspace started, or the run's checkout was removed (2026-12-09) |
| `runner.stopped` | `pot-runner-status/1` (homelab's), the file `hosts.HOST.runners.NAME.status` names | repository whose runner's newest run is a grant stop not `granted_since` | `pot-runner-grant grant NAME --from CHECKOUT --commit SHA` in `~` (sign; [reserved steps](reserved-steps.md) §2.4) | not stopped for a grant any more, or granted since |
| `pin.behind` | `status/1`, `flake.lock` (as `grove rollout`) | consumer pin behind or off release | `tuteur upgrade -C PATH P@vX` (local) | the pin is at the latest release |
| `host.step` | `grove here` (this host), host reports (others) | host, config repo, step (pull, bump, switch) | pull (local), bump (local or manual), switch: `hosts.HOST.after` as `sh -c` (host) | activated = HEAD and pins current |
| `host.report` | host reports | report unverified, or older than 2 days | manual: `grove here --report` on that host | a fresh verified report |
| `pot.doctor` | `doctor/1` (this host, and each report) | host, marked check | pot's `fix` text (manual) | the check is unmarked |
| `release.unreleased` | git: latest signed `vX.Y.Z`, `origin/main`, remote `agent/release-*` | provider with non-merge commits on `origin/main` after its latest release and no open plan (merge commits are not counted, so only merges since the tag is no item; Daniel, 2026-12-10) | `release-prepare` on Daniel's key (push; Decision 3) | a plan for it exists, or the tag lands (a plan's outcome says so before a fetch brings the tag, 2026-12-09) |
| `plan.sign` | landing records (`landing-plan/1`) | plan with no `.sig`, not expired | `ssh-keygen -Y sign …` then `asst land --plan … --dry-run --sign-tags --json` (sign) | a valid `.sig` exists, or every entry is settled ([tiers](tiers.md) §4) |
| `plan.land` | landing records, `.sig`, `.outcome.json` | signed plan with no outcome, or a stopped one, not expired | `asst land --plan ID.md --sign-tags` in the plan's folder (merge) | outcome: every entry done; or every entry is settled, whoever settled it ([tiers](tiers.md) §4, v0.12) |
| `forge.pr` | forge facts | open PR requesting Daniel's review, his own, an agent's `agent/*` PR, or an upgrade bot's (`patterns/upgrade`, or a branch in `[inbox] upgrade_branches`; [tiers note](tiers.md) §2.4) | `grove open REPO --pr N` (read); Land, or Land and tag, when ready (§14); Merge (merge) when it is yours and merge-ready ([reserved steps](reserved-steps.md) §1) | closed or merged |
| `forge.credential` | the forge's credential command | forge whose read credential is missing | how to make and save a read token (manual, §14) | the command prints a token |
| `forge.ci` | forge facts | red CI on a default branch | `grove open REPO --ci` (read) | green, or a newer commit |
| `task.review` | repository facts' `tasks/1` (notebook-kit's), at each main checkout's `HEAD` ([repository facts](repository-facts.md) §5) | active task whose `surface_on` is on or before today (the host's local date) | `git -C CHECKOUT show HEAD:PATH --` (read), only when PATH is a file at `HEAD`; otherwise none | `surface_on` moves past today, or the task is no longer active |
| `check.failed` | pot's `check/1` notes on the main checkout's `HEAD^{tree}` ([commit facts](commit-facts.md) §5) | repository and export (a NAME fit for a step, at most 64 characters) whose newest line (by `ended_at`, ties by host then run) says `fail` | this host's run: `pot runs RUN` in the checkout (read); another host's: manual, "run RUN on HOST" (shown as `on HOST: pot runs RUN`); none when RUN is not four hex digits or HOST not a short hostname | a newer line for that tree and export passes, or `HEAD^{tree}` changes |
| `check.unrun` | pot's `exports/1` at `HEAD`, and `check/1` on `HEAD^{tree}` | repository and export that produces `check/1`, with no required param lacking a default, and no line for that tree; none while a `check/1` note is unread (over 1 MiB, past the byte budget) or refs are past the 64-ref cap, since the line may be there | `pot dispatch --recipe NAME --params {}` in the main checkout (local); none when NAME fails `^[A-Za-z][A-Za-z0-9_-]*$` | a line for that tree and export, `HEAD^{tree}` changes, or the export is gone |
| `facts.unpushed` | the facts notes refs (`refs/notes/facts/X`, `refs/notes/remotes/REMOTE/facts/X`) | checkout, the remote `main`'s upstream names, and notes ref whose local ref has commits the remote-tracking one lacks (or that is missing) | when the remote moved too: `git -C PATH notes --ref refs/notes/facts/X merge -s cat_sort_uniq refs/notes/remotes/REMOTE/facts/X` (local), then `git -c remote.REMOTE.fetch=+refs/notes/facts/*:refs/notes/remotes/REMOTE/facts/* -C PATH push REMOTE refs/notes/facts/X:refs/notes/facts/X` (push) | the remote-tracking ref holds the local ref's commits (the push moves it) |
| `ask` | asks in grove's state (`grove ask add`, [reserved steps](reserved-steps.md) §3) | open ask | its steps as filed, each `max(declared, push)`, `argv[0]` resolved to an absolute path | its `ends_when` holds (a logged run, another item's end, a path), it expires (within 7 days), or `grove ask rm` |

Notes on the choices:

- **Stopped runs collapse per workspace.** platform-vm holds 28 stopped runs today, nearly all superseded: only
  the newest run of each workspace matters. That turns 28 rows into about 3.
- **A dirty tree has no next.** Committing is the person's (or an agent's) work, not a command grove can print.
  It is an item so it is seen, and it can be dismissed.
- **Expired plans** become `plan.land` with a manual next ("ask the lead for a new plan from the remaining
  entries"), because only an agent rewrites a plan.
- **Superseded plans end** (v0.12, [tiers](tiers.md) §4, D14-D15, Daniel 2026-12-12). A plan item, signed, unsigned
  or expired, ends when every entry is settled: a merge entry whose head is on its base (`done`) or whose pull
  request is no longer open (`closed`), a tag entry whose signed tag names its commit (`done`) or whose tag names
  another commit or is unsigned (`taken`). An `open` or `unknown` entry keeps it; the `settled` fact lists each
  entry's state. A pull request missing from a list read before the plan was written is `unknown`, not `closed`.
  `release.unreleased` does not wait on a plan that ended.
- **Forge facts** arrive as the forge note's library structs (its §12), never by parsing `grove forge` output.
  `forge.pr`: `forge`, `repo` (the canonical id), `number`, `title`, `author`, `head`, `head_sha`, `base`,
  `draft`, `review_requested`, `mine`, `agent`, `upgrade`, `ci.state`, `url`, `mergeable`, `source`, `observed_at`; a merge
  candidate also has a `merge` fact (reserved steps §1.6). `forge.ci`: `forge`,
  `repo`, `branch`, `sha`, `state`, the failing contexts (name, URL), `source`, `observed_at`. Forge writes stay
  `next` commands of `fj`, `gh` and `asst land --plan`.
- **Not in v1:** live agents (v2), recipe dispatch (after v2), steward issues and Alertmanager (asst attention keeps
  those).

## 2. Item identity

An item has two derived keys.

- **`id`**: what the item is about, never its state. Stable across refreshes and across hosts, because every part
  is an identity that does not move: a host name, an absolute path on that host, a repository's canonical forge
  identity `FORGE_HOST/OWNER/NAME`, a run's
  id and start time, a plan id. Grammar: `KIND:PART:…`, colon-separated, the last part may contain anything.
- **`rev`**: the facts whose change makes the item new to Daniel. The first 12 hex of SHA-256 over the canonical
  JSON of those facts. It drives un-hiding (§5) and the guard in `grove do --rev` (§4).

| kind | id | rev covers |
|---|---|---|
| `git.*` | `git.unpushed:HOST:PATH:BRANCH`, `git.behind:HOST:PATH:BRANCH`, `git.dirty:HOST:PATH` | tip SHA and upstream SHA; dirty: the sorted changed paths |
| `run.review` | `run:HOST:ID:STARTED` (pot ids are four hex digits and repeat, so the start time is part of it) | state, `attention` |
| `run.stopped` | `stop:HOST:WORKSPACE_ID` (pot's `repo:…` identity) | the wanted kit digests |
| `runner.stopped` | `runner:HOST:RUNNER:REPO` (the status's host, the runner's name, the repository's canonical identity) | the wanted kits' digests and source trees, not the commit |
| `pin.behind` | `pin:HOST:CONSUMER_PATH:VIA` (`VIA` as rollout prints it: `pattern kit`, `flake input tool`) | pin and latest tag |
| `host.step` | `host:HOST:STEP:REPO` | activated commit, HEAD |
| `host.report`, `pot.doctor` | `report:HOST`, `doctor:HOST:CHECK` | report time bucketed by day; check text |
| `release.unreleased` | `release:FORGE_HOST/OWNER/NAME` | `origin/main` SHA, latest tag |
| `plan.*` | `plan:PLAN_ID` | file digest, `.sig` present, outcome digest |
| `forge.*` | `pr:FORGE_HOST/OWNER/NAME#N`, `ci:FORGE_HOST/OWNER/NAME@BRANCH` | head SHA, CI state, `review_requested`, `draft` |
| `task.review` | `task:REPO:PATH` (the repository's canonical identity, the task's path in the tree; the same on every host) | `surface_on`, `status`, `updated` ([repository facts](repository-facts.md) §5) |
| `check.failed`, `check.unrun` | `check:REPO:EXPORT`, `check-unrun:REPO:EXPORT` (the same on every host) | the tree id; for `check.failed` also the line's host and run ([commit facts](commit-facts.md) §5) |
| `facts.unpushed` | `facts-push:REPO:CHECKOUT:REMOTE:REF` (the main checkout's path; REF the whole local ref, `refs/notes/facts/X`) | the local notes ref's commit |

A repository's `FORGE_HOST/OWNER/NAME` is its **canonical forge identity** (forge note §5, decision 6): its primary
remote's `owner/name` under the host of the forge's `url`, when the remote's host is that host or one of the
forge's `[forges.NAME] hosts`. An SSH remote on the LAN (`ssh://git@platform-vm:2222/daniel/notes.git`) and the
web URL (`https://git.example.org/daniel/notes`) both give `git.example.org/daniel/notes`, so the id does not
change with the remote's spelling. A remote on no configured forge falls back to `forge::parse`'s host (an SSH
port dropped, as today); a repository with no forge remote uses `HOST:PATH` of its main checkout.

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
      "title": "pot run 9b0e in review: 3 commits on notes (1 unsigned)",
      "repo": "git.example.org/daniel/notes",
      "at": "2026-12-01T09:40:02Z",
      "facts": {
        "run": { "value": { "id": "9b0e", "state": "review", "attention": ["1 unsigned"] }, "source": "pot", "observed_at": "2026-12-01T16:02:11Z" }
      },
      "class": "read",
      "where": "platform-vm",
      "runs_here": true,
      "why_not": null,
      "next": [ { "argv": ["pot", "review", "9b0e", "--fetch"], "cwd": "/home/daniel/src/notes", "class": "read" } ],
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

   **Agent markers** (grove#53's review, 2026-12-10): a confirm class is refused (exit 10; the dashboard says why)
   when `CLAUDECODE`, `CODEX_SANDBOX`, `POT` or `POT_POLICY` is set, tty or not, as homelab's `pot-runner-grant`
   refuses. It is a guard against an agent answering a `y` by mistake, not a boundary: an agent running as the
   person can unset a variable. The lead runs `grove do` in a Rex pane, which starts without them, so that path
   works. (`POT_POLICY` still makes `grove do` refuse outright, exit 1, before this.)

   **The answer comes from the terminal** (grove#51's review, 2026-12-10): `grove do` asks only when stdin is a
   terminal and `/dev/tty` opens, and reads the `y` from `/dev/tty`, never from stdin; without one it refuses (exit
   10). The dashboard starts only with both, and reads its keys from that terminal. A `y` piped into grove does not
   answer. A guard, not a boundary: whatever writes to the terminal itself still answers, such as `script(1)`'s
   input, which it copies into the pty (`(sleep 3; echo y) | script -qec "grove do X" /dev/null` still runs X).
5. **Sign what was shown.** Immediately before a signing step, grove recomputes the file's SHA-256 and requires
   it to equal the one shown and the `HEAD` blob; otherwise it stops (exit 1) and signs nothing. After
   `ssh-keygen` writes `ID.md.sig`, the next step is the lander's dry run, which verifies the signature against the
   root's release signers and the plan's preflight; its JSON is shown. grove never reads the key: `-f` names the
   path from `git config user.signingkey` (Decision 4).
6. **Run** steps in order; stop at the first non-zero exit. Each step's start and end go to the log (§6). Output
   is not captured, so nothing secret reaches grove's state.
7. **Read your writes, and re-derive** the inbox to show whether the item ended: the forge facts of the
   repositories the steps touched are read again past the cache's time first, and the saved inbox takes the new
   items of those repositories (§18).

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
    "git.dirty:platform-vm:/home/daniel/src/scratch": { "how": "dismiss", "rev": "0b91c7e2f004", "until": null, "at": "2026-12-01T16:06:10Z" }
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
| `grove inbox [ADDRESS] [--all] [--json]` | items, newest first, grouped (release, runs, repos, tasks, checks, hosts, forge, asks) | the inbox pane |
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
│   run    9b0e review notes               read  │        landing-plan as daniel@routine            │
│   stop   potting-shed needs pot grant    sign  │        merge notebook-kit#5 main -> 6847c9b35aff │
│ repos                                          │        tag notebook-kit v3.2.0 at 6847c9b35aff   │
│   pin    tuteur kbk v2.1.0 -> v3.0.1    local  │ on platform-vm, in …/landing/2026-12             │
│ hosts                                          │ 1 ssh-keygen -Y sign -f ~/.ssh/id_ed25519 -n …   │
│   host   mac switch  elsewhere           host  │ 2 asst land --plan … --dry-run --sign-tags --json│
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
  its age. Forge facts come from the cache with their ages; they refresh on start when stale, on `r`, and every
  TTL (5 minutes) while the screen is open, in a background thread (forge decision 5).

## 9. Code layout: the TUI is a thin view

One package, a library and the binary (a workspace adds Cargo ceremony for no gain at this size):

```text
src/lib.rs           pub mod inbox, act, hide, log, releases; the 0.3 modules move under it unchanged
src/main.rs          clap; `grove` with no command and a tty -> tui::run, else commands::inbox
src/inbox/mod.rs     Item, Id, Rev, Class, Step; collect(ctx, setup) -> Inbox (items, sources, hidden)
src/inbox/{git,runs,pins,hosts,doctor,release,plans,forge,tasks}.rs   one producer per source: facts -> items
src/sources/landing.rs   landing-plan/1 files, .sig, .outcome.json; the lander's --dry-run --json
src/sources/facts.rs     repository facts (*.facts.json at HEAD) behind FactStore; facts/tasks.rs reads tasks/1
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

AGENTS.md is an authority file. This note's proposed rule text and the forge note's are merged into one edit,
[grove#6](https://github.com/danielnaab/grove/pull/6), Daniel's to merge: reads never change a repository and only
`grove do` acts; a person starts every action, confirmed by class; production repositories are never acted on;
one "No stored secrets" rule; grove runs on the host, never inside a pot run; exit 10 for `grove inbox` with
visible items and for `grove do` needing a person; the G2 dependencies; and the contracts grove reads, with the
release-flow conventions called "release conventions". [read only](read-only.md) and
[JSON and exit codes](../reference/json-and-exit-codes.md) change in the same PR.

## 12. Two tiers (G2.1)

v0.12 adds the `agents` and `elsewhere` tiers, and makes the tier a function of the kind and facts grove already
derives: see [who acts first](tiers.md) (design, 2026-12-12; Daniel accepted its decisions the same day). The list
below is the tiers as they are since v0.12; the two of 2026-12-01 were `needs_you` (every kind but these chores)
and `housekeeping`.

On Daniel's machine, 0.5.0's inbox listed 103 items, about 15 of which needed him: 30 `pin.behind`, 28
`git.behind` (mostly agent worktrees hundreds of commits behind `main`), 14 `git.unpushed`, 12 `git.dirty`, three
stops in agents' scratch clones under `/tmp`, and a release item naming a release branch long since tagged. Daniel
decided (2026-12-01) that the inbox gets two tiers; v0.12 made them four (2026-12-12).

- **`needs_you`**: plans (`plan.*`), `run.stopped` and `run.review`, `runner.stopped`, `host.*` and `pot.doctor` of this
  host, `forge.credential`, asks, `task.review`, `check.failed`, and a `forge.pr` whose next step is Daniel's (his
  review, his own, a release branch to land through its plan, his merge, or no merge facts). Listed in full.
- **`agents`**: `release.unreleased`, `forge.ci`, and an agent's `forge.pr` whose next step is the agent's (a
  draft, CI pending or red, a conflict, a release branch to rebase, or a merge an agent may do), and an upgrade
  bot's (tuteur's, with the repository's behind, tagged pattern and tuteur `pin.behind` items folded under it; or
  another bot's, from `[inbox] upgrade_branches`, folding none) ([tiers note](tiers.md) §2.4,
  Daniel, 2026-12-16). One line per repository (`notebook-app · 1 red CI · 1 pull request`, `app · 1 upgrade · 1
  pin behind`); `grove inbox` exits 11 when they are all that is visible.
- **`elsewhere`**: every item that runs on another host, decided first. One line per host (`mac · 1 switch · 3
  doctor`); on that host the same items are listed in full.
- **`housekeeping`**: `git.behind`, `git.dirty`, `git.unpushed`, `pin.behind`, `git.worktrees`, `check.unrun` and
  `facts.unpushed`, and an item waiting on someone else (§18). One line per repository counting them (`assistant · 14
  old worktrees · 3 pins behind · 1 unpushed`).

`grove inbox --tier TIER` lists one tier in full (`--housekeeping` is `--tier housekeeping`), and the dashboard
opens a line with Enter, space or →. The tier is a function of the kind, the verb, facts grove already reads and
where the item runs (`inbox::tier::of`), so it is predictable and the same in every view. `grove/1` grows only by
adding fields: `tier`, `housekeeping`, `agents`, `elsewhere`, `summary.needs_you`/`agents`/`housekeeping`,
`hidden.scratch`, `folded_into`. Ids, `grove show` and `grove do` are unchanged.

**Old worktrees fold.** A worktree that is not its repository's main checkout is *old* when its
`HEAD` is an ancestor of the default branch (the primary remote's `HEAD`, else its `main` or `master`, as of the
last fetch), behind it, and not on its first-parent history (merged by a merge commit: the work landed; see
below). Unmerged work never folds, however far behind: a workstream can
stay open for a long time (Daniel, 2026-12-02). On Daniel's machine every agent worktree with items was merged. No
age rule: commit dates say little about agent worktrees, and the
fixture's fixed dates would make one flaky. A repository's old worktrees become one `git.worktrees` item whose steps
are `git -C MAIN worktree remove PATH` per worktree, as text (class `manual`): removing a checkout is the person's
call, and git refuses a dirty one (the step says to look first). For a worktree with submodules, which git also
refuses, the step is `--force` only when every checked-out submodule is clean and every submodule git dir under the
worktree's admin dir holds no commit that is on no remote (from any ref or reflog), and otherwise says why not ([tiers note](tiers.md) §6.1, D17). The worktrees' own items stay, with their ids, and
carry `folded_into`; they are not listed or counted on their own.

Through 0.12.0 only a worktree with items could be old, so that only those paid for the merged test; a clean landed
worktree whose branch has an upstream produced nothing and stayed out of view (four of them on 2026-12-16), while
one without an upstream was reported twice, as unpushed (`push -u`) and as old (a real worktree: one
commit of its own, merged by a merge commit). Since then every worktree under the rule is tested (grove backlog
item 2, 2026-12-16), and an old worktree's branch with no upstream is not `git.unpushed`: its commits are on the
default branch, so the one item about it is the cleanup.

*Landed, not just behind.* An ancestor that is behind is not enough: `wt new` makes a worktree from `origin/main`
with no upstream, and once `main` moves on and is fetched, a worktree with no commits of its own is an ancestor and
behind, though an agent may still be reading there (0.12.0 folded such a worktree too, through its "no upstream"
item). So `HEAD` must also be off the default branch's first-parent history: a fresh worktree sits on it, and a
branch merged by a merge commit is the merge's second parent, off it. A branch merged by fast-forward sits on it
too and cannot be told from a fresh one, so it is not old: its items stay, unfolded, and a clean one is out of view
as it was before. That is rare here: most of the last 50 commits on `main` in the repositories checked were merges
(independent review of this change, 2026-12-16). A squash or rebase merge leaves
`HEAD` no ancestor at all, so it is not detected either, as before.

*Cost.* Per worktree under the rule, each read about 1 ms against the 6 ms of the `git status` every checkout
pays, in parallel like it: the default branch (`symbolic-ref` of the remote's `HEAD`, and up to two `rev-parse`
when it has none) and `merge-base --is-ancestor`; for an ancestor, `rev-list --first-parent --parents DEFAULT
^HEAD` (it walks only the default branch's first-parent commits since `HEAD`, fewer than the count walks; 1.1-1.6
ms in grove's repository, its whole history included) and `rev-list --count`; for a landed one, the submodule check
of [tiers note](tiers.md) §6.1 (a walk of the admin dir's `modules/`, and reads per submodule git dir it finds).

*Not done: skipping a worktree with a live pot run.* The runs are read on another thread at the same time as git,
and the rule above already keeps a worktree with no landed commits out; a worktree whose commits were merged while
its run is still live is listed, and its step is text grove never runs.

**Scratch runs are hidden.** A `run.*` item whose workspace is under `/tmp`, `/var/tmp` or `$TMPDIR`, outside the
home directory, and no checkout grove knows is hidden by default, as if dismissed (`"how": "scratch"`); `--all`
and the dashboard's `a` show it. It is a rule, not an entry in `hidden.json`. The `git.*` items of a worktree (not a
main checkout) under such a directory, outside home, are hidden the same way and not folded: a job made it and
removes it ([tiers note](tiers.md) §6.2, D18).

**Exit 10 means needs you.** `grove inbox` exits 10 when an item in the needs-you tier is visible; housekeeping
alone exits 0, so an agent's or a script's check is not set off by a dirty checkout (Daniel, 2026-12-02; this
narrows Decision 6).

## 13. Verbs, the detail pane and item menus (G2.1, slice 2)

Daniel's first look at 0.5.0 (2026-12-01): an item's "next" was unclear and the content pane hard to read. He took
the lead's proposals (2026-12-01/02):

- **A verb per item.** The list shows what Enter does (`Push`, `Fast-forward`, `Review run`, `Grant`, `Upgrade
  pin`, `Switch`, `Prepare release`, `Sign plan`, `Land plan`, `Open PR`, `Open CI`, `Clean up`) where it showed
  the kind; the class stays as a short tag at the right edge (and becomes a color in slice 3). `grove inbox`,
  `grove show` and the dashboard say the same verb, and `grove/1` grows a `verb` field. The verb is a function of
  the kind (`inbox::words::verb`), like the tier.
- **A plain sentence.** Every item has a `sentence`: what happened and what you would do ("2 commits on main are
  not on origin/main yet. Push them."), derived from the kind and the facts (`inbox::words::sentence`), so it never
  says more than grove read.
- **The detail pane leads with the sentence and the command.** The verb and title, the sentence, then the steps as
  one bold block, `cd DIR` on a line of its own and the argv after it, broken between words with ` \` when it is
  long (never inside a quoted word); then the class, where it runs, when it ends, and the alternatives. Ids, revs,
  SHA-256s and the facts are details, behind `i`. `grove show` prints the lead, then the alternatives and the
  details: a command is one item in full.
- **Item menus.** `.` on an item lists Enter's action and the item's `alternatives`: other things to do with it,
  drawn from the commands of the tool that owns the fact. A producer assigns each its class, exactly as for `next`,
  so a menu adds no new rule: choosing one is Enter on it (read and local at once, the others a fresh `y`), and
  `grove do ITEM --alt KEY` is the CLI's form. There is no free-form prompt and no `grove pot …` pass-through.

  | kind | alternatives (key: argv, class) |
  |---|---|
  | `run.review` | `show`: `pot review ID` (read); `log`: `pot runs ID` (read); `discard`: `pot review ID --discard` (local) |
  | `run.stopped` | `log`: `pot runs ID` (read) |
  | `run.review`, `run.stopped` with a Rex pane | also `pane`: `rex focus -s BLOCK BLOCK` (read), §17 |
  | `git.unpushed`, `git.behind` with an upstream | `log`: `git -C PATH log --oneline` of the commits ahead or behind (read) |
  | `git.dirty` | `status`: `git -C PATH status` (read): a dirty checkout had nothing to run |
  | `pin.behind` pinned by tuteur | `status`: `tuteur status -C PATH` (read) |
  | `release.unreleased` | `log`: `git -C PATH log --oneline vX.Y.Z..origin/main` (read) |

  pot has no "accept": taking a fetched run's commits is git's (`git merge pot-ID`), which `pot review --fetch`
  prints. Pull requests gain Land in this slice's second part.
- **`grove --help` in sections:** daily (`grove`, `inbox`, `show`, `do`, `log`), look (`ls`, `status`, `forge`,
  `rollout`, `here`, `open`), hide (`snooze`, `dismiss`, `unhide`) and other (`sync`, `config`). Names unchanged:
  renames wait for more use. clap lists subcommands under one heading, so the sections are drawn into the help
  template from each command's own `about`; a test checks that every command is in exactly one section.

## 14. Land, Land and tag, the missing credential (G2.1, slice 2)

Daniel dropped agent-filed requests and the lander (2026-12-02): an agent's pull request is its request, and Land is
plain git. The owner of a fact publishes its command: grove derives only plain git ones, and runs tuteur's tag
steps as tuteur prints them. grove never calls a forge's write API.

- **Land** on a `forge.pr` that is yours or an agent's (`agent/*`), not a draft, in a repository checked out here:
  `git -C REPO fetch REMOTE` (local), then `git -C REPO push REMOTE SHA:refs/heads/BASE` (push, a fresh `y`), pinned
  to the head SHA grove read from the forge. git refuses a push that is not a fast-forward, so Land never rewrites
  the base branch, and a head that moved since is not what lands. The forge marks the pull request merged when its
  commit reaches the base branch; the item says so.
- **What the item shows** (its `land` fact, read locally as of the last fetch, so exact for the SHA that lands):
  CI at the head (from the forge); whether the head is a fast-forward of the base (`git merge-base --is-ancestor`);
  and the authority paths it touches (`AGENTS.md`, `CLAUDE.md`, `.claude/`, `.pi/`, `.github/`, `.forgejo/`, and
  `grants.json` and `allowed_signers` in any directory since reserved steps §1.1, from
  `git diff --name-only BASE...SHA`). Both are unknown until a fetch brings the head. grove reads them with git, not
  with a forge request for the pull request's files: it costs no rate budget, and it is the commit that lands.
- **Enter's action.** Land is the verb (and Enter) when CI is green at the head, it is a fast-forward and it touches
  no authority path. Otherwise Enter opens the pull request and Land waits in the `.` menu, a deliberate choice. A
  head that is not a fast-forward offers no Land: rebasing is the agent's work.
- **Several at once.** `m` marks pull requests in the dashboard; Enter lands the marked ones after one `y`, one
  push each, in order; `grove do A B --alt land` is the CLI's form. Only Lands and Merges go together (reserved steps §1.4): every other confirm
  class still runs alone.
- **Land and tag** on `agent/release-X.Y.Z`: grove runs `tuteur release check -C REPO --json X.Y.Z SHA` (read only)
  when it derives the item. tuteur owns the contract, `release-check/1` (its `contracts/release-check-1.md`; schema
  and golden fixtures copied into `tests/contracts/`), and grove reads it as it is: `version` 1, `commit` must be
  the SHA asked about, `result` `pass`, `fail` or `unknown`, the `rules` that neither pass nor skip (their `status`
  and `reason`) as the reasons, and `next`, steps of `{class, cwd, argv}`, only when `result` is `pass`. Then the
  item's steps are Land, `tuteur release check -C REPO X.Y.Z SHA` again (it exits 0 only when ready, so a failure
  stops before any tag), then tuteur's `next` as published: `git tag -s -m MSG vX.Y.Z SHA` (`sign`), `git tag -v
  vX.Y.Z` (`read`: a tag made with the wrong key stops here, before it is public), `git push origin
  refs/tags/vX.Y.Z` (`push`) and `tuteur release verify -C REPO --json vX.Y.Z` (`read`), each in tuteur's
  `cwd`. The item's class is `sign` and its `y` covers the whole sequence. Without the check (no tuteur, or a
  tuteur without `release check`), or with another result, the item says why and offers Land alone. A step with a
  class grove does not know, or a relative `cwd`, is text for a person and never runs.
- **The signing key** (potting-shed task release-tags-yubikey): when the ssh agent holds a security key (`ssh-add -L` lists an
  `sk-ssh-ed25519@openssh.com` key: a YubiKey, here or forwarded with `ssh -A`), grove signs the tag with it by
  adding `-c gpg.format=ssh -c user.signingkey=key::KEY` after `git` in tuteur's `git tag -s` step (the step whose git
  subcommand is `tag`), shown as it runs. Otherwise
  git's signing key signs (the routine key, `git config user.signingkey`). The item's `signer` says which, and the
  confirm dialog repeats it ("signed with the person key: …", "signed with git's signing key (~/.ssh/…): no
  security key in your ssh agent, so the routine key"). Both stay release signers; nothing traps the phone, which
  has no YubiKey.
- **`forge.credential`** (`credential:HOST:FORGE`, needs you, class `manual`): a forge's credential command is not
  configured, not on `PATH`, or fails (a missing file). Its steps make a read token (Forgejo: the forge's
  `/user/settings/applications`, scopes `read:repository`, `read:issue`, `read:user`, forge note §9; GitHub: `gh
  auth login`, or a fine-grained token with read access when the credential is a file) and save it without echoing
  it: `mkdir -p DIR; (umask 077; read -rs t; printf '%s\n' "$t" > PATH)`. The failure is kept in the forge cache
  (never a token: there is none), so the dashboard's cached reads show it too. It ends when the command prints a
  token.
- **The release version** counts from the latest signed release (the one the title names), never the highest
  version tag, and only the newest (first) `CHANGELOG.md` section can name it: tuteur's history holds graft's
  `v2.x` tags, and its changelog graft's sections, below its own `v0.4.1`, and grove proposed `2.22.0`.


## 15. Color, `[theme]` and the mouse (G2.1, slice 3)

Daniel's first look (2026-12-01): color would help, and the dashboard should know the mouse. He decided:

- **The terminal's 16 ANSI colors by default**, so the dashboard inherits the terminal's theme (Gruvbox Dark in
  his iTerm2, fzf and starship) or any other. Color is used by **role**, sparingly: `failure` (red CI, ✗, a failed
  refresh), `warning` (CI pending, unreadable sources, `not run`), `ok` (green CI, ✓), `dim` (housekeeping lines,
  hidden items, ages, hints), `accent` (the title, the group headings, the key bar's keys), `selection` (the
  selected row), and one per class (`class.read` … `class.manual`): the class tag that slice 2 kept at the right
  edge becomes a color. ANSI has no orange, so sign and merge are magenta, merge bold; push and host yellow; manual
  cyan (Daniel, 2026-12-02: most of what needs him by hand is manual, so it should not be plain).
- **A CI mark before a pull request's title** (Daniel, 2026-12-02): on platform-vm the titles were cut before
  their `CI …` part. `forge.pr` rows show one character from the `pull` fact's CI state, ✓ success, ✗ failure, •
  pending, · none or unknown, and `forge.ci` rows ✗; colored by role in the dashboard (ok, failure, warning, dim),
  plain in `grove inbox` (`inbox::ci_mark`, `inbox::list_title`). The JSON is unchanged: the state is already in
  the `pull` fact.
- **`[theme]` in grove.toml** maps each role to a paint: a color name or `#rrggbb`, `on COLOR`, and `bold`, `dim`,
  `italic`, `underline`, `reverse` (`theme` module; [config reference](../reference/config.md#theme), with an
  exact Gruvbox example). Unknown keys and words are config errors with their line, like any other key. The theme
  rides on the derived inbox (not in `grove/1`), so a committed change shows on the next refresh.
- **`NO_COLOR`** (any non-empty value) and `TERM=dumb` draw no color and ignore the theme; the plain look is the
  dashboard as before: bold headings, dim hints, a reversed selection marked `▸`, the same text. The render
  snapshots compare text, so they hold in both looks; style tests check the roles' colors, a theme's hex values and
  that `NO_COLOR` leaves no color in the buffer, and the pty test checks the escapes a real terminal gets.
- **No `--color` flag.** The dashboard opens only for `grove` with no arguments at all, so a global flag would not
  reach it without changing that rule; `NO_COLOR` covers turning color off. The CLI's human output stays colorless
  (its transcripts run without a tty either way).
- **The mouse** (crossterm's mouse capture, on while the dashboard is up and released with raw mode and the
  alternate screen on every way out, while a step runs too): a click selects a row, a double click (two within
  400 ms on the same row) is Enter, a click on a housekeeping line opens or closes it, the wheel moves the selection
  over the list and scrolls the detail pane's text (the scroll is kept per row: another row starts at its top), and
  a click on a key in the key bar is that key (`tui::mouse` turns it into the key event). A click is never a `y`:
  while a dialog, menu or prompt is open the mouse does nothing. Capture stops a plain drag from selecting text;
  Option-drag (iTerm2) or Shift-drag (most terminals, tmux) still does, and `c` copies the command.

## 16. The list in columns (G2.1, slice 4)

Daniel, 2026-12-02: in the two-column dashboard the list's rows were clipped. At his 170-column terminal the list
had about 83 columns, and each row spent them on `  `, a verb padded to 17, the CI mark and a title that repeated
facts (`homelab #25: docs(monarch): plan a read-only … (yours, CI success)`) before the class tag. Modeled on
gh-dash, lazygit and k9s, he decided:

- **Rows are columns**: the verb's short form, whose a pull request is, the repository, the reference, the CI mark,
  the title last, and the class tag at the right edge. `inbox::row::cells` derives them from the title and the
  facts alone, like the verb and the sentence (§13), and the title loses what a column says: the repository, `#N`,
  the CI state, whose it is, the branch, the run (`pot run ID`). A column no listed row fills is left out; the
  repository is cut at 16 characters and the reference at 10, with `…`. The CI mark of §15 moves into its column.
- **Short verbs** (`inbox::words::WORDS`): one word of at most six characters, `Push`, `Sync` (Fast-forward),
  `Look` (See changes), `Clean`, `Review`, `Grant`, `Bump` (Upgrade pin), `Switch`, `Report`, `Fix`, `Prep`,
  `Sign`, `Land` (Land plan, Land), `Tag` (Land and tag), `Open` (Open PR, Open CI), `Token` (Add token), `Task`
  (Read task). The full
  verb stays in the detail pane, the status line, the menu, `grove show` and `grove inbox`.
- **Whose**, one character: `●` yours, `◆` an agent's, `!` asks your review, from the `pull` fact; its words leave
  the title. Only pull requests have one.
- **The reference**: `#N` for a pull request, the branch for a checkout's item or a red branch, the run for a pot
  run, the host for a host or doctor item, the forge for a missing credential. A plan has neither repository nor
  reference, and its title (`plan ID: unsigned, expires …`) starts in the repository's column.
- **The status line**, above the key bar, is the selected row in full (Daniel, 2026-12-02): `▸`, its repository
  and reference in the selection's style, so it reads as the selected item, then its title uncut by the columns
  (`▸ homelab #25 · docs(monarch): … (yours, CI success)`; a pull request keeps the words for whose and CI), cut
  only by the screen's edge; on a housekeeping line, the repository, its summary and identity.
- **`elsewhere`** stays on the right edge only when the reference does not name the item's host already (a host's
  switch or doctor row says the host in its reference).
- **Layouts**: the list 60% and the detail pane 40% by default (the list is where the eye goes); `z` cycles to
  75/25, then to the detail pane alone (the list hidden; the keys still move its selection), then back. The title
  says the layout when it is not the default. The mouse finds rows from the same areas the screen is drawn in, so a
  click selects the row under it in every layout.
- **Narrow terminals**: below 120 columns the detail pane goes under the list, in the same proportions of the
  height. A list too narrow for every column drops, in order, the class tag, the whose column and the reference
  (then cuts the repository to 8) to keep at least 20 characters of the title.
- **What does not change**: groups and their headings, housekeeping lines (summary lines across the columns), `m`'s
  `*`, colors by role (the whose mark in the accent, the reference dim, the CI mark in its role), every key and
  mouse action. `grove/1` is unchanged: the columns are a view of fields it already has. `grove inbox` keeps the full
  verb and title, since it cuts nothing; the columns are the dashboard's answer to its width.

## 17. Threads and panes (runs/2)

pot's runs/2 says which thread a run claims (`POT_THREAD`, and Axel's id beside it) and which Rex pane it was started
from. Three things follow in the inbox, for `run.review` and `run.stopped`:

- **The thread ends the title** (`beta: pot run a1b2 in review, 2 commits · axel-trial`): a task record's file name
  without `.md`, or the text cut to 40 characters. The whole value is the fact `thread`.
- **Runs of one thread stand together**, where the newest of them is; the rest of the order is unchanged. Two runs
  are one thread when they claim the same name or, with no name, the same Axel id. It is a claim, so it orders and
  labels, and decides nothing: not the tier, the class or the `rev`.
- **`pane`, "Go to pane"**: an alternative that focuses the run's pane by its id, with Rex's own command. Rex makes the
  pane's tab the active one in its session, and fails when the pane is gone. It does not switch a Rex app that shows
  another session: grove does not know which app you are looking at.

**Not here:** running runs, which are no items (nothing needs you). A live view by thread is G2 v2's.

## 18. Read your writes (2026-12-08)

After Prepare release for tuteur and knowledge-base-kit, and after signing and landing tuteur v0.5.0 from the Rex
picker, grove kept showing the old state. Three causes: `grove do` never updated the saved inbox the picker opens
on; it read the forges from their cache (fresh for 5 minutes), so a pull request it had just landed stayed open;
and a prepared release kept its "needs you" row with a text-only "ask the lead" step. Daniel agreed all three
changes, and two things not to do.

- **Read your writes.** After a step runs (`grove do`, and the dashboard's run), grove reads again what it touched:
  the forge facts of the item's repository, and of each repository a landing plan's entries name, past the cache's
  time. That is a narrowed refresh (forge note §7): it asks only for those repositories, updates their cache entries
  and leaves the cache's refresh time alone. Then it derives the inbox again, as step 7 always did, and the saved
  inbox takes that read's items of the touched repositories in place of its own: an item that ended leaves, one that
  changed is replaced, and it records when each was read (`read_again`). The rest of the saved inbox stays as the
  last full read left it. While a full read holds `inbox.lock`, grove leaves the save to it.
- **Mark acted items.** A saved inbox, and the dashboard's forge items (as old as the cache), may predate a step.
  The picker, `grove inbox --cached` and the dashboard overlay the action log: an item whose newest run ended after
  its facts were read shows **done N ago · confirming** until a fresh read ends it, or brings it back as it really is.
  It counts a run whose every step exited 0 and that has a step above `read`: a read changes nothing, and a failed
  step may have done nothing. In `grove/1` the mark is the item's `acted` (`at`, `action`, `class`), an added field;
  it is never saved.
- **Write plan.** A prepared release's next step writes its landing plan, as the lead did by hand for tuteur
  v0.5.0 and knowledge-base-kit v3.0.2: `asst land plan OWNER/NAME#PR OWNER/NAME@vX.Y.Z --id DATE-NAME-vX.Y.Z
  --out PLANS/YYYY-MM`, class `local` (it writes a file and publishes nothing), with the pull request from the
  forge facts (the open one whose head is the prepared branch) and `PLANS` from `release.plans`. So the flow is
  Prepare release, Write plan, Sign plan, Land plan. Plans are read at `HEAD` (Decision 5), so between Write plan
  and Sign plan the item says **Commit plan** (manual: the commit is the person's). A step owned by someone else is
  labelled **Waiting on …** and kept out of "needs you": while the forge has no open pull request from the branch,
  the item is **Waiting on PR**, manual, in the housekeeping tier. Without forge facts or `release.plans`, Write plan
  is manual text with the command.
- **Not:** a shorter forge cache time (forge load and rate limits), or a full read when the picker opens (the 7-8 s
  the saved inbox was added to avoid).

## Decisions (Daniel, 2026-12-01)

Daniel took every recommendation.

1. **`pot grant` from grove** (the `run.stopped` next) is offered as a confirm-class action, class `sign`: shown,
   then a fresh `y`. It writes grants in Daniel's name, so it never runs on one key.
2. **`grove do --execute` without a tty** runs `read` and `local` items, logged as `confirmed: --execute` (for the
   lead agent and the transcript tests). Confirm classes never run without a tty.
3. **`release-prepare`** runs what a `grove.toml` key names: `[release] prepare = [ARGV with {repo} and
   {version}]`, read from the committed tree like everything else, class `push`.
4. **The signing key** is the path from `git config user.signingkey`, what `asst land --sign-tags` already uses,
   so plan and tags are signed by the same key.
5. **Plans are read** from `[release] plans = "~/src/potting-shed/notebook/records/landing"`, at that checkout's
   `HEAD` tree, and signing is allowed only when the working file equals the `HEAD` blob: Daniel signs what was
   reviewed and merged.
6. **`grove inbox` exits 10 when items are visible**, as 10 was reserved for; 3 wins over it.
7. **The `release/1` name clash:** grove calls the release flow's conventions "release conventions"; `release/1`
   stays tuteur's `release verify` contract (§11).
8. **Item handles:** `short` is the first 6 hex of SHA-256 of the id (lengthened on collision), stable everywhere.

From the forge note's decisions, this note follows decision 6 (canonical forge identity in its `pr:`, `ci:` and
`release:` ids, §2) and decision 5 (the TUI refreshes forge facts every TTL while open, §8).
