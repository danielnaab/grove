---
status: current
sources:
  - "Daniel's decisions, 2026-12-24 (potting-shed: task repository-facts-step-2, notebook/tasks/2026-12/repository-facts-step-2.md; the step-2 design, notebook/records/sessions/2026-12/2026-12-24-commit-facts/design.md): the gate result first, grove's check.unrun as the trigger, notes on the tree, a grove item pushes them, exports.facts.json"
  - "pot's contracts check/1 and exports/1 (pot v0.15.0; first written from the drafts at 22e07a7), copied to tests/contracts/"
  - "grove at f0b6eb7 (0.14.0): docs/concepts/repository-facts.md (step 1), docs/concepts/inbox.md, docs/concepts/reserved-steps.md"
  - "The build on branch agent/commit-facts (2026-12-24), and its four review rounds: the wording marked as built in §2, §4, §5 and §6"
  - "The lead's answers, 2026-12-24 (§5 and §7): facts.unpushed's push carries the refspec, one item per checkout, only toward the upstream's remote"
---

# Repository facts, step 2: facts about a tree, from git notes

Step 1 ([repository facts](repository-facts.md)) reads facts of the tree from committed `*.facts.json` files. Step 2
adds facts that come from running something, which cannot live in the commit they describe: pot writes them as git
notes, and grove reads them through the same `FactStore`. The first such contract is pot's `check/1`, a gate's
result; with it grove reads pot's `exports/1`, a committed tree fact that says which recipes a repository has.

## 1. The two contracts

Both are pot's; their schemas and fixtures are in `tests/contracts/` (`check-1*`, `exports-1*`).

- **`exports/1`** is a step-1 tree document, `exports.facts.json`, generated from the repository's Nix kits beside
  `kits.just`: each recipe's `name`, `description`, `kit`, `command`, typed `params` and `produces` (`"check/1"` or
  null). grove reads it like `tasks/1`, through the tree store, and never runs anything from it. A `command` is for
  display only.
- **`check/1`** is one JSON object per line in a note on a **tree**: the tree of the commit a gate ran on, in
  `refs/notes/facts/check-1`. Each line is one run: `export`, `kit`, `params_digest`, `host`, `run` (a four-hex id in
  that host's pot run log), `outcome` (`pass` or `fail`, `pass` exactly when `exit` is 0), `exit`, `started_at`,
  `ended_at`. The note is append only; several lines are several runs, from one host or many. pot writes it only for a
  run of `pot dispatch --recipe NAME`, whose clone is clean at the base, and never pushes it.

**Why a tree.** A merge, squash or rebase makes a new commit; when its tree is the one that was checked (an
up-to-date branch merged), the result still holds. So grove looks up the note on `HEAD^{tree}` of a main checkout.

## 2. The notes store

A second store beside the tree store (repository facts §6), behind the same `FactStore` trait: `RepoStore` reads the
tree's documents, then the notes documents, under one byte budget, and callers ask it as they asked the tree store.

- **Refs:** every `refs/notes/facts/<name>-<major>` and `refs/notes/remotes/<remote>/facts/<name>-<major>`, listed with
  `git for-each-ref`. The ref's suffix names the contract: `check-1` is `check/1`. A name that does not parse as
  `NAME-MAJOR` is listed as unknown and read no further.
- **Reading:** for the main checkout's `HEAD^{tree}`, the note blob in each ref (`git notes --ref REF list TREE`, then
  `git cat-file blob`), with `GIT_NO_LAZY_FETCH=1` and `GIT_NO_REPLACE_OBJECTS=1` as every read (and, with a git
  before 2.44, not at all in a partial clone: repository facts §1). The lines of the local ref and of every remote
  ref are joined; identical lines count once. A missing note is no lines, not an error.
- **Caps,** as step 1's: a note blob over 1 MiB is not read (`unknown`, "note over 1 MiB"); at most 64 notes refs per
  repository (`check-1`'s first, then other `NAME-MAJOR` names, so the cap drops what grove can least use; the rest
  are one unknown document, `refs/notes/facts/*`); the step-1 per-repository byte budget counts note bytes too. (As
  built, review 2026-12-24: the first 10 invalid lines of a document are named and the rest counted.)
- **Validation:** each line on its own. An invalid line is reported (the source is partial, exit 3, naming the ref and
  line number) and gives nothing; the other lines still count. A line of an unknown contract is listed, no items.
- **Reads never write.** grove never runs `git notes merge`, `add` or `append` on the read path.

## 3. Sync

`grove sync` fetches notes beside branches by giving git the refspec on the command line, never by editing a
repository's config: `+refs/notes/facts/*:refs/notes/remotes/<remote>/facts/*`. A fetch so never touches the local
`refs/notes/facts/*`, which may hold lines not yet pushed. Production repositories stay skipped, as now. A remote with
no notes refs is not an error.

## 4. `grove status` and `grove facts`

- **`grove status REPO`**, facts section: one row per notes ref that has a note on `HEAD^{tree}` (a name's local and
  remote-tracking refs joined into one row, as §2 joins their lines, naming the refs that held a note): ref, contract,
  and for `check/1` a summary (`check/1: gate pass (platform-vm, run 7c1e, 2026-12-24)`, the newest line per export).
  `exports/1` documents get a summary as `tasks/1` does (`exports/1: 4 recipes, 1 produces check/1`).
