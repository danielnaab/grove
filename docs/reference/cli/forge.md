---
status: draft
sources:
  - grove forge adapters note (docs/concepts/forge.md, grove#5), §5-§7, §11 and §12, decided by Daniel 2026-12-01
  - tests/fixtures/forge/README.md (the fake forges these transcripts run against)
---

# grove forge

`grove forge [ADDRESS] [--refresh | --cached] [--json]` shows what the forges in `[forges]` say about your
repositories: open pull requests, the reviews they request of you, and CI on each pull request's head and on each
default branch. grove reads forges only (every request is a `GET`); merges, re-runs and comments stay with `fj`,
`gh` and `asst land --plan`.

- **Which repositories:** those whose primary remote is on a configured forge (its `url`'s host, or one of its
  `hosts`), owned by one of its `owners`, and not named by its `skip`. Their identity is the forge's URL plus
  `owner/name`, whatever host the remote spells (`ssh://git@platform-vm:2222/daniel/wiki.git` is
  `git.example.org/daniel/wiki`).
- **When grove asks the forge:** it serves its cache while the last refresh is younger than 5 minutes, else it
  refreshes first. `--refresh` refreshes now; `--cached` never touches the network. GitHub answers unchanged lists
  with a 304 (`N of M unchanged`); Forgejo sends no ETags and is re-read in full.
- **The credential:** for each refresh grove runs the forge's `credential` command (such as `["gh", "auth",
  "token"]`), keeps its first line in memory, and sends it only in the `Authorization` header to that forge's API.
  It is never printed, logged or cached. Inside a pot run (`POT_POLICY` set) grove runs no credential command and
  reads no cache: forge facts are unknown, exit 0.
- **Unknown is a result:** a forge that cannot be read is shown from the cache with its ages, with the reason on a
  `?` line. Exit 3 when anything is unknown (except a credential command that is not installed, or a pot run). A
  repository renamed or transferred on the forge is answered with a redirect, which grove does not follow:
  `? NAME: pulls: moved (301): …` until the checkout's remote names the new place.

- **One pull request, checked:** `grove forge ADDRESS --pr N --expect-head SHA | --expect-merged SHA` reads that
  pull request now, past the cache, and exits 0 when it is as expected, 10 when not, 1 when it cannot be read: the
  read checks around a Forgejo merge ([Merge](merge.md)).
- **Merge candidates** (a pull request that is yours, an agent's or asks your review, no draft, CI `success` at its
  head) cost a few more reads: the repository and its branch protection (cached a day), and the pull request itself
  (GitHub) or its reviews (Forgejo, when the base requires approvals). Such a pull request has `merge` in `--json`.

The world here has two fake forges on `127.0.0.1` ([fixtures](../../../tests/fixtures/forge/README.md)):
`[FORGEJO]` (kind `forgejo`, owner `daniel`, `hosts = ["git.example.org", "platform-vm"]`, `skip = ["@infra"]`)
and `[GITHUB]` (kind `github`, owner `danielnaab`).

```console
$ grove forge
FORGE    REPOS  OPEN PRS  REVIEW  CI RED  REFRESHED
forgejo  4      3         2       1       now
github   2      3         1       1       now

REPO   PR   HEAD               AUTHOR       CI       NOTE
alpha  #3   readme             daniel       success  yours
alpha  #4   agent/alpha-build  bot          pending  agent
beta   -    main               -            failure  check / test (push)
lib    -    trunk              -            failure  ci / build
lib    #9   feature/parse      contributor  success  review requested
tool   #12  agent/tool-docs    danielnaab   pending  yours, agent
tool   #13  fix/typo           someone      none
wiki   #41  agent/forge-notes  bot          pending  review requested, agent

review requested in repositories not checked out:
  [FORGEJO]/daniel/journal #2: journal: a pull request in a repository not checked out (bot)

2 forges, 6 repos, 6 open PRs (3 waiting on you), 2 red default branches

