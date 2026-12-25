---
status: current
sources:
  - "Daniel's decisions, 2026-12-23, including §7 (potting-shed: task grove-repo-exports, notebook/tasks/2026-12/grove-repo-exports.md; the cross-tool design, notebook/records/sessions/2026-12/2026-12-23-repository-facts/design.md): the name, discovery by file name, unknown contracts shown without items, step 1 from the tree"
  - "grove at 4d3ca14: AGENTS.md (hard rules), docs/concepts/facts.md, docs/concepts/inbox.md §1-3, docs/concepts/tiers.md §1"
  - "notebook-kit v3.2.3: docs/tasks.md (metadata, when to surface tasks), tools/check-tasks.py"
  - "Daniel's decisions after the build's review, 2026-12-23 (§7, 3-5): only regular files count, the step ends in `--`, the most overdue task first"
  - "An independent review of agent/repository-facts, 2026-12-23: the per-repository caps (§1) and one checkout per repository identity (§5)"
  - "A second independent review (3cb9b9e..d6551fd), 2026-12-23: the clone whose facts changed last decides and an unreadable clone HEAD is partial (§5), documents not held (§1), reasons counted per repository"
  - "A third independent review (after #70), 2026-12-23: every value checked, invalid JSON of any contract unknown (§1, §3); ancestry before times, shallow and treeless clones partial (§5); reasons grouped by kind"
  - "The lead's task to the git-env worker, 2026-12-25: reads with GIT_NO_REPLACE_OBJECTS, and no object read in a partial clone with git before 2.44 (§1)"
  - "graft at 0ab8f24: docs/specifications/graft/state-queries.md; notes/2026-03-06-grove-ui-review.md ('not cached')"
---

# Repository facts (step 1: facts from the tree)

Until now every source grove reads is a contract from a named tool (`status/1`, `runs/1`, `doctor/1`,
`landing-plan/1`, the forges), and a repository cannot contribute data of its own. **Repository facts** let it: a
repository, or a pattern it pins, commits a JSON document under a contract, and grove reads it at `HEAD` as facts.
The first case is notebook-kit's `tasks/1`, which gives the inbox `task.review`: a task whose review or due date
has arrived.

This note covers step 1 only. The whole design (facts about a commit stored as git notes, typed pot recipes that
produce them, the trigger question) is the cross-tool record in potting-shed
(`notebook/records/sessions/2026-12/2026-12-23-repository-facts/design.md`); grove's step 2 is
[facts about a tree, from git notes](commit-facts.md).

graft v1 had state queries: a command in `graft.yaml`, cached by commit. grove v1 showed "(not cached)" with no way
to fill it, because grove could not run the queries. Step 1 needs no run at all: the producer writes the document
when the repository's own tools regenerate their files, and the commit carries it.

## 1. Discovery

A repository has facts when its main checkout's `HEAD` tree holds a regular file whose name ends in `.facts.json`,
at any depth; a symlink or a submodule of that name is skipped, silently (§7, decision 3). grove lists them with
`git ls-tree -r -z HEAD`, sizes each with `git cat-file -s` and reads it with `git cat-file blob`, all read-only
(and never a lazy fetch: `GIT_NO_LAZY_FETCH=1`; objects as stored, never swapped by a `refs/replace/` ref:
`GIT_NO_REPLACE_OBJECTS=1`), and needs no `grove.toml` line: a pattern reaches every repository that pins it by
generating the file.

- **`HEAD`, not the working tree**, as with landing plans (inbox Decision 5): a fact is what was committed.
- **The main checkout only.** A worktree's branch is work in progress; its facts are not the repository's.
- **Production repositories are read too.** Reading a blob changes nothing.
- **A partial clone with a git before 2.44 is not read.** That git ignores `GIT_NO_LAZY_FETCH`, so reading an object
  the clone lacks would fetch it. grove reads `git --version` once per run; with such a git, a repository whose config
  has `extensions.partialClone` (or a `remote.*.promisor` that is true) gets no object read, and its facts, like its
  branch, tree and upstream, are `unknown` (partial, exit 3): "not read: a partial clone, and git 2.43 could fetch
  into it (GIT_NO_LAZY_FETCH needs git 2.44)". Reads of refs and config only (discovery, remotes) still run, and
  so does `grove sync`'s fetch. (The lead's task, 2026-12-25.)
