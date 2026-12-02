---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §2 Handles, §3 and §7, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
---

# grove show

`grove show ITEM [--json]` shows one [inbox](inbox.md) item in full: its facts with their sources and ages, its
steps, its class and where it may run. ITEM is a full id or a unique prefix of 4 or more hex digits of its
`short`. The inbox is derived afresh, so an item that has ended is not found.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`.

```console
$ grove show 40c7
run.review  40c7fd  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  id         run:testhost:a1b2:2026-11-20T09:00:00
  repo       git.example.org/daniel/beta
  at         2026-11-20T09:30:00
  class      read, runs here (testhost)
  next       cd ~/src/beta && pot review a1b2 --fetch
  ends when  the run is fetched or discarded
  rev        89815fcb827e

facts
  attention  1 unsigned           pot, now
  commits    total 2, unsigned 1  pot, now
  ended      2026-11-20T09:30:00  pot, now
  run        a1b2                 pot, now
  started    2026-11-20T09:00:00  pot, now
  state      review               pot, now
  workspace  ~/src/beta           pot, now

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
    "group": "runs",
    "tier": "needs_you",
    "title": "alpha: pot run e5f6 stopped for a grant",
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
    "hidden": null,
    "ends_when": "a grant covers it, or a newer run of the workspace starts"
  }
}

```

A landing plan that is signed and stopped at its tag: landing it signs the tag, so `signs` lists it:

```console
$ grove show 7467
plan.land  74675d  plan 2026-11-29-site-1.0.1: stopped, 1 of 2 entries landed
  id         plan:2026-11-29-site-1.0.1
  at         2026-11-29T15:00:00Z
  class      merge, runs here (testhost)
  next       cd ~/records/landing/2026-11 && asst land --plan 2026-11-29-site-1.0.1.md --sign-tags
  signs      ~/records/landing/2026-11/2026-11-29-site-1.0.1.md
             sha256 [..], the plan at HEAD
             namespace git, key ~/keys/person.pub
             tag v9.9.9 at aaaaaaaaaaaa
  ends when  the lander's outcome says every entry landed
  rev        [..]

facts
  created    2026-11-29T15:00:00Z                                                                                              landing plan, now
  entries    merge git.example.org/daniel/site#3 main -> aaaaaaaaaaaa, tag git.example.org/daniel/site v9.9.9 at aaaaaaaaaaaa  landing plan, now
  expires    2099-01-01T00:00:00Z                                                                                              landing plan, now
  outcome    landed 1, of 2, signer daniel@person, stopped entry 2 is a tag for the person key                                 landing outcome, now
  path       ~/records/landing/2026-11/2026-11-29-site-1.0.1.md                                                                landing plan, now
  sha256     matches_head true, sha256 20383bff8df3d00e689deef13958a2dd7260caac253ef955df332a11e11da65d                        landing plan, now
  signature  present                                                                                                           landing plan, now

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