- **`grove facts [ADDRESS] [--contract check/1] [--json]`** prints a note's lines, parsed, in `grove/1`, with the
  tree, the commit it was reached from, and which refs held each line (`local`, `origin`, …).

## 5. Items

| kind | source | one item per | next (class) | ends when |
|---|---|---|---|---|
| `check.failed` | `check/1` on the main checkout's `HEAD^{tree}` | repository and export whose newest line (by `ended_at`, ties by host then run) says `fail` | on this host: `pot runs RUN` in the checkout (read); another host's run: manual, "run RUN on HOST" (shown as `on HOST: pot runs RUN`) | a newer line for that tree and export passes, or `HEAD^{tree}` changes |
| `check.unrun` | `exports/1` at `HEAD`, and `check/1` on `HEAD^{tree}` | repository and export that `produces` `check/1`, whose params are all optional (none required without a default), with no line for that tree and export | `pot dispatch --recipe NAME --params {}` in the main checkout (local) | a line for that tree and export, or `HEAD^{tree}` changes, or the export is gone |
| `facts.unpushed` | the notes refs | checkout (each clone's main checkout), the remote of its default branch's upstream (REMOTE: the one `main`'s upstream names, whatever is checked out) and notes ref whose local `refs/notes/facts/X` has commits that `refs/notes/remotes/REMOTE/facts/X` lacks (the remote ref missing counts) | if the remote ref has commits the local lacks: `git -C PATH notes --ref refs/notes/facts/X merge -s cat_sort_uniq refs/notes/remotes/REMOTE/facts/X` (local), then `git -c remote.REMOTE.fetch=+refs/notes/facts/*:refs/notes/remotes/REMOTE/facts/* -C PATH push REMOTE refs/notes/facts/X:refs/notes/facts/X` (push: the refspec rides along, so git moves the remote-tracking ref on the push) | the remote ref holds the local ref's commits (at once, after the push) |

- **A fact never becomes a command** (repository facts §4). `check.unrun`'s step is grove's fixed template; NAME is
  an export's `name` from `exports/1`, used only when it matches `^[A-Za-z][A-Za-z0-9_-]*$`, and pot checks it again
  against the kits. `params` stays `{}`: grove fills no values in step 2. A `check.failed` RUN is used only when it
  matches `^[0-9a-f]{4}$` and HOST is this host's short hostname; another host's manual step names HOST only when it
  matches `^[A-Za-z0-9][A-Za-z0-9-]{0,62}$`. A `check.failed` EXPORT, too, must match the name pattern (and be at most
  64 characters, as every NAME grove uses), or the line is no item (the lead's review, 2026-12-24).
- **ids:** `check:REPO_ID:EXPORT`, `check-unrun:REPO_ID:EXPORT`, `facts-push:REPO_ID:CHECKOUT:REMOTE:REF`, with the
  repository's canonical forge identity (inbox §2). **rev:** the tree id (and for `check.failed` the line's host and
  run; for `facts.unpushed` the local ref's commit), so a new tree or run is a new item.
- **Tiers** follow [tiers](tiers.md): `check.failed` asks for Daniel (the gate is red where he works);
  `check.unrun` and `facts.unpushed` are housekeeping, as `git.behind` and `git.unpushed` are.
- **One checkout per repository** for `check.failed` and `check.unrun`, as `task.review` (repository facts §5): the
  clone that decides for the repository's facts decides for these items too. `facts.unpushed` is per checkout (each
  clone holds its own notes refs), offered only toward the remote the default branch's (`main`'s) upstream names; no
  upstream on `main` means no item.
- **Not read is not no line** (as built, review 2026-12-24): a `check/1` note grove could not read (over 1 MiB, past the
  byte budget or the ref cap) may hold the line, so while one is unread the repository has no `check.unrun`.
  `check.failed` is decided from the lines that were read (§2: the rest count), and the source says what was not.
- Not in step 2: a gate on any branch but the main checkout's `HEAD`, params grove fills in, `review/1`.

## 6. Code

- `src/sources/facts.rs`: `RepoStore`, the tree store and the notes store (`src/sources/facts/notes.rs`) behind
  `FactStore`; `check/1`'s and `exports/1`'s readers beside `tasks/1`'s.
- `src/inbox/`: a producer for `check/1` with `exports/1` (`check.failed`, `check.unrun`), and one for
  `facts.unpushed`.
- `grove sync`: the notes refspec.
- Tests: the copied fixtures; a world repository with an `exports.facts.json`, notes written with plain
  `git notes --ref refs/notes/facts/check-1 add` on a tree, a bare remote holding other lines, a merge commit whose tree
  equals the gated commit's (the result carries) and one whose tree differs (`check.unrun`); transcripts for
  `grove status`, `grove facts`, `grove inbox` and `grove sync` with a pinned clock.

## 7. Open

Nothing open. Decided while building (the lead's answers, 2026-12-24): `facts.unpushed`'s push carries the notes
refspec, so the item ends at the push, not at the next `grove sync`; it is one item per checkout, with the checkout in
its id, so a clone that does not decide still offers its notes; and it is offered only toward the remote the default
branch's (`main`'s) upstream names, whatever the checkout has checked out, never toward a remote that may not take
notes. Another host's failed run shows as the
manual step `on HOST: pot runs RUN`, and the check items have an inbox group of their own, `checks`.
