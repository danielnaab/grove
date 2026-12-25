---
status: draft
sources:
  - "grove repository facts note (docs/concepts/repository-facts.md), §4 and §5 (task.review) and §7, decided by Daniel 2026-12-23"
  - "notebook-kit's tasks/1 (tests/contracts/tasks-1.schema.json, copied from notebook-kit; tests/contracts/README.md): active and surface_on are the kit's"
  - tests/fixtures/world.sh, section facts (the world these transcripts run in)
---

# Tasks to review: `task.review`

A notebook that uses notebook-kit's tasks commits a [repository facts](../../concepts/repository-facts.md) document
under the contract **`tasks/1`** (`notebook/tasks/tasks.facts.json`, say), which the kit writes when it regenerates
its files. For every task the kit works out whether it is `active` and its `surface_on`: the earlier of its
`review_on` and `due`. grove compares that one date with today, the host's local date, and never reads a task's
frontmatter or knows its status words. Each active task whose `surface_on` is today or earlier is one
**`task.review`** item:

| | |
|---|---|
| verb | `Read task`, group `tasks`, tier needs you |
| id | `task:REPO:PATH`, with the repository's canonical forge identity (else `HOST:PATH` of its checkout, as for every item) and the task's path in the tree; the same on every host |
| rev | the task's `surface_on`, `status` and `updated`: a task that was looked at and re-dated is new again, also when it was snoozed or dismissed |
| title | `NAME: review SLUG (review_on DATE)`, or `(due DATE)`, whichever date `surface_on` is (`review_on` when both are; `(surface_on DATE)` when neither is), with `, overdue N d` when it is past |
| facts | `task` (its id), `title`, `status`, `updated`, `review_on`, `due`, `surface_on`, `tree_path` (its path in the tree), `path` (the file in the main checkout, absolute), `commit` (what the document was read at); each with source `facts:DOCUMENT` |
| next | `git -C CHECKOUT show HEAD:PATH --` in the main checkout, class **`read`**: it prints the task as committed |
| ends when | the task's `surface_on` moves past today, or the task is no longer active |
| order | in the tasks group, the most overdue first (`surface_on` ascending), then by id |

A due date is a date, not permission to do the task's work: the item only prints the task.