```

## One repository, as JSON

Served from the cache the run above wrote: no request (`requests.total` is 0).

```console
$ grove forge wiki --json
{
  "schema": "grove/1",
  "command": "forge",
  "forges": [
    {
      "name": "forgejo",
      "kind": "forgejo",
      "url": "http://[FORGEJO]",
      "me": {
        "value": "daniel",
        "source": "forgejo",
        "observed_at": "[..]"
      },
      "refresh": {
        "value": "ok",
        "source": "forgejo",
        "observed_at": "[..]"
      },
      "requests": {
        "total": 0,
        "not_modified": 0
      },
      "review_requested": {
        "value": [
          {
            "repo": "[FORGEJO]/daniel/wiki",
            "number": 41,
            "title": "forge notes",
            "author": "bot",
            "updated_at": "2026-11-30T15:40:19Z",
            "url": "https://git.example.org/daniel/wiki/pulls/41",
            "checked_out": true
          }
        ],
        "source": "forgejo",
        "observed_at": "[..]"
      }
    },
    {
      "name": "github",
      "kind": "github",
      "url": "http://[GITHUB]",
      "me": {
        "value": "danielnaab",
        "source": "github",
        "observed_at": "[..]"
      },
      "refresh": {
        "value": "ok",
        "source": "github",
        "observed_at": "[..]"
      },
      "requests": {
        "total": 0,
        "not_modified": 0
      },
      "review_requested": {
        "value": [],
        "source": "github",
        "observed_at": "[..]"
      }
    }
  ],
  "repos": [
    {
      "id": "[FORGEJO]/daniel/wiki",
      "name": "wiki",
      "forge": "forgejo",
      "slug": "daniel/wiki",
      "url": "http://[FORGEJO]/daniel/wiki",
      "default_branch": {
        "value": "main",
        "source": "git",
        "observed_at": "[..]"
      },
      "ci": {
        "value": {
          "ref": "main",
          "sha": "3333333333333333333333333333333333333333",
          "state": "none",
          "contexts": []
        },
        "source": "forgejo",
        "observed_at": "[..]"
      },
      "pulls": {
        "value": [
          {
            "number": 41,
            "title": "forge notes",
            "author": "bot",
            "head": "agent/forge-notes",
            "head_sha": "cccccccccccccccccccccccccccccccccccccccc",
            "base": "main",
            "draft": false,
            "requested_reviewers": [
              "daniel"
            ],
            "updated_at": "2026-11-30T15:40:19Z",
            "url": "https://git.example.org/daniel/wiki/pulls/41",
            "mergeable": true,
            "mine": false,
            "agent": true,
            "upgrade": false,
            "review_requested": true,
            "ci": {
              "state": "pending",
              "contexts": [
                {
                  "name": "check / test (pull_request)",
                  "state": "pending",
                  "url": "https://git.example.org/daniel/wiki/actions/runs/815"
                }
              ]
            }
          }
        ],
        "source": "forgejo",
        "observed_at": "[..]"
      }
    }
  ]
}

```

## Refreshing

```console
$ grove forge --refresh
FORGE    REPOS  OPEN PRS  REVIEW  CI RED  REFRESHED
forgejo  4      3         2       1       now
github   2      3         1       1       now (15 of 15 unchanged)

REPO   PR   HEAD               AUTHOR       CI       NOTE
alpha  #3   readme             daniel       success  yours
alpha  #4   agent/alpha-build  bot          pending  agent
beta   -    main               -            failure  check / test (push)
lib    -    trunk              -            failure  ci / build
lib    #9   feature/parse      contributor  success  review requested
tool   #12  agent/tool-docs    danielnaab   pending  yours, agent
tool   #13  fix/typo           someone      none
wiki   #41  agent/forge-notes  bot          pending  review requested, agent

review requested in repositories not checked out:
  [FORGEJO]/daniel/journal #2: journal: a pull request in a repository not checked out (bot)

2 forges, 6 repos, 6 open PRs (3 waiting on you), 2 red default branches

```

## In the inbox

Open pull requests that are yours, an agent's (`agent/*`), an upgrade bot's (tuteur's `patterns/upgrade`, or a
branch in `[inbox] upgrade_branches`; noted `upgrade`, `upgrade` in `--json`) or that request your review become `forge.pr` items;
red CI on a default branch becomes a `forge.ci` item. Their ids use the canonical identity, so they are the same on
every host. Their next step opens the page (read): forge writes stay with the forges' own tools.

The forges' facts come from the cache while it is fresh (5 minutes), so the last line says how old they are. A pull
request merged outside grove in that time is still listed; `grove forge --refresh` reads the forges again now. A
step `grove do` runs reads its own repository's forge facts again right after (read your writes).

```console
$ grove inbox wiki
? 10
forge
  [..]  Open PR  • wiki #41: forge notes (review requested, CI pending)  read
    next: cd ~/src/wiki && grove open . --pr 41

housekeeping (grove inbox --tier housekeeping lists it)
  wiki  1 unpushed

1 needs you: 1 forge · housekeeping: 1 in 1 repository
? runs: pot not found on PATH
? pins: tuteur not found on PATH
forge read [..] ago (grove forge --refresh reads it again)

```
