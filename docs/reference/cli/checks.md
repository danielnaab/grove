---
status: draft
sources:
  - "grove commit facts note (docs/concepts/commit-facts.md), §2-§5, decided by Daniel 2026-12-24"
  - "pot's check/1 and exports/1 (tests/contracts/check-1.schema.json, exports-1.schema.json; tests/contracts/README.md)"
  - tests/fixtures/world.sh, section checks (the world these transcripts run in)
---

# Gate results: `check/1` notes and `exports/1`

A gate's result cannot be committed in the commit it describes, so pot writes it as a **git note on the tree** the
gate ran on, one JSON line per run, under the contract **`check/1`** in `refs/notes/facts/check-1`
([commit facts](../../concepts/commit-facts.md)). A repository also commits **`exports/1`** (`exports.facts.json`,
generated from its kits): which recipes it has, and which of them produce `check/1`. grove reads both through its
[repository facts](facts.md) store and changes nothing to read them: it never merges, adds or appends a note on a
read, and nothing in a note or an export is run.

grove reads the note on the main checkout's `HEAD^{tree}`: a merge whose tree is the one that was checked (an
up-to-date branch merged) still carries the result. It reads every `refs/notes/facts/NAME-MAJOR` and every
remote-tracking `refs/notes/remotes/REMOTE/facts/NAME-MAJOR` (what [`grove sync`](sync.md) fetches), and joins their
lines into one document per name, an identical line once, remembering who held each line (`local`, `origin`, …).

Each line is checked on its own. A line that is not `check/1`'s shape (`outcome` is `pass` exactly when `exit` is 0,
both times are `YYYY-MM-DDTHH:MM:SSZ`, …) gives nothing and makes the command partial (exit 3), naming the ref and
the line; the other lines still count. Fields grove does not know are ignored. A note blob over 1 MiB is not read
(`note over 1 MiB`), nor are a repository's notes refs past the 64th, or notes past the 8 MiB the repository's facts
share with its committed documents. A notes ref whose name is not `NAME-MAJOR` is listed as unknown and read no
further; one of a contract grove does not know is listed, with nothing read into items.