Two clones of one repository share its identity, so one decides for all its tasks; path order only breaks ties. A clone
with a commit beats one whose `HEAD` is unborn, and a clone behind another (its `HEAD` an ancestor of the other's) does
not decide, so a clone that is ahead wins, whatever its history says of times. Of the rest (diverged, or not known to be
behind one another: no clone has both `HEAD`s), the one whose facts documents changed last (the last commit at its
`HEAD` that touched a `*.facts.json`, or, if later, that of a clone it is ahead of, directly or through clones between),
or the first in path order when the
times are equal. A stale clone (behind, or never fetched) cannot bring back a task the other re-dated, even with newer
commits of other files; the inbox reads only the deciding clone. A clone whose `HEAD` cannot be read makes the source
partial (`NAME: HEAD unreadable`), and so does a clone that did not decide but whose time cannot be told, so it may be
newer than the one that did: a shallow clone whose last change to facts is its boundary commit (`NAME: shallow, cannot
tell whether it is newer than OTHER`), a shallow clone with a time it can read that no full clone shows to have
diverged from OTHER (its time is of the history it has; OTHER's change may be past its boundary; the same reason), or a
clone whose history cannot be read without fetching, as a treeless one (`NAME: history unreadable, …`). Several documents of a repository not read for one kind of reason are one entry: `NAME:
N documents not read (REASON)`, without serde_json's line and column.

Documents are read at the main checkout's `HEAD`, never from the working tree or a worktree, and production
repositories are read too: reading a blob changes nothing. **A fact never becomes a command:** the step is grove's
own template, and the one value it takes from the document, the task's path, is used only when it is a regular file
in that commit's tree; the step ends in `--`, so a file named `HEAD:…` cannot make it ambiguous. A task whose path
is not (`../../.ssh/id_ed25519`, or a file that is not there) is still an item, with nothing to run. Text from a
document is shown with control, bidirectional and invisible characters as `\u{…}`.

A document grove cannot read makes the inbox's `facts` source unknown (`? facts: …`, exit 3): not JSON, no
`contract`, not `tasks/1`'s shape, over 1 MiB, or past a repository's 64 documents or 8 MiB. A document under a
contract grove has no items for is listed by [`grove status` and `grove facts`](facts.md) and gives no items here; a
repository without facts files says nothing.

## In this world

Today is pinned to 2027-01-05. `notebook` (a clone of `git.example.org/daniel/notebook`) commits five tasks: one
whose review date is today, one due today, one due three days ago, one whose review date is still to come
(`try-search`, 2027-01-20), and a completed one (`pick-host`). The last two are not listed.
Its working tree holds an uncommitted edit of the document, and its worktree `draft` commits another: grove reads
neither. `broken` commits three documents grove cannot read, so every inbox here notes the `facts` source and exits 3.

```console
$ grove inbox notebook
? 3
tasks
  8375ed  Read task  notebook: review publish-guide (due 2027-01-02, overdue 3 d)   read
    next: git -C ~/src/notebook show HEAD:notebook/tasks/2026-12/publish-guide.md --
  79fff0  Read task  notebook: review orchestrator-sampling (review_on 2027-01-05)  read
    next: git -C ~/src/notebook show HEAD:notebook/tasks/2026-12/orchestrator-sampling.md --
  162353  Read task  notebook: review write-notes (due 2027-01-05)                  read
    next: git -C ~/src/notebook show HEAD:notebook/tasks/2026-12/write-notes.md --

housekeeping (grove inbox --tier housekeeping lists it)
  notebook  1 unpushed · 1 dirty

3 need you: 3 tasks · housekeeping: 2 in 1 repository
? runs: pot not found on PATH
? pins: tuteur not found on PATH
? facts: broken: bad.facts.json: not JSON: EOF while parsing a list at line 2 column 0; broken: big.facts.json: over 1 MiB; broken: notebook/schema.facts.json: not tasks/1: tasks is missing

```

`grove show` says which date has come, the command, and the task's file in the checkout (`path`):

```console
$ grove show 8375
Read task · notebook: review publish-guide (due 2027-01-02, overdue 3 d)
The task "Publish the setup guide" (ready) asks to be looked at: it was due 2027-01-02, 3 days ago. Read it; then work on it, re-date it or close it in its notebook.

  git -C ~/src/notebook show HEAD:notebook/tasks/2026-12/publish-guide.md --

read, runs here (testhost)
ends when the task's surface_on moves past today, or the task is no longer active

details
  kind   task.review
  short  8375ed
  id     task:git.example.org/daniel/notebook:notebook/tasks/2026-12/publish-guide.md
  repo   git.example.org/daniel/notebook
  at     2027-01-02
  rev    f1810ac513c1

facts
  commit      [..]  facts:notebook/tasks/tasks.facts.json, now
  due           2027-01-02                                              facts:notebook/tasks/tasks.facts.json, now
  overdue_days  3                                                       local date, now
  path          ~/src/notebook/notebook/tasks/2026-12/publish-guide.md  facts:notebook/tasks/tasks.facts.json, now
  review_on     2027-01-10                                              facts:notebook/tasks/tasks.facts.json, now
  status        ready                                                   facts:notebook/tasks/tasks.facts.json, now
  surface_on    2027-01-02                                              facts:notebook/tasks/tasks.facts.json, now
  task          notebook/tasks/2026-12/publish-guide.md                 facts:notebook/tasks/tasks.facts.json, now
  title         Publish the setup guide                                 facts:notebook/tasks/tasks.facts.json, now
  tree_path     notebook/tasks/2026-12/publish-guide.md                 facts:notebook/tasks/tasks.facts.json, now
  updated       2026-12-18                                              facts:notebook/tasks/tasks.facts.json, now

```

In `grove/1`, the item's facts are as the document has them, each with its source and when it was read, and the step
is argv:

```console
$ grove show task:git.example.org/daniel/notebook:notebook/tasks/2026-12/orchestrator-sampling.md --json
{
  "schema": "grove/1",
  "command": "show",
  "host": "testhost",
  "observed_at": "[..]",
  "item": {
    "id": "task:git.example.org/daniel/notebook:notebook/tasks/2026-12/orchestrator-sampling.md",
    "short": "79fff0",
    "rev": "[..]",
    "kind": "task.review",
    "verb": "Read task",
    "group": "tasks",
    "tier": "needs_you",
    "title": "notebook: review orchestrator-sampling (review_on 2027-01-05)",
...
    "next": [
      {
        "argv": [
          "git",
          "-C",
          "[HOME]/src/notebook",
          "show",
          "HEAD:notebook/tasks/2026-12/orchestrator-sampling.md",
          "--"
        ],
        "cwd": "[HOME]/src/notebook",
        "class": "read"
      }
    ],
...
}

```

`stray` commits a valid `tasks/1` document whose two surfaced tasks name paths that are not files at its `HEAD`.
They are items with nothing to run (`none`), and each one's sentence says why: "Its path, ../../.ssh/id_ed25519, is
not a file at HEAD, so grove has nothing to run".

```console
$ grove inbox stray
? 3
tasks
  dd0f3d  Read task  stray: review id_ed25519 (due 2027-01-04, overdue 1 d)  none
  3b9a58  Read task  stray: review gone (review_on 2027-01-05)               none

2 need you: 2 tasks
? runs: pot not found on PATH
? pins: tuteur not found on PATH
? facts: broken: bad.facts.json: not JSON: EOF while parsing a list at line 2 column 0; broken: big.facts.json: over 1 MiB; broken: notebook/schema.facts.json: not tasks/1: tasks is missing

```

The path stays a fact, shown, and `grove do` has nothing to run (exit 10):

```console
$ grove show dd0f3d
Read task · stray: review id_ed25519 (due 2027-01-04, overdue 1 d)
The task "Read a key" (ready) asks to be looked at: it was due 2027-01-04, 1 day ago. Its path, ../../.ssh/id_ed25519, is not a file at HEAD, so grove has nothing to run: look at the notebook's tasks.

nothing to run

ends when the task's surface_on moves past today, or the task is no longer active

details
  kind   task.review
  short  dd0f3d
  id     task:git.example.org/daniel/stray:../../.ssh/id_ed25519
  repo   git.example.org/daniel/stray
  at     2027-01-04
  rev    a78cfa7b2904

facts
  commit        [..]  facts:stray.facts.json, now
  due           2027-01-04                                facts:stray.facts.json, now
  overdue_days  1                                         local date, now
  path          -                                         facts:stray.facts.json, now
  review_on     -                                         facts:stray.facts.json, now
  status        ready                                     facts:stray.facts.json, now
  surface_on    2027-01-04                                facts:stray.facts.json, now
  task          outside                                   facts:stray.facts.json, now
  title         Read a key                                facts:stray.facts.json, now
  tree_path     ../../.ssh/id_ed25519                     facts:stray.facts.json, now
  updated       2026-12-20                                facts:stray.facts.json, now

$ grove do dd0f3d --execute
? 10
task.review  dd0f3d  stray: review id_ed25519 (due 2027-01-04, overdue 1 d)
  on testhost, class none
not run: there is nothing to run

```

`broken`'s documents give no items, and the source says why:

```console
$ grove inbox broken
? 3
nothing needs you
? runs: pot not found on PATH
? pins: tuteur not found on PATH
? facts: broken: bad.facts.json: not JSON: EOF while parsing a list at line 2 column 0; broken: big.facts.json: over 1 MiB; broken: notebook/schema.facts.json: not tasks/1: tasks is missing

```

`grove do` prints the task as committed (a `read` step runs on one key, or without a terminal with `--execute`):

```console
$ grove do 8375 --execute
task.review  8375ed  notebook: review publish-guide (due 2027-01-02, overdue 3 d)
  on testhost, class read
  1  git -C ~/src/notebook show HEAD:notebook/tasks/2026-12/publish-guide.md --
step 1 of 1: git -C ~/src/notebook show HEAD:notebook/tasks/2026-12/publish-guide.md --
---
title: publish-guide
---

The task publish-guide.
step 1 of 1: exit 0
still in the inbox: grove show 8375ed

```
