---
status: draft
sources:
  - "docs/concepts/repository-facts.md §1-§3 (discovery at HEAD, the document, grove status's facts section and grove facts)"
  - "Daniel's decisions, 2026-12-23 (repository-facts note §7: grove facts is in step 1)"
  - tests/fixtures/world.sh, section facts (the world these transcripts run in; today is pinned to 2027-01-05)
---

# Repository facts: `grove facts` and `grove status`

A repository can commit facts of its own: a JSON document whose file name ends in `.facts.json`, at any depth,
naming its `contract` (`NAME/MAJOR`) and its `producer`. grove reads them at the main checkout's `HEAD`, never the
working tree and never a worktree's branch, and changes nothing to read them. A document is shown, never run. Only
regular files are documents (a symlink or submodule of that name is skipped). A document over 1 MiB is not read, nor
are a repository's documents past the 64th or past 8 MiB in all: each of those is unknown, and the command partial.
Facts about a tree that come from running something, such as a gate's result (`check/1`), are git notes on the tree
instead; both commands read them beside the committed documents, sharing the 8 MiB ([gate results](checks.md)).

These transcripts run in the facts world (`tests/fixtures/world.sh DIR facts`), with today pinned to 2027-01-05.
`notebook` commits a `tasks/1` document (notebook-kit's tasks) and a `build-info/1` one, a contract grove does not
know. Its working tree has an uncommitted edit of the tasks document, and its worktree commits another one; neither is
read.

## `grove status`: the facts section

`grove status REPO` ends with a section **facts**, headed by the commit the documents were read at. Each row is one
document: its contract, its producer (as it says; shown, never trusted), a one-line summary for a contract grove
knows, and its source (`facts:PATH`, the path in the tree) and age. A contract grove does not know is listed without
a summary.

```console
$ grove status notebook
notebook  daniel/notebook  ~/src/notebook

~/src/notebook
...

~/src/worktrees/notebook/draft  (worktree)
...

repository
...

facts at [..]
  build-info/1  builder 0.1.0                              facts:build/info.facts.json, now
  tasks/1       notebook-kit 3.3.0  4 active, 3 to review  facts:notebook/tasks/tasks.facts.json, now

```

A document grove cannot read is `?`, with the reason: it is not JSON, it is over 1 MiB (not read at all), or it
fails the schema of a contract grove knows. The rest of the output is still valid, so the command exits 3
(partial):

```console
$ grove status broken
? 3
broken  ~/src/broken

~/src/broken
  branch      main   git, now
  tree        clean  git, now
  upstream    none   git, now
  pins        ?      tuteur: not found on PATH, now
  runs        ?      pot: not found on PATH, now

repository
  fetched     no remotes     FETCH_HEAD, now
  remote      none           git config, now
  forge       none           git config, now
  tags        none           grove.toml, now
  production  no             grove.toml, now
  last sync   none recorded  grove state, now

facts at [..]
  ?                                 facts:bad.facts.json: not JSON: EOF while parsing a list at line 2 column 0, now
  ?                                 facts:big.facts.json: over 1 MiB, now
  tasks/1     notebook-kit 3.3.0    facts:notebook/schema.facts.json: not tasks/1: tasks is missing, now

```

A repository that commits no facts says so, and is not partial:

```console
$ grove status plain
plain  ~/src/plain

~/src/plain
  branch      main   git, now
  tree        clean  git, now
  upstream    none   git, now
  pins        ?      tuteur: not found on PATH, now
  runs        ?      pot: not found on PATH, now

repository
  fetched     no remotes     FETCH_HEAD, now
  remote      none           git config, now
  forge       none           git config, now
  tags        none           grove.toml, now
  production  no             grove.toml, now
  last sync   none recorded  grove state, now

facts at [..]
  none        facts, now

```

In `--json`, the status body gets a member `facts`: the commit, and each document with its path, contract,
producer, blob, commit, `source` and `observed_at`, and `summary` for a contract grove knows (`unknown` with the
reason, when grove could not read it).

```console
$ grove status notebook --json
{
  "schema": "grove/1",
  "command": "status",
  "repo": {
...
  },
  "facts": {
    "commit": "[..]",
    "documents": [
      {
        "path": "build/info.facts.json",
        "contract": "build-info/1",
        "producer": {
          "tool": "builder",
          "version": "0.1.0"
        },
        "blob": "[..]",
        "commit": "[..]",
        "source": "facts:build/info.facts.json",
        "observed_at": "[..]"
      },
      {
        "path": "notebook/tasks/tasks.facts.json",
        "contract": "tasks/1",
        "producer": {
          "tool": "notebook-kit",
          "version": "3.3.0"
        },
        "blob": "[..]",
        "commit": "[..]",
        "summary": "4 active, 3 to review",
        "source": "facts:notebook/tasks/tasks.facts.json",
        "observed_at": "[..]"
      }
    ],
    "source": "facts",
    "observed_at": "[..]"
  },
  "sources": {
...
  }
}

```

## `grove facts`: the documents themselves

`grove facts [ADDRESS] [--contract NAME/MAJOR] [--json]` prints the documents as parsed (keys sorted, numbers as
serde_json reads them), for a person who wants to see what a repository says, or an agent that wants the data rather
than inbox items. ADDRESS is as for `grove ls` (default: every repository). Each document is headed by its
repository, path, contract, producer and the commit it was read at; repositories without documents are counted in
the summary line, not listed.

```console
$ grove facts notebook --contract build-info/1
notebook  build/info.facts.json  build-info/1  builder 0.1.0  at [..]
  {
    "built": "2026-12-30",
    "contract": "build-info/1",
    "producer": {
      "tool": "builder",
      "version": "0.1.0"
    }
  }

1 document in 1 repo for --contract build-info/1

```

Every repository:

```console
$ grove facts
? 3
broken  bad.facts.json  ?  at [..]
  ? not JSON: [..]

broken  big.facts.json  ?  at [..]
  ? over 1 MiB

broken  notebook/schema.facts.json  tasks/1  notebook-kit 3.3.0  at [..]
  ? not tasks/1: [..]

notebook  build/info.facts.json  build-info/1  builder 0.1.0  at [..]
...

notebook  notebook/tasks/tasks.facts.json  tasks/1  notebook-kit 3.3.0  at [..]
...

stray  stray.facts.json  tasks/1  notebook-kit 3.3.0  at [..]
...

6 documents in 3 of 9 repos, 3 unknown

```

A document grove cannot read is listed with its reason, and the command exits 3. `--contract` keeps the documents
whose contract could not be read too, since any of them may be the one asked for:

```console
$ grove facts broken --contract tasks/1
? 3
broken  bad.facts.json  ?  at [..]
  ? not JSON: [..]

broken  big.facts.json  ?  at [..]
  ? over 1 MiB

broken  notebook/schema.facts.json  tasks/1  notebook-kit 3.3.0  at [..]
  ? not tasks/1: [..]

3 documents in 1 repo for --contract tasks/1, 3 unknown

$ grove facts plain
no documents in 1 repo

```

### JSON

Each repository named, with the commit its documents were read at, and each document wrapped with its `source`,
`observed_at`, commit, path, contract and producer, and either `document` (the committed JSON, as parsed: grove
writes its keys in sorted order) or `unknown` (why grove could not read it).

```console
$ grove facts notebook --contract tasks/1 --json
{
  "schema": "grove/1",
  "command": "facts",
  "repos": [
    {
      "name": "notebook",
      "path": "[HOME]/src/notebook",
      "commit": "[..]",
      "documents": [
        {
          "path": "notebook/tasks/tasks.facts.json",
          "contract": "tasks/1",
          "producer": {
            "tool": "notebook-kit",
            "version": "3.3.0"
          },
          "blob": "[..]",
          "commit": "[..]",
          "document": {
            "contract": "tasks/1",
            "producer": {
              "tool": "notebook-kit",
              "version": "3.3.0"
            },
            "skipped": [],
            "tasks": [
...
            ],
            "tasks_path": "notebook/tasks"
          },
          "source": "facts:notebook/tasks/tasks.facts.json",
          "observed_at": "[..]"
        }
      ],
      "source": "facts",
      "observed_at": "[..]"
    }
  ]
}

```

## Errors

`--contract` takes `NAME/MAJOR`. Anything else is a usage error:

```console
$ grove facts --contract tasks
? 1
grove: --contract takes NAME/MAJOR, such as tasks/1, not tasks
  try: grove facts --help

$ grove facts --contract tasks --json
? 1
{
  "schema": "grove/1",
  "command": "facts",
  "error": {
    "message": "--contract takes NAME/MAJOR, such as tasks/1, not tasks",
    "try": "grove facts --help"
  }
}

$ grove facts zeta
? 1
grove: no repository named zeta
  try: grove ls

```

`grove facts .` from inside a checkout or one of its worktrees (the facts are always the main checkout's `HEAD`'s) is
covered by the integration tests, because a transcript cannot change directory.