These transcripts run in the checks world (`tests/fixtures/world.sh DIR checks`). `gated` commits `exports/1` and
its `HEAD` is a merge of an up-to-date branch, whose tree has two lines: a fail on this host (`testhost`, in the local
notes ref, at 09:00) and a pass on `platform-vm` (in `origin`'s, fetched, at 10:03). `oddnotes` holds what grove
cannot read beside what it can.

## `grove status`: the facts section

The facts section is headed by the commit the facts were read at and, when notes were read, its tree. A notes
document is one row: its contract, its producer (as its first valid `check/1` line says), for `check/1` the newest line of each
export (by `ended_at`, ties by host, then run), and its source, `notes:REF` with the refs that held a note on the
tree. The `exports/1` row counts the recipes and those that produce `check/1`. Here the pass from `platform-vm` is
newer than the fail on this host, so the gate is green:

```console
$ grove status gated
gated  daniel/gated  ~/src/gated

~/src/gated
...

repository
...

facts at 057614a5, tree 1195a225
  exports/1   pot 0.15.0  2 recipes, 1 produces check/1                  facts:exports.facts.json, now
  check/1     pot 0.15.0  gate pass (platform-vm, run 7c1e, 2026-12-24)  notes:refs/notes/facts/check-1 (local, origin), now

```

`unrun`'s `HEAD` merged a branch that had diverged, so its tree is not the one the gate ran on: the note is on the
branch tip's tree, and `HEAD^{tree}` has none. There is no `check/1` row, as for a repository that was never gated:

```console
$ grove status unrun
unrun  daniel/unrun  ~/src/unrun

~/src/unrun
...

repository
...

facts at f7ef9d2c
  exports/1   pot 0.15.0  5 recipes, 3 produce check/1  facts:exports.facts.json, now

```

What grove could not read in a note is a `?` line under its row, and the command exits 3. In `oddnotes`, the
`check/1` note's second line says `pass` with exit 1; the other two lines still count. `big-1`'s note is over 1 MiB,
`review/1` is a contract grove does not know, and `Odd` is not `NAME-MAJOR`:

```console
$ grove status oddnotes
? 3
oddnotes  ~/src/oddnotes

~/src/oddnotes
...

repository
...

facts at 8ca5738c, tree 36eefabd
  ?                                                                                                                   notes:refs/notes/facts/Odd: not NAME-MAJOR: not read, now
  big/1                                                                                                               notes:refs/notes/facts/big-1 (local), now
    ? refs/notes/facts/big-1: note over 1 MiB
  check/1     pot 0.15.0   gate fail (testhost, run ZZZZ, 2026-12-24); lint pass (platform-vm, run 1a2b, 2026-12-24)  notes:refs/notes/facts/check-1 (local), now
    ? refs/notes/facts/check-1 line 2: not check/1: outcome is pass but exit is not 0
  review/1    no producer                                                                                             notes:refs/notes/facts/review-1 (local), now

```

In `--json`, a notes document has `path` (the local ref's name, which names the document whichever refs held it),
`tree`, `held_by` (who held a note on the tree) and `problems` (each ref not read and each invalid line, as `REF:
why` and `REF line N: why`), beside the fields every document has:

```console
$ grove status oddnotes --json
? 3
{
  "schema": "grove/1",
  "command": "status",
  "repo": {
...
  },
  "facts": {
    "commit": "8ca5738c808f5966b21cce91288dcc4171cb311a",
    "documents": [
      {
        "path": "refs/notes/facts/Odd",
        "contract": null,
        "producer": null,
        "blob": "",
        "commit": "8ca5738c808f5966b21cce91288dcc4171cb311a",
        "tree": "36eefabd929dbba6d69b34f7d8f02c43499703ce",
        "held_by": [],
        "problems": [],
        "unknown": "not NAME-MAJOR: not read",
        "source": "notes:refs/notes/facts/Odd",
        "observed_at": "[..]"
      },
      {
        "path": "refs/notes/facts/big-1",
        "contract": "big/1",
        "producer": null,
        "blob": "c6518c4d0dc1b7c3e2b8251e1fa715be0837638b",
        "commit": "8ca5738c808f5966b21cce91288dcc4171cb311a",
        "tree": "36eefabd929dbba6d69b34f7d8f02c43499703ce",
        "held_by": [
          "local"
        ],
        "problems": [
          "refs/notes/facts/big-1: note over 1 MiB"
        ],
        "source": "notes:refs/notes/facts/big-1",
        "observed_at": "[..]"
      },
      {
        "path": "refs/notes/facts/check-1",
        "contract": "check/1",
        "producer": {
          "tool": "pot",
          "version": "0.15.0"
        },
        "blob": "6ca68dac139d1a2014ca930498181103ad136c0a",
        "commit": "8ca5738c808f5966b21cce91288dcc4171cb311a",
        "tree": "36eefabd929dbba6d69b34f7d8f02c43499703ce",
        "held_by": [
          "local"
        ],
        "summary": "gate fail (testhost, run ZZZZ, 2026-12-24); lint pass (platform-vm, run 1a2b, 2026-12-24)",
        "problems": [
          "refs/notes/facts/check-1 line 2: not check/1: outcome is pass but exit is not 0"
        ],
        "source": "notes:refs/notes/facts/check-1",
        "observed_at": "[..]"
      },
      {
        "path": "refs/notes/facts/review-1",
        "contract": "review/1",
        "producer": null,
        "blob": "9568073825e163d899248239fd33542e30f124ac",
        "commit": "8ca5738c808f5966b21cce91288dcc4171cb311a",
        "tree": "36eefabd929dbba6d69b34f7d8f02c43499703ce",
        "held_by": [
          "local"
        ],
        "problems": [],
        "source": "notes:refs/notes/facts/review-1",
        "observed_at": "[..]"
      }
    ],
    "source": "facts",
    "observed_at": "[..]"
  },
  "sources": {
    "git": {
      "state": "ok"
    },
    "tuteur": {
      "state": "absent",
      "detail": "tuteur not found on PATH"
    },
    "pot": {
      "state": "absent",
      "detail": "pot not found on PATH"
    }
  }
}

```

## `grove facts`: the lines

`grove facts [ADDRESS] [--contract check/1]` prints each notes document under its header line (repository, ref,
contract, producer, the commit and its tree), then the refs that held a note on the tree (with the note's blob), then
its lines, parsed: for `check/1` the export, outcome, exit, host, run and `ended_at`, and who held the line.

```console
$ grove facts gated --contract check/1
gated  refs/notes/facts/check-1  check/1  pot 0.15.0  at 057614a5, tree 1195a225
  refs
    local   refs/notes/facts/check-1                 note 0ac20cbb
    origin  refs/notes/remotes/origin/facts/check-1  note d775ade1
  lines
    gate  fail  exit 1  testhost     run 0a1b  2026-12-24T09:00:00Z  local
    gate  pass  exit 0  platform-vm  run 7c1e  2026-12-24T10:03:40Z  origin

1 document in 1 repo for --contract check/1

```

Lines from several hosts are one note; each is a run, and the summary in `grove status` takes the newest of each
export (here mac's fail of `gate`, after platform-vm's pass):

```console
$ grove facts failing --contract check/1
failing  refs/notes/facts/check-1  check/1  pot 0.15.0  at 4687a10b, tree 7d5179a3
  refs
    local  refs/notes/facts/check-1  note 22d762ef
  lines
    gate  pass  exit 0  platform-vm  run 7c1e  2026-12-24T10:03:40Z  local
    gate  fail  exit 1  mac          run a03f  2026-12-24T11:21:52Z  local
    lint  fail  exit 2  testhost     run 0b2d  2026-12-24T12:00:09Z  local

1 document in 1 repo for --contract check/1

```

In `--json`, `document` is the note: its `tree`, its `refs` (each with `held_by`, the notes ref's `commit` and the
note's `blob`), and its `lines`, each the line as written (`line`) with `held_by`, or, for one grove could not read,
where it was (`at`) and why (`unknown`):

```console
$ grove facts gated --contract check/1 --json
{
  "schema": "grove/1",
  "command": "facts",
  "repos": [
    {
      "name": "gated",
      "path": "[HOME]/src/gated",
      "commit": "057614a578803702c99dba6754e036dadba9b082",
      "documents": [
        {
          "path": "refs/notes/facts/check-1",
          "contract": "check/1",
          "producer": {
            "tool": "pot",
            "version": "0.15.0"
          },
          "blob": "0ac20cbb51a24a76cda6a0ba51592b0c3ee36553",
          "commit": "057614a578803702c99dba6754e036dadba9b082",
          "tree": "1195a225b585d19d6b8cb974854dc24174c5c4c5",
          "held_by": [
            "local",
            "origin"
          ],
          "document": {
            "lines": [
              {
                "held_by": [
                  "local"
                ],
                "line": {
                  "contract": "check/1",
                  "ended_at": "2026-12-24T09:00:00Z",
                  "exit": 1,
                  "export": "gate",
                  "host": "testhost",
                  "kit": "self",
                  "outcome": "fail",
                  "params_digest": "sha256-RBNvo1WzZ4oRRq0W9+hknpT7T8If536DEMBg9hyq/4o=",
                  "producer": {
                    "tool": "pot",
                    "version": "0.15.0"
                  },
                  "run": "0a1b",
                  "started_at": "2026-12-24T08:58:00Z"
                }
              },
              {
                "held_by": [
                  "origin"
                ],
                "line": {
                  "contract": "check/1",
                  "ended_at": "2026-12-24T10:03:40Z",
                  "exit": 0,
                  "export": "gate",
                  "host": "platform-vm",
                  "kit": "self",
                  "outcome": "pass",
                  "params_digest": "sha256-RBNvo1WzZ4oRRq0W9+hknpT7T8If536DEMBg9hyq/4o=",
                  "producer": {
                    "tool": "pot",
                    "version": "0.15.0"
                  },
                  "run": "7c1e",
                  "started_at": "2026-12-24T10:02:11Z"
                }
              }
            ],
            "refs": [
              {
                "blob": "0ac20cbb51a24a76cda6a0ba51592b0c3ee36553",
                "commit": "28ebd8701ff91fca356d72469d5faa0ad19fb88b",
                "held_by": "local",
                "ref": "refs/notes/facts/check-1"
              },
              {
                "blob": "d775ade12cc31df8dc597a21e664d122618ab8bf",
                "commit": "d745144fa007a1b165e7f86116f0e0d5847fd74b",
                "held_by": "origin",
                "ref": "refs/notes/remotes/origin/facts/check-1"
              }
            ],
            "tree": "1195a225b585d19d6b8cb974854dc24174c5c4c5"
          },
          "problems": [],
          "source": "notes:refs/notes/facts/check-1",
          "observed_at": "[..]"
        }
      ],
      "source": "facts",
      "observed_at": "[..]"
    }
  ]
}

```

A line of a contract grove does not know is printed as written, on one line; a line grove could not read is `?` with
where it was and why, and a ref whose note was not read is `?` under the refs. A document with such a problem is
partial, and so is the command:

```console
$ grove facts oddnotes
? 3
oddnotes  refs/notes/facts/Odd  ?  at 8ca5738c, tree 36eefabd
  ? not NAME-MAJOR: not read

oddnotes  refs/notes/facts/big-1  big/1  at 8ca5738c, tree 36eefabd
  refs
    local  refs/notes/facts/big-1  note c6518c4d
    ? refs/notes/facts/big-1: note over 1 MiB

oddnotes  refs/notes/facts/check-1  check/1  pot 0.15.0  at 8ca5738c, tree 36eefabd
  refs
    local  refs/notes/facts/check-1  note 6ca68dac
  lines
    lint  pass  exit 0  platform-vm  run 1a2b  2026-12-24T10:01:00Z  local
    ? refs/notes/facts/check-1 line 2: not check/1: outcome is pass but exit is not 0  local
    gate  fail  exit 1  testhost     run ZZZZ  2026-12-24T11:01:00Z  local

oddnotes  refs/notes/facts/review-1  review/1  no producer  at 8ca5738c, tree 36eefabd
  refs
    local  refs/notes/facts/review-1  note 95680738
  lines
    {"contract":"review/1","verdict":"ok"}  local

4 documents in 1 repo, 1 unknown, 2 partial

```

## The inbox

(The lead writes this section: `check.failed`, `check.unrun` and `facts.unpushed`.)