- **Size cap:** a document over 1 MiB is not read; its facts are `unknown` ("over 1 MiB").
- **Per repository:** at most 64 documents, and at most 8 MiB of them, by their sizes before reading. A document past
  either is not read and is `unknown` (partial): "more than 64 documents in the tree", "the documents in the tree pass
  8 MiB" (once the budget is passed, no later document is read). The 8 MiB is of input bytes. No command holds the
  documents: each is checked as JSON down to every value (numbers, string escapes, UTF-8, serde_json's depth limit),
  so any document a JSON reader would reject is `unknown` whatever its contract, yet only `contract` and `producer`
  are built, and only `tasks/1` is parsed in full, to its tasks. The inbox holds its items; `grove status` the rows
  it prints; `grove facts` a document's bytes until it is printed, parsing it once more and writing it as it is
  serialized. Repositories are read 8 at a time and dropped before the next 8 (the review, 2026-12-23: 200 paths
  naming one 1 MiB blob had taken `grove status` to 3.2 GB).
- grove keeps no cache in step 1: listing and reading take milliseconds (593 paths in potting-shed: 18 ms). The
  blob id is the cache key if one is ever needed.

## 2. The document

```json
{
  "contract": "tasks/1",
  "producer": { "tool": "notebook-kit", "version": "3.3.0" },
  "tasks": [ … ]
}
```

- `contract` is `NAME/MAJOR`. Its owner (the producing tool) keeps a schema and fixtures, as tuteur does for
  `status/1`; grove copies them into `tests/contracts/` like the others.
- `producer` is informational. It is shown, never trusted.
- The document never names its commit: its subject is the commit that holds it.

## 3. Facts, `grove status` and `grove facts`

Each document is a fact of its repository, with `source` `facts:PATH` (the path in the tree) and `observed_at` now,
plus the commit it was read at. `grove status REPO` gets a section **facts** listing each document: path, contract,
producer, and for a contract grove knows a one-line summary (`tasks/1: 23 active, 2 to review`).

- **A contract grove has no producer for** is listed (path, contract, producer) and gives no items.
- **Invalid JSON, a missing `contract`, or a document that fails its known contract's schema** is `unknown` with the
  reason, and the command exits 3 (partial), as any failed source. A repository with no facts files is not partial.

`grove facts [ADDRESS] [--contract NAME/MAJOR] [--json]` prints the documents themselves, wrapped in `grove/1` with
`source`, `observed_at` and the commit, for agents that want the data rather than items (`grove facts potting-shed
--contract tasks/1 --json`). Address rules as elsewhere; no query language.

Known limit: a document nested 127 levels deep (the most serde_json reads) is valid, but in `grove facts --json`
it sits a few levels under `repos` and `documents`, so the whole output is deeper than a reader with that same
default limit takes.

## 4. A fact never becomes a command

A document supplies values. Every `next` step is built by grove's producer code from fixed argv templates; no argv,
path outside the repository, or URL is taken from a document. A path in a document is used only after it resolves,
inside the repository's main checkout, to a file at `HEAD`. A wrong or hostile document can mislead a title; it cannot
run anything. Its text reaches a person escaped (control, bidi and invisible characters as `\u{…}`), in ids too.

Known limit: the step prints the task file as committed, through git's pager, so the file's own bytes (escape
sequences included) reach the terminal when a person runs it (decided: §7, decision 1).

## 5. `task.review` (the `tasks/1` producer)

| kind | source | one item per | next (class) | ends when |
|---|---|---|---|---|
| `task.review` | `tasks/1` | task with `active` true and `surface_on` on or before today (the host's local date) | `git -C CHECKOUT show HEAD:PATH --` (read; see below) | `surface_on` moves past today, or the task is no longer active |

- **The kit decides, grove compares.** `active` and `surface_on` (the earlier of `review_on` and `due`) are worked out
  by notebook-kit; grove never reads frontmatter or knows the status vocabulary. It compares one date with today.
- **id** `task:REPO_ID:PATH`, with the repository's canonical forge identity (inbox §2) and the task's path in the
  tree. **rev** covers `surface_on`, `status` and `updated`, so a task that was looked at and re-dated is new again.
- **One checkout per repository:** two clones of one forge repository share its identity, and one of them decides
  for all its tasks; path order only breaks ties:
  - **A commit beats none:** a clone whose `HEAD` is unborn never decides over one with a commit.
  - **A clone behind another does not decide:** one whose `HEAD` is an ancestor of another's (or the same commit,
    later in path order). Ancestry (`git merge-base --is-ancestor`, never a fetch) is read in any of the clones that
    has both commits, so it is known only where one clone has the other's `HEAD` (fetched, merged, or the same
    history). So a clone strictly ahead decides even when `git log`'s history simplification would give it an older
    facts change (it merged a side branch whose re-date won). Looking up one clone's `HEAD` in another runs with
    `GIT_NO_LAZY_FETCH=1`, like every read; a git before 2.44 ignores it, so with such a git grove reads no object in a
    partial clone at all (§1), and the lookup there fails rather than fetch.
  - **Of the rest** (diverged, or not known to be behind one another): the one whose facts documents changed last,
    by the committer time of the last commit reachable from its `HEAD` that touched a `*.facts.json` path (`git log
    -1 --format='%H %ct' HEAD -- ':(glob)**/?*.facts.json'`), or of a clone it is ahead of when that is later (it
    holds that change); with the same time, the first in path order. A clone no such commit touched is older than
    any that has one. So a stale clone (behind, or production and never fetched) cannot bring back a task the other
    re-dated, even with newer commits of other files.
  - **A time that cannot be known** counts as no change (or as the time of a clone it is ahead of, which it holds):
    a shallow clone whose last change to facts would be its boundary commit (git sees it add every file), or one
    whose history `git log` cannot read (a treeless clone lacks older trees, and reads never fetch). When such a
    clone does not decide, it may be newer than the one that does, so the facts source is partial and names the
    comparison: `NAME: shallow, cannot tell whether it is newer than OTHER` or `NAME: history unreadable, cannot
    tell whether it is newer than OTHER`, OTHER the clone that decided. One that decides needs no word (its own
    change is no older than what it holds), nor does one that is behind another.
  - **A clone whose `HEAD` cannot be read** (not unborn) is left out and named: the source is partial (`NAME: HEAD
    unreadable`), not quietly decided by the other.

  The inbox does not read the other clones, so they give no items (`grove status` and `grove facts` still read each
  checkout). A clone on another branch that descends from the other's `HEAD`, or has diverged and changed facts
  later, decides too, even when that branch removed the tasks document (the reviews, 2026-12-23).
