---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §2 Handles, §3 and §7, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - "G2.1 UX pass, slice 2: the detail pane leads with a sentence and the command, details behind a toggle (Daniel, 2026-12-01; docs/concepts/inbox.md §13)"
  - "Who acts first (docs/concepts/tiers.md §7.5): the tier's words on the class line; Daniel accepted 2026-12-12"
---

# grove show

`grove show ITEM [--json]` shows one [inbox](inbox.md) item in full. It leads with what a person needs: the verb
and title, one plain sentence (what happened, what you would do), the command, with `cd DIR` on a line of its own,
then its class, where it runs (with who acts first when it is not you: `for agents`, or `on HOST` for another host's
item; the JSON's `tier`) and when it ends. Then the alternatives (`also`), each with its key for [`grove do
ITEM --alt KEY`](do.md), and the details: kind, handle, id, repository, what is signed, `rev`, and the facts with
their sources and ages. The dashboard's detail pane shows the same lead, with the details behind `i`. ITEM is a
full id or a unique prefix of 4 or more hex digits of its `short`. The inbox is derived afresh, so an item that
has ended is not found.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`.

```console
$ grove show 40c7
Review run · beta: pot run a1b2 in review, 2 commits (1 unsigned)
pot run a1b2 ended with 2 commits waiting for review. Fetch them into your checkout to look at them (pot review).

  cd ~/src/beta
  pot review a1b2 --fetch

read, runs here (testhost)
ends when the run is fetched or discarded

also (grove do 40c7fd --alt KEY)
  show     Show run     read   cd ~/src/beta && pot review a1b2
  log      Run log      read   cd ~/src/beta && pot runs a1b2
  discard  Discard run  local  cd ~/src/beta && pot review a1b2 --discard

details
  kind   run.review
  short  40c7fd
  id     run:testhost:a1b2:2026-11-20T09:00:00
  repo   git.example.org/daniel/beta
  at     2026-11-20T09:30:00
  rev    89815fcb827e

facts
  attention  1 unsigned           pot, now
  commits    total 2, unsigned 1  pot, now
  ended      2026-11-20T09:30:00  pot, now
  run        a1b2                 pot, now
  started    2026-11-20T09:00:00  pot, now
  state      review               pot, now
  workspace  ~/src/beta           pot, now

```

An item someone else acts on first says so after its class: kit's unreleased commit is for an agent to prepare
(the [tiers](inbox.md#four-tiers)):

```console
$ grove show 105d
Prepare release · kit: 1 unreleased commit since v1.1.0
...
push, runs here (testhost) · for agents
...

```

By full id, with `--json` (pot's stop in alpha; the older stop there, `c3d4`, is superseded by it):

```console
$ grove show stop:testhost:repo:git.example.org/daniel/alpha --json
{
  "schema": "grove/1",
  "command": "show",
  "host": "testhost",
  "observed_at": "[..]",
  "item": {
    "id": "stop:testhost:repo:git.example.org/daniel/alpha",
    "short": "541a0c",
    "rev": "be951eeae0ae",
    "kind": "run.stopped",
    "verb": "Grant",
    "group": "runs",
    "tier": "needs_you",
    "title": "alpha: pot run e5f6 stopped for a grant",
    "sentence": "pot run e5f6 stopped: it needs a grant. Grant it if you want it to run, then start it again.",
    "repo": "git.example.org/daniel/alpha",
    "at": "2026-11-19T08:00:00",
    "facts": {
      "fix": {
        "value": "pot grant agent",
        "source": "pot",
        "observed_at": "[..]"
      },
      "granted_since": {
        "value": false,
        "source": "pot",
        "observed_at": "[..]"
      },
      "reason": {
        "value": "grant",
        "source": "pot",
        "observed_at": "[..]"
      },
      "run": {
        "value": "e5f6",
        "source": "pot",
        "observed_at": "[..]"
      },
      "started": {
        "value": "2026-11-19T08:00:00",
        "source": "pot",
        "observed_at": "[..]"
      },
      "supersedes": {
        "value": [
          "c3d4"
        ],
        "source": "pot",
        "observed_at": "[..]"
      },
      "wanted": {
        "value": [
          "root:agent@fixture sha256:2222bbbb"
        ],
        "source": "pot",
        "observed_at": "[..]"
      },
      "workspace": {
        "value": "[HOME]/src/alpha",
        "source": "pot",
        "observed_at": "[..]"
      }
    },
    "class": "sign",
    "where": "testhost",
    "runs_here": true,
    "why_not": null,
    "next": [
      {
        "argv": [
          "pot",
          "grant",
          "agent"
        ],
        "cwd": "[HOME]/src/alpha",
        "class": "sign"
      }
    ],
    "alternatives": [
      {
        "key": "log",
        "verb": "Run log",
        "class": "read",
        "next": [
          {
            "argv": [
              "pot",
              "runs",
              "e5f6"
            ],
            "cwd": "[HOME]/src/alpha",
            "class": "read"
          }
        ]
      }
    ],
    "hidden": null,
    "ends_when": "a grant covers it, a newer run of the workspace starts, or its checkout is removed"
  }
}

```

A landing plan that is signed and stopped at its tag: landing it signs the tag, so `signs` lists it:

```console
$ grove show 7467
Land plan · plan 2026-11-29-site-1.0.1: stopped, 1 of 2 entries landed
A landing plan is signed and has not landed. Land it.

  cd ~/records/landing/2026-11
  asst land --plan 2026-11-29-site-1.0.1.md --sign-tags

merge, runs here (testhost)
signs ~/records/landing/2026-11/2026-11-29-site-1.0.1.md
ends when the lander's outcome says every entry landed, or every entry is settled

details
  kind   plan.land
  short  74675d
  id     plan:2026-11-29-site-1.0.1
  at     2026-11-29T15:00:00Z
  signs  ~/records/landing/2026-11/2026-11-29-site-1.0.1.md
         sha256 [..], the plan at HEAD
         namespace git, key ~/keys/person.pub
         tag v9.9.9 at aaaaaaaaaaaa
  rev    [..]

facts
  created    2026-11-29T15:00:00Z                                                                                                                landing plan, now
  entries    merge git.example.org/daniel/site#3 main -> aaaaaaaaaaaa, tag git.example.org/daniel/site v9.9.9 at aaaaaaaaaaaa                    landing plan, now
  expires    2099-01-01T00:00:00Z                                                                                                                landing plan, now
  outcome    landed 1, of 2, signer daniel@person, stopped entry 2 is a tag for the person key                                                   landing outcome, now
  path       ~/records/landing/2026-11/2026-11-29-site-1.0.1.md                                                                                  landing plan, now
  settled    merge git.example.org/daniel/site#3 main -> aaaaaaaaaaaa: unknown; tag git.example.org/daniel/site v9.9.9 at aaaaaaaaaaaa: unknown  git and forge facts, now
  sha256     matches_head true, sha256 20383bff8df3d00e689deef13958a2dd7260caac253ef955df332a11e11da65d                                          landing plan, now
  signature  present                                                                                                                             landing plan, now

```

## Errors

```console
$ grove show 0000
? 1
grove: no item 0000 in the inbox (it may have ended)
  try: grove inbox

$ grove show 40
? 1
grove: an item handle needs at least 4 hex digits: 40
  try: grove inbox

```
