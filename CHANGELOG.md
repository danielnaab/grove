# Changelog

grove is pre-1.0: `grove/1` JSON grows by adding fields, and a minor version may add commands or config keys.

## Unreleased

### Changed

- **Reads see objects as stored**: every git command grove runs has `GIT_NO_REPLACE_OBJECTS=1`, so a
  `refs/replace/` ref cannot change what grove reads (a facts document, a commit, a tree).
- **No object is read in a partial clone with a git before 2.45**, which ignores `GIT_NO_LAZY_FETCH` and could
  fetch. grove reads `git --version` once per run; with such a git, a partial clone's branch, tree, upstream and
  facts are `unknown` ("not read: a partial clone, and git 2.44 could fetch into it (GIT_NO_LAZY_FETCH needs git
  2.45)", exit 3). Its refs and config are still read, and `grove sync` still fetches it.

### Fixed

- **Choosing between clones** (`task.review`; [tasks.md](docs/reference/cli/tasks.md)): a shallow clone that does not
  decide, with a time it can read, no longer loses quietly when no full clone shows it diverged from the winner (the
  winner's change may be past its boundary): the facts source says `NAME: shallow, cannot tell whether it is newer than
  OTHER` (exit 3). And a clone behind one that is behind another is behind that one too, so what a clone holds counts
  a change two clones back, even where no clone has both commits.

## 0.15.0

### Added

- **Repository facts, step 2: facts about a tree, from git notes** ([commit facts](docs/concepts/commit-facts.md);
  Daniel, 2026-12-24). A second `FactStore` reads git notes on the main checkout's `HEAD^{tree}` (a tree, so a merge,
  squash or rebase with the same tree keeps the result) in every `refs/notes/facts/NAME-MAJOR` and the
  remote-tracking `refs/notes/remotes/REMOTE/facts/NAME-MAJOR`: one JSON object per line, the lines of all refs of a
  name joined, identical lines once, each with the refs that held it. Each line is checked on its own: an invalid one
  is reported with its ref and line number (exit 3) and the others still count. A note over 1 MiB, refs past 64, and
  bytes past the repository's 8 MiB (shared with the tree's documents) are `unknown`; a ref name that is not
  `NAME-MAJOR` is listed as unknown, and a contract grove does not know gives no items. Reads only: grove never runs
  `git notes merge`, `add` or `append` on the read path.
- pot's **`check/1`** (a gate's result: export, kit, host, run, outcome, exit, times) and **`exports/1`** (the
  committed `exports.facts.json`: each recipe's name, params and what it `produces`) are read leniently, as data;
  nothing in either becomes a command but a recipe name or run id that matches its pattern, in a fixed template.
- **`grove status`** shows a row per notes name with a note on `HEAD^{tree}`, its local and remote-tracking refs
  joined and named; for `check/1` the row gives the newest line per export
  (`gate pass (platform-vm, run 7c1e, 2026-12-24)`) and summarizes `exports/1` (`2 recipes, 1 produces check/1`);
  **`grove facts`** prints a note's lines, parsed, with the tree, the commit and the refs that held each
  ([checks.md](docs/reference/cli/checks.md)).
- **`grove sync`** fetches facts notes beside branches with the refspec
  `+refs/notes/facts/*:refs/notes/remotes/REMOTE/facts/*` given on the command line, never by editing a
  repository's config; local `refs/notes/facts/*` are never touched ([sync.md](docs/reference/cli/sync.md)).
- Three inbox kinds ([inbox](docs/concepts/inbox.md) §2), in a new `checks` group:
  - **`check.failed`** (needs you): the newest line for an export on `HEAD^{tree}` failed. Its step is
    `pot runs RUN` when the run was on this host, else manual; no step when the run id or host fails its pattern.
  - **`check.unrun`** (housekeeping): an export that produces `check/1`, with no required param lacking a default,
    has no line for this tree, and no `check/1` note is unread nor refs past the 64-ref cap. Its step is
    `pot dispatch --recipe NAME --params {}` (local; pot 0.15.0 or later).
  - **`facts.unpushed`** (housekeeping): a checkout's local facts notes ref has commits that the remote-tracking ref of
    `main`'s upstream's remote lacks. Its steps are `git notes merge -s cat_sort_uniq` when the remote moved too
    (local), then `git -c remote.REMOTE.fetch=… push REMOTE refs/notes/facts/X:refs/notes/facts/X` (push), which
    moves the remote-tracking ref so the item ends at once.
  On a production repository, `check.unrun` and `facts.unpushed` are shown but never run.
- `grove/1` (added fields): `grove facts --json` documents gain `tree`, `held_by` and `problems`, and the facts
  summary `N partial`; the inbox's verbs "See failed run", "Run check" and "Push notes" (dashboard: `Failed`, `Check`,
  `Notes`) and the housekeeping counts "checks not run" and "unpushed notes ref(s)"; `grove sync`'s `updated` list
  includes `notes/remotes/REMOTE/facts/*`. The inbox's `facts` source also fails (exit 3) on an unreadable note,
  `exports/1` document or notes refs.

## 0.14.0

### Added

- **Repository facts, step 1** ([repository facts](docs/concepts/repository-facts.md); Daniel, 2026-12-23). A
  repository can contribute data of its own: a JSON document whose file name ends in `.facts.json`, a regular file
  committed at any depth of its main checkout's `HEAD` tree (a symlink or submodule of that name is skipped), under
  a contract (`{"contract": "NAME/MAJOR", "producer": …}`). grove finds them with `git ls-tree` and reads them with
  `git cat-file blob`, both reads, with no `grove.toml` line and no cache; production repositories are read too,
  worktrees and working trees are not. A document over 1 MiB is not read, nor are a repository's documents past 64
  or past 8 MiB in all (sized before reading; each is `unknown`). One that is not JSON (every value is checked:
  numbers out of range, lone surrogates, invalid UTF-8, 128 levels of nesting or more, whatever the contract), has no
  `contract`, or fails the shape of a contract grove knows is `unknown` with the reason, and the command exits 3; a
  contract grove does not know is listed and gives no items. The reader is a `FactStore` keyed by (repository,
  commit, contract), so step 2's git notes can be added without changing callers.
- **`grove status`** has a **facts** section: each document's path, contract, producer, and for `tasks/1` a summary
  (`3 active, 2 to review`).
- **`grove facts [ADDRESS] [--contract NAME/MAJOR] [--json]`** prints the documents themselves, each with its
  `source` (`facts:PATH`), `observed_at` and commit ([facts.md](docs/reference/cli/facts.md)); `--contract` keeps
  documents whose contract cannot be told, so an unreadable one is never hidden.
- **`task.review`**: notebook-kit's `tasks/1` turns into inbox items ([tasks.md](docs/reference/cli/tasks.md)). One
  per active task whose `surface_on` (worked out by the kit: the earlier of `review_on` and `due`) is on or before
  today, the host's local date; grove never reads frontmatter. Id `task:REPO_ID:PATH`; it is new again when the
  task's `surface_on`, `status` or `updated` changes. Needs you; its step prints the task (`git -C CHECKOUT show
  HEAD:PATH --`, read; the `--` so a file named `HEAD:…` cannot make it ambiguous). Nothing in a document becomes a
  command: the step is a fixed template, and the task's path is used only when it is a file in the commit's tree;
  when it is not, the item has nothing to run. The items are in a group of their own, `tasks` (`2 need you: 2
  tasks`), the most overdue first. Two clones of one repository give one item per task, path order only breaking ties: a
  clone behind another never decides, nor an unborn one over one with a commit, and of the rest (diverged, or not known
  to be behind one another) the one whose facts documents changed last, so a stale one cannot bring back a re-dated task
  (an unreadable clone `HEAD` is partial, and so is a shallow or treeless clone that did not decide and whose time
  cannot be told).
- **The inbox's `facts` source**: any unreadable facts document (in each repository's deciding checkout) makes the
  inbox partial, exit 3, as in `grove status` and `grove facts`: `? facts: NAME: PATH: reason`, `NAME: N documents
  not read (reason)` for several with one kind of reason (a JSON error's line and column aside), `NAME: HEAD
  unreadable` for a clone left out, `NAME: shallow, cannot tell whether it is newer than OTHER` and `NAME: history
  unreadable, cannot tell whether it is newer than OTHER` for clones that could not be compared.
- `grove/1` (added fields): `grove status --json`'s `facts`; the inbox's `sources.facts`; the `task.review` item's
  facts (`task`, `title`, `status`, `updated`, `review_on`, `due`, `surface_on`, `commit`, `path`, `tree_path`;
  and `overdue_days`, from the local date). An item's `at` can now be a date (`YYYY-MM-DD`, a `task.review`'s
  `surface_on`) as well as a time.
- The dashboard's short verb for `task.review` is `Task` ("Read task").

### Changed

- **No git read lazily fetches** (git 2.44 or later). Every git command grove runs has `GIT_NO_LAZY_FETCH=1`: in
  a partial clone, an object it does not have is an error (so a fact is `unknown`), never a fetch that reaches the
  network and writes packs into the repository. `grove sync`'s `git fetch` runs with it too and still fetches (it
  brings what the remote sends, by the clone's own filter); only a fetch of objects behind it is ruled out.
- **grove's pathspecs ignore the environment's**: every git command grove runs drops `GIT_LITERAL_PATHSPECS`,
  `GIT_GLOB_PATHSPECS`, `GIT_NOGLOB_PATHSPECS` and `GIT_ICASE_PATHSPECS`.

### Tests

- notebook-kit's `tasks/1` schema and fixtures (8017758) in `tests/contracts/`; a facts world
  (`world.sh DIR facts`) with today pinned by `GROVE_TEST_TODAY`, which only the `test-hooks` feature reads.

## 0.13.0

### Added

- **Upgrade pull requests reach the inbox** ([tiers note](docs/concepts/tiers.md) §2.4; Daniel, 2026-12-16). An
  open pull request whose head is tuteur's upgrade branch, `patterns/upgrade`, is a `forge.pr` item whoever opened
  it (`… (an upgrade bot's, CI success)`), in the `agents` tier unless it requests your review. Before, the weekly
  upgrade pull requests were in no tier: thirteen sat open and green while `grove inbox` said nothing needed you.
  It is a merge candidate; its merge is a person's (why `an upgrade bot's pull request`), offered as Merge as
  before. `grove forge` notes it `upgrade`.
- **Pins fold under an open upgrade.** The repository's `pin.behind` items for patterns and tuteur's own pin that
  are behind and pinned at a tag carry `folded_into`, the upgrade pull request's id, and leave housekeeping; the
  pull request gains a `pins` fact and says how many are folded under it; its agents line reads `app  1 upgrade ·
  1 pin behind`. A pin at a bare commit or off release stays housekeeping (`tuteur upgrade` leaves it alone).
  Flake inputs do not fold: the ones tuteur moves besides its own follow a branch, to its newest signed commit,
  not to a release. Which pins the branch moves is not read: a pin the upgrade held back folds too.
- **`[inbox] upgrade_branches`** in grove.toml (Daniel, 2026-12-17): other upgrade bots' head branches, added to
  tuteur's built-in `patterns/upgrade`. Their pull requests are upgrades too, for agents, and fold no pins.
  `grove config check` rejects a value that is no git branch name, `patterns/upgrade` itself, and `agent/*`.
- `grove/1` (added fields): the `pull` fact's and `grove forge --json`'s `upgrade`; a `forge.pr`'s `pins` fact.

### Fixed

- **A clean landed worktree is in view.** A worktree (not the main checkout, nor one under a temporary directory)
  whose work landed is old, and listed in its repository's `git.worktrees` item, even with no item of its own;
  before, only a worktree with items was tested, so a clean one with an upstream was out of view. The cleanup item
  now ends when the repository has no old worktree.
- **Landed means merged by a merge commit.** A worktree is old only when its `HEAD` is an ancestor of the default
  branch, behind it, and off its first-parent history. A worktree with no commits of its own, made from
  `origin/main` and left behind when `main` moved on, is no longer old (0.12.0 offered to remove it through its
  "no upstream" item, while an agent might still be reading there). A branch merged by fast-forward is not told
  apart from such a worktree and is not old either; squash and rebase merges are not detected, as before. Each
  worktree pays about two reads of 1 ms, and an ancestor two more ([inbox note](docs/concepts/inbox.md) §12).
- **A landed worktree is not also unpushed.** An old worktree's branch with no upstream no longer gives a
  `git.unpushed` item (`push -u`) folded into the cleanup: its commits are on the default branch, so the
  cleanup is the one item about it.

## 0.12.0

### Added

- **Who acts first: the `agents` and `elsewhere` tiers** ([tiers note](docs/concepts/tiers.md) §1-3, §7; Daniel
  accepted D1-D18, 2026-12-12). An item's `tier` is now one of four, decided by `inbox::tier::of` from its kind,
  verb, the facts grove already reads and where it runs, the same in every view. **`agents`**: `release.unreleased`
  (preparing a release is the lead's; Sign plan stays yours), `forge.ci` (red CI is an agent's to fix), and an
  agent's pull request whose next step is the agent's (a draft, CI pending or red, not mergeable, a release branch
  that needs a rebase, or one an agent may merge; a repository that allows no merge commits keeps it yours). **`elsewhere`**: every item that runs on another host, decided
  first; on that host it is listed in full. Both are folded like housekeeping: one line per repository
  (`kit  1 release`) or per host (`mac  1 switch · 1 report · 1 doctor`), in `grove inbox` and the dashboard.
- **Exit 11** (for agents): `grove inbox` and `grove watch --once` exit 11 when no item that needs you is visible
  and an item for agents is. Precedence 3 > 10 > 11 > 0. `grove do` never exits 11.
- `grove inbox --tier TIER` lists one tier in full (`needs_you`, `agents`, `elsewhere`, `housekeeping`);
  `--housekeeping` stays, as `--tier housekeeping`.
- `grove/1` (added fields): `tier` values `agents` and `elsewhere`; `summary.agents`; top-level `agents` and
  `elsewhere` lines (`elsewhere`'s have `host` instead of `repo`); `grove watch --json` lines gain `agents` and
  `elsewhere`, and `inbox` the value `agents`.
- Plan items have a `settled` fact, `[{ entry, state }]`, each entry and its state (`done`, `closed`, `taken`,
  `open`, `unknown`), so a plan that stays says which entries keep it. `grove show` prints it as `ENTRY: STATE; …`.
- **Old worktrees with submodules** ([tiers note](docs/concepts/tiers.md) §6.1, D17). git refuses `git worktree
  remove` for a worktree with submodules, and `--force` deletes the worktree's admin dir with every submodule git
  dir under it. A `git.worktrees` item now checks, with reads only, every git dir under that admin dir's `modules/`
  (found by walking it, not from the index): no worktrees of its own, a readable or unborn `HEAD`, and no commit
  that a branch, tag, note, stash, other ref or reflog reaches and no remote-tracking branch does (anything there that
  is no git dir grove can read, such as a failed clone, fails too); and that each
  checked-out submodule is clean. When at least one such git dir exists, every check passes and the worktree is
  clean, the step is `git -C MAIN worktree remove --force PATH (N submodules: each clean, every commit on a
  remote)`; otherwise it is the plain step, with the first reason. It stays manual text. Each `worktrees` entry
  gains `submodules` (`count`, `git_dirs`, `unclean`, `unpublished`) and `force`, and the item's `rev` holds
  `force`.
- **Worktrees under a temporary directory** (§6.2, D18): the `git.*` items of a worktree, not a main checkout, under
  `/tmp`, `/var/tmp` or `$TMPDIR`, outside home (a sync job's), are hidden by default as scratch (`"how": "scratch"`,
  counted in `hidden.scratch`; `--all` shows them), and such a worktree is not folded into a `git.worktrees` item.
  `git.unpushed`, `git.behind` and `git.dirty` gain a `checkout` fact, `{ path, main }`.

### Changed

- **A pull request `grove do` merged or landed ends at once** ([tiers](docs/concepts/tiers.md) §5, D16). After the
  steps of a Merge, Land or Land and tag (and each `merge` entry of a landing plan's Land) exit 0, grove reads that
  pull request by number past the cache, and records a closed one in the forge cache. A merged one's record outranks
  an open list the forge sent before it, a GitHub 304 included, so the item leaves `grove do`'s answer, the saved
  inbox, the dashboard and every later read of the cache; a list fetched after it decides again (it drops the record,
  or shows a reopened pull request), and a record is kept a day at most. A landed pull request the forge still has
  open is read twice more, 1 s and 2 s later, then `grove do` says `landed; the forge has not marked it merged yet`
  and the saved inbox keeps it marked done and confirming; a read that fails says why, with `try: grove forge
  --refresh`. `grove do --json` results gain `reread`.
- **Read your writes waits for a read that began after the write.** When another grove's refresh holds the forge
  cache's lock while `grove do` reads again, its facts are taken only if it started after the steps ended;
  otherwise `grove do` refreshes the repositories itself, instead of serving a list from before the merge.
- **A superseded landing plan ends** ([tiers note](docs/concepts/tiers.md) §4, D14-D15, Daniel 2026-12-12). A plan
  item (`plan.sign` or `plan.land`), signed, unsigned or expired, ends when every entry it would land is settled,
  whoever settled it: a merge entry whose head is on its base (`done`) or whose pull request the forge no longer
  lists as open (`closed`: merged at another head after a rebase, or closed), a tag entry whose signed tag names its
  commit (`done`) or that names another commit or is unsigned (`taken`: tags never move). An `open` or `unknown`
  entry keeps the plan, so without the forge's pull requests a plan whose pull request was closed stays. The evidence
  plan, 2026-12-10-grove-v0.11.0, whose head was rebased and whose tag a second plan landed at another commit, ends.
  A pull request missing from a list read before the plan was written (the cache, a failed refresh) is `unknown`,
  not `closed`; badly formed entries are `unknown`.
- `release.unreleased` no longer waits on a plan that ended because every entry is settled.
- With only items for agents visible, `grove watch` and the dashboard report `idle`, titled `grove: nothing needs
  you · N for agents`: a watcher reads `blocked` only for a person. The dashboard's title counts `for agents` and
  `elsewhere` beside `need you` and `housekeeping`, and leaves out a folded tier with none.
- Another host's items no longer count as needs you (`summary.needs_you`, exit 10, `blocked`): `summary.elsewhere`
  counts them.
- `grove show` says who acts first on its class line (`· for agents`, `· on HOST`).
- A saved inbox's tiers are decided again when it is read, so one saved by an older grove shows the new tiers.
- The Rex module accepts `grove inbox`'s exit 11, and its picker lists what needs you first (an item with no or an
  unknown tier counts as needing you), then items for agents (marked `for agents`), another host's, and
  housekeeping; with nothing needing you its first row counts the other tiers.

## 0.11.0

### Added

- **The dashboard writes the inbox as the terminal's program status** (OSC 7501, `id=grove-dashboard`), as `grove
  watch` does: `blocked` while something in the needs-you tier is visible, `idle` when nothing is, `error` when the
  inbox could not be read or stayed partial. A dashboard left open in a Rex tab marks the tab and its session when
  something needs you, so one dashboard does what a watcher in each session did, with the actions beside it. The
  record is cleared when the dashboard ends. `grove watch` judges the inbox the same way (shared code, no change in
  what it reports).
- **Merge on pull requests** (reserved-steps note §1, decisions 1-5, Daniel 2026-12-09). A green pull request that is
  yours to merge offers **Merge** (class `merge`, a fresh `y`) through the forge's own tool, always with a merge
  commit and never deleting the branch: on GitHub `gh pr merge N --repo HOST/OWNER/NAME --merge
  --match-head-commit SHA`; on Forgejo `fj pr merge` bracketed by grove's read checks `grove forge PATH --pr N
  --expect-head SHA` and `--expect-merged SHA`, since fj has no head guard. Whose merge it is (`merger`: `you` or
  `agent`, with reasons) is derived from the forge's branch protection (required approvals, the merge whitelist) and
  the authority paths the head touches; an unreadable protection, or rules none of which matches the base (exact
  name, else a glob), makes it yours. Merge is Enter's action when it is
  yours, ready and touches no authority path, with Land in the menu; otherwise it waits in the menu, or the item asks
  for your approval in the browser first. Only merge candidates (yours, an agent's or asking your review, no draft,
  CI `success`) cost the extra reads. See [Merge](docs/reference/cli/merge.md).
- **`grove forge ADDRESS --pr N --expect-head SHA | --expect-merged SHA`**: one pull request read now, past the
  cache; exit 0 as expected, 10 not, 1 unreadable.
- `grove do` reads a merging item's forge facts again past the cache before it shows anything, and shows a `merges`
  block. Several marked pull requests run their Merges and Lands under one `y` (`grove do A B`, `--alt merge`), each
  re-derived just before its steps; one that changed is skipped and reported. When that re-read fails, the merge
  runs nothing (exit 10, with the reason): the cache's facts are not shown as current.
- **Agent markers refuse confirm classes.** `grove do` and the dashboard refuse `push`, `sign`, `merge` and `host`
  steps (exit 10) when `CLAUDECODE`, `CODEX_SANDBOX`, `POT` or `POT_POLICY` is set, as homelab's `pot-runner-grant`
  does. A guard against an agent giving the `y`, not a boundary; a Rex pane starts without them.
- **The `y` is read from `/dev/tty`**, never from stdin: `grove do` asks only when stdin is a terminal and `/dev/tty`
  opens (else exit 10), and the dashboard starts only with both. A guard, not a boundary: what feeds the terminal
  itself, such as `script(1)`'s input, still answers.
- **Asks: a queue agents can add to** (`docs/concepts/reserved-steps.md` §3, Decisions 8-11). `grove ask add [FILE |
  -]` validates a `grove-ask/1` ask (grove's own contract, `contracts/grove-ask-1.schema.json`) and files it in
  grove's state (`asks/`, `0700`/`0600`, under `asks.lock`); `grove ask list [--all]`, `grove ask status ID` and
  `grove ask rm ID [--why TEXT]` (withdrawn by an agent, declined by you). Each open ask is an inbox item, kind
  `ask`, verb Do, run with `grove do` like any other:
  - every step runs with class `max(declared, push)`, so an ask always needs a fresh `y` on a terminal;
  - `argv[0]` is resolved to an absolute path once, and that argv is what `grove do` shows (one argument per line)
    and runs; before each step grove checks the ask is still on file at the rev shown;
  - `ends_when` is a logged run, another item's end or a path's `stat`, never a command;
  - at most 10 open asks, 5 steps each, expiring within 7 days; titles and whys with control characters or bidi
    overrides, secret-looking strings, other hosts and production `cwd`s are rejected;
  - inside a pot run (`POT_POLICY` set) `grove ask add` refuses;
  - grove refuses untrusted ask files (Daniel, 2026-12-10): an ask file, or the `asks/` directory, not owned by the
    running user or group- or world-writable is never offered, and every read re-applies the add-time checks
    (slug, fields, secrets, production `cwd`, limits). `grove ask list` and the inbox's `asks` source show a refused
    file with its path and the reason, never its contents;
  - nothing an agent wrote reaches a dialog raw: text is shown as ASCII with `\u{HEX}` escapes, argv and cwd with
    anything outside printable ASCII in `$'…'` form and the step flagged, a literal `~` quoted; size limits (64 argv
    words of 1024 bytes, 8 `requested_by` keys) and the dashboard's confirm dialog offers no `y` when it cannot show
    every line; on read, `filed.at` may not be in the future and `expires` must be within 7 days of now; `grove ask
    rm` refuses inside a pot run (review of #51);
  - an ask's steps show literally everywhere (`grove show`, `grove inbox`'s `next:`, the dashboard's copy and
    history, `grove log`), as in its dialog.
- The dashboard's confirm dialogs wrap their lines by hand and count the rows exactly: when every line does not
  fit, the dialog says how many are hidden and `y` runs nothing (before, long words could push the question off the
  dialog unseen).
- Shown commands write a word holding a control character or a bidi control in `$'…'` form, escaped, for every
  item.

- **Runner grants: `runner.stopped`** (reserved-steps note §2, Decisions 6 and 7). A pot runner's stops were
  invisible to grove, since the runner's state is in its own `0700` home: on 2026-11-30 flexion-assistant's meeting
  agents stopped every 15 minutes after a kit pin move until a manual grant. grove now reads the status file the
  runner's host publishes (`pot-runner-status/1`, homelab's contract), named in grove.toml as
  `[hosts.HOST.runners.NAME] status = PATH`, and offers **Grant** for each repository whose runner stopped for a
  grant: `pot-runner-grant grant NAME --from CHECKOUT --commit SHA` (homelab's wrapper), class `sign`, built from
  grove's own checkout and its `HEAD`. Only a status root alone could write is trusted (a regular file, not a
  symlink, owned by root, not writable by group or others), and the status's text is escaped in the title. A
  missing, untrusted, unparsable, hour-old or future status makes the new `runner` source unknown (exit 3). See
  `docs/reference/cli/runner.md`.

### Changed

- **Authority paths** include `grants.json` and `allowed_signers` in any directory, for Land as for Merge.
- **`grove inbox` says how old the forges' facts are**: `forge read 2m ago (grove forge --refresh reads it again)`
  under the summary, as the dashboard's title does. They come from the cache while it is fresh (5 minutes), so a
  pull request merged outside grove in that time is still listed (homelab #118 on 2026-12-09); the line says so and
  what reads them again.
- **Prepare release leaves merge commits out.** `release.unreleased` counts only non-merge commits on `origin/main`
  since the latest signed tag, and a provider whose only commits since the tag are merges (a release tagged at its
  pull request's head, then merged with a merge commit) has no item. Docs-, CI- and dev-flake-only commits still
  count (Daniel, 2026-12-10).

### Fixed

- **A stopped run whose checkout was removed ends.** pot keeps listing a run after its worktree is gone (`wt rm`), and
  the inbox kept asking for a grant to run in a directory that no longer exists. When
  the newest run of a workspace stopped in a checkout that is gone, the `run.stopped` item ends; the older stops it
  superseded stay superseded.
- **A release that landed ends its Prepare release item before the checkout fetches its tag.** grove reads a
  provider's latest release from the checkout's local tags, so until something fetched, a release the lander had
  already tagged still counted as unreleased work against the release before it (on 2026-12-09, `grove: 10
  unreleased commits since v0.10.0` hours after v0.10.1 was tagged, with a stale Commit plan). When a landing plan
  whose outcome landed every entry tagged the repository at a newer version, at a commit that holds `origin/main` as
  fetched, the item ends. A tagged commit the checkout does not have changes nothing.

## 0.10.1

### Fixed

- **`grove.start_watchers` works from a `rex do` script**: it now attaches to every session first
  (`rex.call("session.attach_all", { event_scope = "all" })`). A `rex do` script's stream is attached only to its own
  session, so in 0.9.0 and 0.10.0 opening a watcher in any other session failed with 409 `stream is not attached to session`.
  The guide's script says so; the Lua tests' stub refuses the same way.
- The test of two `grove forge --refresh` at once holds both forges' locks for 3 seconds after starting both
  processes, so the two overlap. Before, under load the first could finish before the second read the cache, and the
  second then rightly refreshed again (30 requests to the GitHub stub instead of 16). grove's behaviour is unchanged.
- The inbox-lock tests release the test's `flock` explicitly instead of only closing the file. A child that another
  test's thread was forking at that moment shared the lock until it exec'd, so a `grove inbox --no-wait` started right
  after could find it held and print the saved inbox. grove's behaviour is unchanged.

## 0.10.0

### Added

- **Rex module: grove: Here and grove: Rollout.** Two more palette actions, under **grove**: each opens `grove
  here` or `grove rollout` in a floating pane on the session's host, which stays on screen until you press Enter.
  Both commands only read. See [Use grove from Rex](docs/guides/rex.md).

## 0.9.0

### Added

- **`grove watch`**: for a small background pane, it keeps the inbox in the terminal's program status (OSC 7501,
  `id=grove-watch`, `app=grove`, pot's record format), which Rex shows in its session picker and on unfocused tab
  headers: `blocked` while an item of the needs-you tier is visible, `idle` when none is (housekeeping alone is
  `idle`). A partial read is `blocked` when it lists something that needs you; otherwise it keeps the last complete
  read's state while that read is younger than twice the interval, and is `error` after that (or with no complete
  read). A failed read, or one that could not save what it read, is `error` until an inbox saved after it appears. A
  full read (`grove inbox --no-wait`, so it never stacks on a running one) is due **`[watch] interval`** (seconds,
  default 300; `--interval`) after the last saved one, whoever read it, so several watchers read about once an
  interval; the saved inbox is looked at every 30 seconds. On Ctrl-C, SIGTERM or SIGHUP the read it started gets
  SIGTERM (and kills its tools) and the record is cleared. Written in Rex outside tmux when stdout is a terminal;
  `GROVE_STATUS=on|off` overrides. `--session ID` makes it one per id on the host (a `flock`); `--once` reads, reports
  and exits as `grove inbox` would; `--json` prints one `grove/1` document per change (JSON Lines). It refuses inside
  a pot run.
- **`grove.start_watcher(session, opts)`** in the Rex module opens `grove watch --session ID` in a small, unfocused
  split below a session's focused block, and none when the session has one (a block labelled `grove watch` in
  `rex.session.list_blocks`, and `grove watch`'s own per-session lock). **`grove.start_watchers(opts)`** does it for
  every session the server has; with `rex.on("session_created", ...)` in a `rex do` script (events run only there)
  it keeps one in every session. A grove without `grove watch` leaves no error pane. The palette's **grove: Watch**
  opens one, or focuses it.

- **Read your writes.** After its steps, `grove do` (and the dashboard's run) reads again what they touched: the
  forge facts of the item's repository, and of each repository a landing plan names, past the forge cache's 5
  minutes and for those repositories alone; then it updates the saved inbox with those repositories' items, so an
  item a step ended leaves it at once and one that changed is replaced. A pull request `grove do` merged or landed
  is no longer listed as open. While a full read holds `inbox.lock`, the save is left to it.
- **`acted`** on an item in `grove/1` (an added field), and **done N ago · confirming** in `grove inbox --cached`,
  Rex's picker and the dashboard (a forge item's row says `confirming`): a step from the action log ended after the
  item's facts were read, so it may show the state before the step, until a fresh read. Only runs whose steps all
  exited 0 and that have a step above `read` count.

- **Write plan** for a prepared release: with a release branch prepared and its pull request open on the forge, the
  `release.unreleased` item's next step is `asst land plan OWNER/NAME#PR OWNER/NAME@vX.Y.Z --id DATE-NAME-vX.Y.Z
  --out PLANS/YYYY-MM` (local; `PLANS` is `release.plans`), so the flow is Prepare release, Write plan, Sign plan,
  Land plan. Once the plan file is written and not yet committed, the step is **Commit plan** (manual). While the
  forge has no pull request from the branch, the item is **Waiting on PR**: manual and in the housekeeping tier
  (`N waiting`), not "needs you". The fact `hand_off` says which. This replaces the text-only "ask the lead for its
  landing plan".

### Fixed

- The tests drop the `POT_*` variables of the environment they run in, so `cargo test` inside a pot run behaves as on
  the host (`forge_transcript` failed there).

## 0.8.0

### Added

- **`grove inbox --cached`** prints the inbox the last full read saved, without reading any source, in milliseconds
  instead of seconds. Every `grove inbox` now saves what it read in `~/.local/state/grove/inbox.json` (`0600`,
  written atomically); `--cached` marks snoozed, dismissed and unhidden items as they are now, says `"cached": true`
  with the saved read's `observed_at` (the human list ends with its age), keeps the exit codes, and reads in full when
  nothing is saved. `grove do ID --rev REV` still derives the inbox again, so a stale list cannot run a changed item. Inside a pot run
  the saved inbox (which holds forge facts) is neither printed nor replaced.
- **One full `grove inbox` at a time**: a full read holds `inbox.lock` in grove's state (`flock`, released when the
  process ends) while it reads and saves. Another waits for it; **`grove inbox --no-wait`** prints the saved inbox
  instead when a read is running.
- **`grove: Inbox…` in Rex opens at once**: it shows the saved inbox (`grove inbox --cached --json`), says how old it
  is in the picker's title (`saved 2m ago`), and starts a full read in the background, detached, that saves the next
  one (`--no-wait`: none starts while one is running). `exec` now gets `grove.inbox_argv()` (`sh -c INBOX_SH sh`)
  instead of `grove inbox --json`; an `exec` that runs its argv behind the Home Manager `PATH`, as the guide's sketch
  does, needs no change. A grove before `--cached` is read in full, as before.
- **`[sources] timeout`** in grove.toml (seconds, default 20): one run of `tuteur status`, `tuteur release
  verify`/`check`, `pot runs` or `pot doctor` that takes longer (until its output closes, so a child that keeps
  it open counts) is killed with everything it started (its process
  group, so a `git remote-https` waiting on the network goes too), and its source is partial (exit 3):
  `? pins: tuteur status in ~/src/app did not finish in 20s (sources.timeout in grove.toml)`. When several
  repositories fail, the note names the first and counts the rest. Before, one hung tuteur held the inbox (and Rex's
  background read) forever.
- **Ctrl-C (SIGINT), SIGTERM or SIGHUP while grove reads** kills the tools it started (each runs in a process group of
  its own, for the timeout, so the terminal's Ctrl-C no longer reaches them) with everything they started, then grove
  dies of the signal as before (a shell reports 130 for Ctrl-C). The dashboard restores the terminal on the same
  signals, after the kill; `grove do` steps still get the terminal's Ctrl-C themselves.

### Changed

- **`grove inbox` reads its sources at once** (git; the pins; pot's runs, then landing plans and releases; host
  reports, then hosts and `pot doctor`; the forges), on scoped threads, instead of one after another. The output is
  the same; on platform-vm a full read went from about 4.4 s to about 3.4 s (median of five), now bounded by
  `tuteur status` (run 8 repositories at a time, as before).

### Fixed

- `grove: Inbox…` on a Rex server without prompts (before 18 Nov 2026, API revision 7 and older; Rex for Mac before
  0.1.0-preview.32) says `grove: this Rex server has no prompts (rex.ui); update the Rex server (Rex for Mac: Settings
  → Server)` instead of `attempt to index a non-table object(nil) with key 'pick'`.

## 0.7.4

- **Threads and panes on run items** (with pot 0.10.0's `runs/2`; design: `docs/concepts/inbox.md` §17). A run's title
  ends with the thread it claims (`· axel-trial` for `POT_THREAD=notebook/tasks/2026-12/axel-trial.md`), and runs of
  one thread stand together. A run started in a Rex pane has the alternative `pane`, "Go to pane" (`grove do ITEM --alt
  pane`, or `.` in the dashboard), which focuses that pane in its session.

## 0.7.3

- grove reads **`runs/2`** from `pot runs --json` as well as `runs/1`, so it can be installed before the pot that
  writes it (0.7.2 and older say `runs/2 is newer than grove reads` and lose their run facts). With `runs/2`, a
  `run.review` or `run.stopped` item has facts for where its run belongs: `thread` (the task or text in `POT_THREAD`,
  the run's own claim), `thread_axel` (Axel's id of it) and `rex_block` (the Rex pane it was started from).
- serde_json 1.0.157, for two security advisories (one is RUSTSEC-2026-0650: crafted JSON could overflow the stack).

## 0.7.2

- **A Rex module**, `rex/grove.lua`, installed as `share/rex/grove.lua`
  ([guide](docs/guides/rex.md)). Two actions in Rex's palette: `grove_inbox` ("grove: Inbox…") reads `grove inbox
  --json` and shows its items in a native picker, in grove's order (what needs you, then housekeeping), each with its
  class and a "show only" mark when it cannot run here (items folded into a cleanup item are left out; on exit 3,
  partial, the picker still opens and its title names the sources grove could not read); the chosen item opens in a floating pane on the session's
  host running `grove do ID --rev REV`, which confirms by class in that terminal, or `grove show ID`. The pane prints
  the exit status and waits for Enter. `grove_dashboard` ("grove: Dashboard") opens the dashboard the same way.
  `setup { exec = … }` reads the inbox on another host (an ssh sketch is in the guide). No key bindings: the config
  owns keys.
- `nix flake check` runs the module's tests with a plain Lua 5.1 (`checks.rex-lua`), against the estate's inbox.

## 0.7.1

- The selected row is one solid bar: with the default reversed selection, its colored parts (CI mark, owner marker,
  class tag; and the menu's class tags) drop their colors there instead of showing as colored blocks inside the bar.
  A `[theme]` selection with a background (`selection = "on #3c3836"`) keeps them.

## 0.7.0

G2.1 UX pass, slice 3: color and the mouse (design: `docs/concepts/inbox.md` §15).

- The dashboard has **color by role**, in the terminal's own 16 ANSI colors so it takes the terminal's theme:
  group headings and the title in the accent (cyan), each class tag in its class's color (read and local blue, push
  and host yellow, sign and merge magenta), `CI failure` red, `CI success` green, `CI pending` yellow, ✓ green and ✗
  red in the history, housekeeping lines, ages and hints dim, the selection reversed.
- **`[theme]`** in grove.toml paints any role (`failure`, `warning`, `ok`, `dim`, `accent`, `selection`,
  `class.read` … `class.manual`) with a color name, `#rrggbb`, `on COLOR` and `bold`/`dim`/`italic`/`underline`/
  `reverse`; unknown keys or words are `grove config check` problems with their line. The config reference has an
  exact Gruvbox Dark example.
- **`NO_COLOR`** (any non-empty value) or `TERM=dumb`: no color at all, the theme ignored; the same text, with bold
  headings, dim hints and the selection reversed and marked `▸`. The CLI's output stays colorless.
- **The mouse:** a click selects a row, a double click is Enter (a confirm class still opens its dialog, and only a
  typed `y` answers it), a click on a housekeeping line opens or closes it, the wheel moves the list's selection or
  scrolls the detail pane, and a click on a key in the key bar is that key. Option-drag (iTerm2) or Shift-drag
  still selects text. Mouse capture is released with the rest of the terminal on every way out.
- Pull request rows show a **CI mark** before the title, so CI is visible when the title is cut: ✓ success, ✗
  failure, • pending, · none or unknown (red-branch `forge.ci` rows: ✗); colored in the dashboard, plain in `grove
  inbox`. JSON unchanged.
- `class.manual` defaults to cyan (it was plain).
- No new dependency (crossterm and ratatui cover color and the mouse).

G2.1 UX pass, slice 4: the dashboard's list in columns (design: `docs/concepts/inbox.md` §16).

- The dashboard's rows are **columns**: a short verb (`Open`, `Land`, `Push`, `Sync`, `Review`, `Grant`, `Prep`,
  …), whose a pull request is (`●` yours, `◆` an agent's, `!` asks your review), the repository, the reference
  (`#N`, a branch, a run, a host), the CI mark, the title without the facts the columns say (cut with `…`), and
  the class tag (`elsewhere` only when the reference does not name the host). A **status line** above the key bar
  is the selected row in full: `▸ homelab #25 · …`, its title uncut by the columns.
- **`z`** cycles the layout: the list 60/40 (now the default; it was 50/50), 75/25, the detail pane alone. Below
  120 columns the detail pane is under the list, and a narrow list drops the class tag, then the whose column, then
  the reference, to keep 20 characters of the title. The mouse works in every layout.
- `grove inbox` and `grove/1` are unchanged. No new dependency.

## 0.6.0

G2.1 UX pass, slice 2: verbs, a plain detail pane, item menus, Land (design: `docs/concepts/inbox.md` §13, §14).

- Every item has a **verb** (Push, Fast-forward, Review run, Grant, Land, Open PR, Prepare release, …) in place of
  its kind in the dashboard and `grove inbox`; the class stays as a tag. `--json` adds `verb` and `sentence`.
- The **detail pane** and `grove show` lead with the verb, one plain sentence and the command (`cd DIR` on its own
  line, long commands broken between words); ids, revs, digests and facts sit behind `i` (dashboard) or under
  `details` (`grove show`).
- **Item menus:** `.` lists the owning tool's other commands for the item (a pot run: `pot review`, `pot runs`,
  `pot review --discard`; a pin: `tuteur status`; a branch: `git log`); `grove do ITEM --alt KEY` from the CLI.
- **Land** on a pull request that is yours or an agent's: `git fetch`, then `git push REMOTE SHA:refs/heads/BASE`
  (class `push`, a fresh `y`), pinned to the head grove read; the forge marks the PR merged when its commit reaches
  the base. It is Enter's action only when CI is green at that head, it is a fast-forward and it touches no
  authority path (from the local diff); otherwise it is in the `.` menu, and a head that is not a fast-forward gets
  none. `m` marks several pull requests to land after one `y`. grove still calls no forge write API.
- **Land and tag** on an `agent/release-X.Y.Z` pull request: after Land, `tuteur release check` (tuteur ≥ 0.4.2)
  and the steps it publishes (`release-check/1`): `git tag -s`, `git tag -v`, `git push` of the tag, `tuteur
  release verify`. The tag is signed with the person key when a security key (`sk-ssh-ed25519`) is in the ssh
  agent, else git's signing key, and the confirm dialog says which.
- **`forge.credential`**: a forge whose credential command is missing or fails gets a needs-you item with the token
  page, its scopes and a save command that never echoes the token; it ends when the credential works.
- `grove --help` lists the commands in sections: daily, look, hide, other.
- Fixed: `release.unreleased` counts the next version from the latest signed release and only the newest
  `CHANGELOG.md` section names it (tuteur's item proposed 2.22.0 from graft-era tags and an old section).

G2.1 UX pass, slice 1: the inbox has two tiers (design: `docs/concepts/inbox.md` §12).

- `grove inbox` lists what needs you in full (plans, releases, stopped runs and reviews, pull requests, red CI,
  hosts, `pot doctor`), then **housekeeping** (checkouts behind, dirty or unpushed, pins behind, old worktrees) as
  one line per repository: `beta  1 unpushed · 1 dirty`. `grove inbox --housekeeping` lists that tier in full. The
  summary line counts both tiers. The dashboard shows the same: housekeeping lines open with Enter, space or →,
  and close with ←; the title counts `N need you · M housekeeping`.
- `--json` adds, without removing anything: `tier` on every item (`needs_you`, `housekeeping`), a top-level
  `housekeeping` list (one entry per repository: `repo`, `name`, `summary`, `counts`, `items`),
  `summary.needs_you` and `summary.housekeeping`, `hidden.scratch`, and `folded_into` on folded items.
- Old worktrees fold into one `git.worktrees` item per repository: a worktree with items whose `HEAD` is merged into
  the default branch and behind it; unmerged work never folds. Its steps are `git -C MAIN worktree remove
  PATH` per worktree, manual: grove never removes a checkout. The folded items keep their ids (`grove show` and
  `grove do` still find them) and carry `folded_into`.
- pot runs in a scratch workspace (under `/tmp`, `/var/tmp` or `$TMPDIR`, outside the home directory, and no
  checkout grove knows) are hidden by default (`"how": "scratch"`); `grove inbox --all` shows them.
- Fixed: `release.unreleased` no longer names a prepared `origin/agent/release-X.Y.Z` branch whose version is at or
  below the latest signed release (a left-over from a release already tagged), nor an `agent/release-*` branch
  whose name is no version (`agent/release-verify`: work on release tooling); it offers the prepare step again.
- `grove inbox` exits 10 only when an item that needs you is visible; housekeeping alone exits 0 (it was 10).
- A closed stdout (`grove … | head -1`) ends output quietly, with the command's own exit code; grove panicked before.
- A forge redirect (GitHub's 301 for a renamed or transferred repository) is `moved (301): …` on that repository
  alone, saying to point the checkout's remote at the new name. Before, it was `forge error (301)` and failed the
  whole forge's refresh.

## 0.5.0

G2 v1, slice 5: the dashboard (design: `docs/concepts/inbox.md` §8 and §9).

- `grove` with no command, at a terminal, opens the dashboard: the inbox (grouped, class in the last column,
  `elsewhere` for another host's items), the selected item as `grove show` prints it, and the newest actions from
  the log (`h`: a pane, as `grove log`). Enter runs an item as `grove do` at a terminal would: `read` and `local`
  on the key; `push`, `sign`, `merge` and `host` in a dialog that repeats host, class, steps and what is signed,
  where only `y` runs. It re-derives the item first and runs it only if its rev, steps and signed file are what
  was shown. Actions are logged with `"via": "tui"`; inside a pot run nothing runs. `c` copies the steps (OSC 52),
  `s`/`S`/`d`/`u` snooze, dismiss and unhide, `a` shows hidden items, `/` filters, `R` shows the release group,
  `r` refreshes now. Local facts refresh every 10 s and forge facts every 5 minutes, on background threads; the
  title shows their ages. The terminal is restored on every way out, panics included, and on SIGTERM, SIGHUP and
  SIGINT, after which grove dies of the signal (exit 128 + N).
- Without a terminal (stdin or stdout), or with `--json`, `grove` with no command is `grove inbox`: the same output,
  exit codes and JSON. A build without `tui` acts as `grove inbox` at a terminal too. `grove --help` says so.
- grove is now a library and a binary in one package; the dashboard and the commands call the same functions.
- New dependencies, behind the default `tui` feature: ratatui (without its default widgets, macros and layout
  cache), crossterm, and signal-hook (already in the tree through crossterm). `cargo build --no-default-features` builds the CLI alone.

## 0.4.0

G2 v1, slice 1: the inbox, read only (design: `docs/concepts/inbox.md`, grove#4).

- `grove inbox [--json]`: items from git (`git.unpushed`, `git.behind`, `git.dirty`), pot's runs
  (`run.review`; `run.stopped`, one per workspace whose newest run is a stop not granted since) and pins
  (`pin.behind`, as `grove rollout` reads them). Each item has an `id`, a `short` handle, a `rev`, its facts
  with sources, its `next` steps as argv with a class, and whether it may run here. Exit 10 when any item is
  listed, 3 when a source could not be read.
- `grove show ITEM [--json]`: one item by id or handle prefix.
- New dependency: sha2.

G2 v1, slice 2: acting on items, hiding them, and host items.

- `grove do ITEM… [--rev REV] [--show] [--execute] [--json]` runs items' steps on this host, as the person at the
  terminal, after re-deriving the inbox: `read` and `local` at once at a terminal (without one only with
  `--execute`); `push`, `sign`, `merge` and `host` only on a fresh `y` at a terminal, never without one. A stopped
  run's `pot grant` is offered as class `sign`. Another host's, manual, production and changed (`--rev`) items
  are shown and not run (exit 10); inside a pot run `grove do` refuses (exit 1). A failing step exits 1 (pot's
  125 inside a step too); several items with some failing exit 3.
- The action log, `~/.local/state/grove/actions.jsonl`: a start and an end event per step, never output.
  `grove log [--item ITEM] [--since DUR] [--json]` lists it, newest first.
- `grove snooze ITEM [DUR]`, `grove dismiss ITEM`, `grove unhide ITEM`, with `~/.local/state/grove/hidden.json`:
  hidden until a time or until the item's `rev` changes. `grove inbox --all` lists hidden items; items carry
  `hidden`, and the inbox `hidden: {snoozed, dismissed}`. Exit 10 counts visible items only.
- Host items: `host.step` (a host's config repository whose activated commit is not `HEAD`; next:
  `hosts.HOST.after` as `sh -c`, class `host`; another host's is shown, never run) and `host.report` (a report
  not verified, or older than 2 days). The inbox's `sources` gain `hosts`.
- `grove inbox ADDRESS`: only the items about the repositories an address names.
- The contract fixtures and the setup guide use neutral names.

G2 v1, slice 3: release and landing-plan items, signing, pot doctor items.

- `release.unreleased`: a provider whose `origin/main` has commits after its latest signed `vX.Y.Z`, and that no
  open landing plan names. Its facts are the release conventions (the `CHANGELOG.md` section at the tag, unsigned
  version tags, `release.json`'s version file), tuteur's `release verify` of the latest release (release/1), the
  prepared `agent/release-*` branches and the version to prepare. Next: `[release] prepare` from grove.toml with
  `{repo}`, `{path}` and `{version}` filled in (class `push`); without it, or with a release branch prepared,
  manual.
- Landing plans (asst's `landing-plan/1`) under `[release] plans`, read from that checkout's `HEAD` tree, with
  their `.sig` and the lander's `.outcome.json`: `plan.sign` (`ssh-keygen -Y sign -f KEY -n landing-plan ID.md`,
  class `sign`, then the lander's preflight `asst land --plan ID.md --dry-run --sign-tags --json`) and
  `plan.land` (`asst land --plan ID.md --sign-tags`, class `merge`; an expired plan is manual). KEY is
  `git config user.signingkey`'s path. The inbox's `sources` gain `landing`.
- The sign class: items carry `signs` (the file, its SHA-256, whether it is its `HEAD` blob, namespace, key path,
  the plan's entries or the tags a landing signs), shown by `grove show`, `grove do` and its prompt. A plan that
  differs from `HEAD` is not signed here; immediately before signing, `grove do` reads the file again and signs
  nothing (exit 1) unless it still has the SHA-256 shown and still equals `HEAD`.
- `pot.doctor`: one item per row `pot doctor` marks, on this host (`pot doctor --json`) and in each host report
  (reports now carry the marked rows, `pot.marks`). All manual: pot's `fix`, or "pot doctor". A binding with no
  file (an ssh agent) depends on the shell pot doctor ran in, and its item says so. The inbox's `sources` gain
  `doctor`.
- `grove.toml`: `[release] prepare` (an argv) and `[release] plans` (a directory).

G2 v1, slice 4: read-only forge adapters, pull request and CI items (design: `docs/concepts/forge.md`, grove#5).

- `[forges.NAME]` in grove.toml: `kind` (`forgejo` or `github`), `url`, `hosts`, `owners` (required, no
  wildcard), `skip`, and `credential`, an argv that prints a read credential (`["gh", "auth", "token"]`,
  `["cat", PATH]`). The credential is held in memory for one refresh, sent only in the `Authorization` header to
  that forge's API over HTTPS, and never printed, logged or cached.
- Canonical forge identity: a remote on a forge's host or one of its `hosts` is rewritten to the forge's URL, in
  `grove ls`, `grove open` and the inbox's ids (`ssh://git@platform-vm:2222/daniel/notes` is
  `git.example.org/daniel/notes`).
- `grove forge [ADDRESS] [--refresh | --cached] [--json]`: open pull requests (`mine`, `agent`,
  `review_requested`, CI at the head), review requests across the owners' repositories, CI on each default branch
  (from `origin/HEAD`, else the forge), and the requests made (`total`, `not_modified`). Forgejo (`/api/v1`) and
  GitHub (REST; check runs and statuses folded). Every request is a `GET`; redirects are not followed.
- The forge cache, `~/.local/state/grove/forge/NAME.json` (`0700`/`0600`, facts only, no credential): served for 5
  minutes; GitHub entries revalidated with `If-None-Match` (a 304 moves `observed_at`); rate limits block that
  forge until their reset; a failed refresh serves the cache with its ages. Up to 8 requests in flight per forge;
  5 s to connect, 15 s per request, 30 s per refresh; one refresh at a time per forge (a lock file).
- Inbox items `forge.pr` (`pr:FORGE_HOST/OWNER/NAME#N`: yours, an agent's `agent/*`, or requesting your review;
  next `grove open . --pr N`, read; a review request in a repository not checked out is manual) and `forge.ci`
  (`ci:FORGE_HOST/OWNER/NAME@BRANCH`: red CI on a default branch; next `grove open . --ci`, read). The inbox's
  `sources` gain `forge`.
- `grove open ADDRESS --pr N` and `--ci`.
- Inside a pot run (`POT_POLICY` set) grove runs no credential command and reads no forge cache: forge facts are
  unknown, exit 0. A credential command that is not installed is unknown with exit 0; any other forge failure is
  partial (exit 3).
- New dependency: ureq 3 (`native-tls-no-default`; OpenSSL on Linux, in the Nix build).

## 0.3.0

grove reads two new contracts: tuteur's `release/1` and pot's `doctor/1`.

- `grove rollout` checks each provider's latest release with `tuteur release verify -C PROVIDER --json TAG`
  (tuteur 0.3.1): a `release:` line under the provider gives tuteur's result, and the reason for each of the
  signature, the release branch and the mirrors that did not pass. JSON: `providers[].release`, a fact, and
  `sources.release`. With no tuteur, graft only, or a tuteur older than 0.3.1, the releases are unknown, said once
  (`? releases: …`), and the exit code is unchanged.
- `grove here --report` carries the host's pot, from `pot doctor --json` (pot 0.7.0): its version, root, whether
  it is on (`active`), whether `pot doctor` marks nothing (`ok`), the backend `pot CMD` runs under, and each
  backend's `works` and `selected`. No pot, or one older than 0.7.0, gives `pot.unknown` and the report is still
  made. Reports from grove 0.2.0 (no `pot`) still read.
- `grove rollout` shows each host's pot (`host mac: pot 0.7.0, on, runs under bubblewrap, as of 2h ago`), and
  `hosts[].pot` in JSON.
- The fixtures of both contracts are copied into `tests/contracts/`; the readers are tested against them.

## 0.2.0

G1: the convergence view and host reports.

- `grove rollout [PROVIDER]`: each provider's latest signed release (`vMAJOR.MINOR.PATCH` with a signature, from
  local tags) against every pin of it: tuteur patterns and tuteur itself (`status/1`), flake inputs
  (`flake.lock` at `HEAD`), and hosts. Each pin is `current`, `behind` (with the next command and where it runs)
  or `off release`.
- `grove here [--report]`: what this host owes (pull, bump, switch) for the config repositories in
  `hosts.HOST.after`, from the commit in `~/.config/grove/activated/REPO`. `--report` prints the host's report.
- Reports from other hosts are read from `~/.local/state/grove/hosts/HOST.json`, verified with
  `ssh-keygen -Y verify` against `grove/allowed_signers` in `~/.workstation` at `HEAD`; one that fails is unknown.
- grove.toml: `hosts.HOST.after.ADDRESS = "COMMAND"` and `aliases.ADDRESS = [URL, ...]`. A grove.toml that uses
  them is rejected by 0.1.0 (unknown keys), so upgrade grove before committing them.

## 0.1.0

G0: `ls`, `status`, `sync`, `open`, `config check`; pins from `tuteur status --json`, runs from `pot runs --json`.