- **Order:** within the tasks group, the most overdue task first (`surface_on` ascending, then id; §7, decision 5).
- **Title:** `potting-shed: review orchestrator-sampling (review_on 2027-01-04)`, or `(due …)`, with `overdue N d`
  when the date is past.
- **Tier:** `needs_you`. A review date is a request to Daniel; a due date is not permission to execute
  (notebook-kit's tasks doc), so the item never runs the task's work.
- **next:** a `read` step that prints the task (`git -C CHECKOUT show HEAD:PATH --`), with the absolute path in the
  detail pane (§7, decision 1).
- **Hiding:** snooze and dismiss as for any item; a re-dated task has a new `rev` and comes back.

Not in step 1: `task.unblocked` (no task uses `blocked_by` yet), the runs/2 `thread` join (inbox §17), a PR's
`Task:` line resolved to its task, stale in-progress tasks.

## 6. Code

- `src/sources/facts.rs`: discovery and reading, behind a `FactStore` with one implementation, the tree store. Step 2
  adds a notes store (`refs/notes/facts/*` and `refs/notes/remotes/*/facts/*`) without changing callers: a reader asks
  for (repository, commit, contract). Built in step 2 ([commit facts](commit-facts.md) §2).
- `src/inbox/tasks.rs`: the `tasks/1` producer.
- Tests: `tests/contracts/tasks-1/` (notebook-kit's fixtures), a world repository that commits a
  `notebook/tasks/tasks.facts.json`, transcripts for `grove status`, `grove facts` and `grove inbox` with a fixed
  clock (the ask fixture lesson: grove #69), and the partial cases above.

## 7. Decisions (Daniel, 2026-12-23)

1. **`task.review`'s next** prints the task: `git -C CHECKOUT show HEAD:PATH --` (the `--`: decision 4), class
   `read`. An open-in-editor verb is a separate decision, later.
2. **`grove facts` is in step 1.**
3. **Only regular files count**: a tree entry named `*.facts.json` that is a symlink (mode 120000) or a gitlink
   (160000) is skipped, silently: not unknown, not partial.
4. **The step ends in `--`**, so a file named `HEAD:…` can never make `HEAD:PATH` ambiguous.
5. **The most overdue task comes first** in the tasks group, not the inbox's newest first.
