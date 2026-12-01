---
status: draft
sources:
  - "potting-shed: session record 2026-11-30, grove G2 revised, decisions 9 and 10 and Defaults (notebook/records/sessions/2026-11/2026-11-30-grove-dashboard.md)"
  - "potting-shed: grove enterprise model, revision 2, §1.3 (notebook/records/sessions/2026-11/2026-11-20-grove-enterprise/model.md)"
  - "potting-shed: task grove-forge-adapters (notebook/tasks/2026-12/grove-forge-adapters.md)"
  - "grove 0.3.0 source (src/forge.rs, src/fact.rs, src/state.rs, src/config.rs) and grove ls --json on platform-vm, 2026-12-01"
  - "Measurements on platform-vm, 2026-12-01: Forgejo 11.0.1 API (/api/v1/version, /swagger.v1.json) and GitHub REST and GraphQL, read-only GETs; method in §8"
  - "Forgejo docs v11.0, access token scopes (https://forgejo.org/docs/v11.0/user/token-scope/)"
  - "cargo tree and cargo deny 0.21.0 (grove's deny.toml) over ureq 3.5.2, attohttpc 0.30.1 and minreq 2.14.1, 2026-12-01"
  - "Prior art, read only: assistant packages/asst/src/asst/adapters/forgejo.py and github.py"
---

# Forge reads: the read-only adapters (G2 design)

grove reads forge facts itself: open pull requests, review requests and CI state, from Forgejo and GitHub, through
a read-only adapter layer (2026-11-30 grill, decision 9). It never writes to a forge: merges, re-runs and comments
are `next` commands of `fj`, `gh` and `asst land --plan`, confirmed by class and logged (decision 10). This note
is the design the G2 v1 implementation builds from. The inbox note (`inbox.md`, in review as [grove#4](https://github.com/danielnaab/grove/pull/4)) turns the facts defined here into
items; it owns item identity, actions and the TUI.

What this note does not change: grove still never changes a repository, and still holds no secret. The one new
thing it touches is a forge **read** credential, obtained by running a command Daniel names, held in memory for one
refresh and never stored (§6, and the proposed rule text at the end).

## 1. What grove reads

| fact | per | why (inbox) |
|---|---|---|
| open pull requests: number, title, author, head branch and SHA, base, draft, requested reviewers, URL, updated | repository | `forge.pr`: Daniel's own, review requested of him, agents' `agent/*` |
| review requests of Daniel in repositories grove has not checked out | forge | `forge.pr` |
| CI state of each open PR's head SHA | PR | shown on `forge.pr`; red blocks a merge `next` |
| CI state of the default branch's tip | repository | `forge.ci`: red CI on `main` |
| Daniel's login | forge | to mark `mine` and `review_requested` |

Not read from the forge in v1:

- **Tags and "compare against `main`"** for the release view. Both come from local git after `grove sync`: the
  latest `vX.Y.Z` tag and `git rev-list TAG..origin/main` cost no API call, carry `source: git`, and are what the
  inbox's `release.unreleased` already uses. The forge would only repeat what the fetch brought. (Decision 4.)
- **CI of branches without a PR.** 129 checkouts would mean up to 129 more status reads per refresh, for branches
  that an agent opens a PR for anyway. A pushed `agent/*` branch without a PR is a git fact (`git.unpushed` or
  the remote branch), not a forge one.
- **Issues, notifications, Actions logs, mergeability.** asst's attention view and the forges' UIs keep those.

## 2. The trait

One trait, two implementations, one small HTTP seam. Signatures are a sketch; names may change in code.

```rust
/// One forge instance, read only. Every method is a GET; there is no method that writes.
pub trait Forge: Send + Sync {
    fn kind(&self) -> ForgeKind;                         // Forgejo | GitHub
    fn me(&self, cx: &Call) -> Read<String>;             // the credential's login
    fn open_pulls(&self, cx: &Call, repo: &RepoRef) -> Read<Vec<Pull>>;
    fn review_requests(&self, cx: &Call) -> Read<Vec<PullRef>>;   // across the forge, owners filtered after
    fn ci(&self, cx: &Call, repo: &RepoRef, at: &CiRef) -> Read<Ci>; // CiRef: a branch name or a SHA
}

pub type Read<T> = Result<Seen<T>, ForgeError>;

pub struct Seen<T> { pub value: T, pub observed_at: SystemTime, pub revalidated: bool } // revalidated: a 304

pub enum ForgeError {
    NoCredential(String),          // command absent, failed, or printed nothing
    Refused { status: u16 },       // 401, or 403 that is not a rate limit: the credential cannot read this
    NotFound,                      // 404: no such repository, or no access (forges answer 404 for both)
    RateLimited { until: SystemTime },
    Server { status: u16 },        // 5xx
    Transport(String),             // DNS, TLS, timeout; the message never holds the Authorization header
    Contract(String),              // a body that did not parse into the fields above
}
```

`Call` carries the credential (a `Secret` newtype whose `Debug` and `Display` print `***`), the cache handle for
conditional requests (§7), and the deadline. The HTTP seam is one function, `get(url, headers) -> Response`, so the
implementations never see sockets, and so tests can count requests.

Semantics, following [facts](facts.md):

- **Every fact carries `source` (`forgejo`, `github`) and `observed_at`.** A value confirmed by a 304 gets the
  time of the 304: it was current then.
- **An error is an `unknown` fact, not a failed command.** A `ForgeError` on one repository makes that
  repository's forge facts unknown with the reason; the others are unaffected.
- **Stale is known, with its age.** When a refresh fails, the cached value is still shown, with its old
  `observed_at`, and the refresh failure is reported beside it (`refresh: unknown, rate limited until 16:40`).
  The inbox needs this: an item must not vanish because the forge was unreachable (inbox note, "Unknown is not
  ended").
- **No credential is inert.** A forge with no `[forges.NAME]` entry is not read and not mentioned. A configured
  forge whose credential command is absent (not on `PATH`) gives unknown facts and exit 0, like an absent tool. A
  command that fails, a 401 or 403, a 5xx or a timeout gives unknown facts and exit 3 (partial).

## 3. Forgejo

Measured against Daniel's instance: Forgejo **11.0.1** (`GET /api/v1/version`; the served `swagger.v1.json`
says the same). API base `URL/api/v1`, header `Authorization: token …`.

| fact | endpoint | notes |
|---|---|---|
| me | `GET /user` | needs `read:user`; cached a day |
| which repositories have open PRs | `GET /repos/issues/search?type=pulls&state=open&owner=OWNER&limit=50` | one call per owner finds them all; only those repositories get a pulls call |
| review requests | `GET /repos/issues/search?type=pulls&state=open&review_requested=true&limit=50` | the authenticated user's; owners filtered after |
| open PRs | `GET /repos/{o}/{r}/pulls?state=open&limit=50` | head ref and SHA, `requested_reviewers`, draft |
| CI | `GET /repos/{o}/{r}/commits/{ref}/status` | the combined status: one entry per context, the latest; Forgejo Actions writes commit statuses |

- **Paging:** `limit` is capped by the server (50 by default); `X-Total-Count` gives the total. Page until the
  count is reached, as asst does.
- **States:** `success`, `warning` → success; `pending` → pending; `failure`, `error` → failure;
  `total_count: 0` → none.
- **Quirks asst found** (forgejo.py): `/repos/issues/search` ignores `created_by`, so authors are filtered by
  grove; `actions/tasks` ignores `limit` on its first page (grove does not use it); `/user` is out of reach of a
  token without `read:user`.
- **No conditional requests.** None of the six endpoints I tried (`pulls`, `commits/main/status`, `tags`,
  `actions/tasks`, `branches`, `compare`) sends an `ETag` or `Last-Modified`, and no rate-limit headers. Every
  Forgejo refresh is a full read. On a forge on the same host, that is cheap (§8).

## 4. GitHub

API base `https://api.github.com` for `github.com`, else `URL/api/v3` (GitHub Enterprise Server; also what the
test server serves). Headers: `Authorization: Bearer …`, `Accept: application/vnd.github+json`,
`X-GitHub-Api-Version: 2022-11-28`, and a `User-Agent` of `grove/VERSION`.

| fact | endpoint | notes |
|---|---|---|
| me | `GET /user` | any token; cached a day |
| open PRs | `GET /repos/{o}/{r}/pulls?state=open&per_page=100` | head ref and SHA, `requested_reviewers`, draft |
| review requests | `GET /search/issues?q=is:pr+is:open+review-requested:@me+user:OWNER` | one per owner; the search bucket (30 a minute) |
| CI | `GET /repos/{o}/{r}/commits/{ref}/check-runs?per_page=100` and `GET /repos/{o}/{r}/commits/{ref}/status` | Actions reports check runs; other services report statuses. grove folds both |

- **Folding CI:** any failure (check run conclusion `failure`, `timed_out`, `cancelled`, `action_required`,
  `startup_failure`, `stale`; status `failure`, `error`) → failure; else anything queued, in progress or
  `pending` → pending; else any success (`success`, `neutral`, `skipped`) → success; nothing → none. The
  contexts are kept, each with its name, state and URL.
- **Paging:** the `Link` header's `rel="next"`.
- **Conditional requests:** every endpoint above except search answers with an `ETag` and honours
  `If-None-Match` with a 304 that does not count against the rate limit (§8). grove keeps each ETag in the cache.
- **GraphQL was measured and not chosen** (§8): one query replaces about 31 REST calls, but costs 12 points
  every time, since GraphQL has no 304, and it needs a second query shape beside Forgejo's REST.

## 5. Which repositories

grove's discovery already gives each repository its remotes, and `forge::parse` its `host/owner/name`. The forge
layer adds one config table that says which hosts are which forge, under which URL, and which owners to read.

```toml
[forges.forgejo]
kind = "forgejo"
url = "https://git.example.org"        # web and API (API at /api/v1)
hosts = ["platform-vm"]                # other host names its remotes use (SSH on the LAN)
owners = ["daniel"]                    # read repositories of these owners only
skip = ["@work"]                       # addresses never read (a tag, a name, owner/name)
credential = ["cat", "~/.config/grove-forge/forgejo"]   # argv, no shell; §6

[forges.github]
kind = "github"
url = "https://github.com"
owners = ["danielnaab"]
credential = ["gh", "auth", "token"]
```

- **Mapping:** a repository belongs to a forge when its primary remote's host (from `forge::parse`) is the URL's
  host or one of `hosts`. Its slug is the remote's `owner/name`.
- **Canonical identity:** `URL host/owner/name`, for example `git.example.org/daniel/assistant`, whatever host
  the remote used. Today `grove ls` shows `https://platform-vm/daniel/assistant` for an SSH remote on
  `platform-vm:2222`, a page that does not exist. With `hosts`, `forge::parse`'s result is rewritten to the
  forge's URL, which fixes `grove ls`, `grove open` and the inbox's `pr:` and `ci:` ids at once.
- **`aliases`** keep their meaning (other URLs that name a repository, for `grove rollout`). A repository whose
  origin is Forgejo and whose alias is a GitHub mirror is read on Forgejo only: PRs live where the origin is.
- **`owners`** is required and has no wildcard. Discovery on platform-vm finds 50 repositories: 31 on Forgejo
  (all owned by `daniel`), 18 on GitHub, of which 8 are `danielnaab`'s and 10 belong to other organizations
  (an employer's and a public agency's), and 1 has no forge remote. Without the filter, grove would cache other organizations' PR titles in
  its state and show them to any agent that reads `grove forge --json`. `skip` removes repositories of a listed
  owner that carry another data class. (Decision 2.)
- **The review-request search is filtered too:** on GitHub, `review-requested:@me` without `user:` returned 4
  open PRs, none in `danielnaab`'s repositories; with `user:danielnaab` it returned 0.
- **Default branch:** from local git, `refs/remotes/origin/HEAD` (one repository's is `pelican`, and its
  `commits/main/status` answered 404). When git has none, `GET /repos/{o}/{r}` once, cached a day.
- **Production repositories** are read like the others: a forge read does not touch the checkout. A repository
  that must not be read at all goes in `skip`.
- A repository with no forge remote, or one on a forge without a `[forges]` entry, has no forge facts and no
  `unknown` either: there is nothing to read.

`[forges]` is new config schema, so `config check` and the [config reference](../reference/config.md) learn it.
The key is `credential`, not `token_command`: the secret scan rejects any key whose name contains `token`.

## 6. Credentials by reference

- **`credential` is an argv**, run without a shell, with `~` expanded in its arguments as grove expands globs.
  stdin is closed, the environment is grove's own, and it has 10 seconds. The first line of stdout, trimmed, is
  the credential. stderr is not shown; a failure is reported by exit status with a `try:` (`try: gh auth status`).
- **Once per refresh, per forge.** The value lives in a `Secret` for the refresh and is dropped after. It is sent
  only in the `Authorization` header to the forge's own API host, only over HTTPS (plain `http://` is allowed for
  a loopback address, which is what tests use). Redirects to another host are not followed with it.
- **Never printed, logged or stored.** Not in `--json`, the cache, the action log, an error message or a panic.
  Transport errors are built from the URL and the error kind only. A test asserts the credential's bytes appear in
  no output and no file under grove's state (§12).
- **Read-only by construction:** the HTTP seam has `get` and nothing else. A credential that could write gives
  grove no way to write.
- **What each forge offers today** (§9): `gh auth token` works. fj 0.7.0 has no command that prints its token
  (`fj auth` has `login`, `logout`, `add-token`, `use-ssh`, `list`); its tokens sit in
  `~/.local/share/forgejo-cli/keys.json`. Reading that file would tie grove to fj's file format and hand it a
  write-capable token. The recommendation is a separate read-only Forgejo token in a file only Daniel's user can
  read, named by `credential = ["cat", PATH]`. (Decision 1.)

## 7. Cache

- **Where:** `$XDG_STATE_HOME/grove/forge/NAME.json` (default `~/.local/state/grove/forge/`), directory `0700`,
  files `0600`. It holds PR titles of private repositories, which are not secrets but are not for every reader.
  Like `sync.json`, it is safe to delete; losing it costs one full refresh.
- **Shape:** `{"schema": "grove-forge-cache/1", "refreshed_at", "refresh": {result, error?, blocked_until?},
  "entries": {KEY: {etag?, fetched_at, checked_at, status, facts}}}`. `KEY` is the request path and query, which
  holds no credential. `facts` is the parsed, reduced value (the fields of §1), never the raw body.
  `fetched_at` is the last 200; `checked_at` the last 200 or 304, and it is the fact's `observed_at`.
- **Writes** are atomic (write a temp file, rename). A refresh takes `forge/NAME.lock` (`File::create_new`); a
  second refresh that finds the lock waits up to the deadline for it, then reads the cache. A lock older than two
  minutes is stale and is taken over. An unreadable cache is an empty one.
- **Pruning:** entries not used by a successful refresh are dropped, so a closed PR's CI entry goes away.

Freshness:

| | behaviour |
|---|---|
| TTL | 5 minutes, one value for every entry. `me` and the repository fallback: a day |
| `grove forge`, `grove inbox` | serve the cache when the last refresh is younger than the TTL, else refresh first (blocking, parallel) |
| `--refresh` | refresh now, whatever the age |
| `--cached` | never touch the network: cache only, with ages (what a script or a slow link wants) |
| TUI | shows the cache at once with its age (`forge 4m ago`), refreshes in a background thread when stale, `r` refreshes now. Whether it also refreshes itself every TTL while open is Decision 5 |
| a failed refresh | serves the cache with ages, reports the failure, and does not retry before the TTL; a rate limit blocks until its reset |

Conditional requests: on GitHub, every cached entry with an `ETag` is revalidated with `If-None-Match`. A 304
keeps `facts` and moves `checked_at`. Forgejo sends no ETags, so its entries are always re-read.

Refresh order, per forge, with up to 8 requests in flight (`std::thread::scope` over a shared queue, as `grove
sync` runs fetches; no async runtime):

1. run the credential command;
2. in parallel: the open-PR search per owner (Forgejo) or the pulls list per repository (GitHub, where it is a
   304 when nothing changed), the review-request search, and the default branch's CI per repository;
3. in parallel: the pulls list of each Forgejo repository that has open PRs, then the CI of each open PR's head
   SHA.

Deadlines: 5 s to connect, 15 s per request, 30 s per refresh; whatever is unfinished then is unknown, from the
cache with its age.

## 8. Rate limits and the measured budget

Measured on platform-vm, 2026-12-01, with read-only GETs from throwaway scripts (curl, with the credential piped
from `gh auth token` or fj's login into curl's `-H @-`, never printed). Repository counts from `grove ls --json`
(grove 0.3.0).

**Per refresh**, with R repositories, Rp of them with open PRs, P open PRs, O owners:

| forge | calls | measured |
|---|---|---|
| Forgejo | O (PR search) + 1 (review requests) + Rp (pulls) + P (PR CI) + R (default-branch CI) | R=31, Rp=4, P=5: **42 calls**; 0.41 s with 8 in flight, 1.36 s one at a time; all 200 |
| GitHub, REST | O (review search) + R (pulls) + 2R (default-branch CI) + 2P (PR CI) | R=8, P=3: **31 calls** (29 × 200; a 404 and a 422 for the repository whose default branch is not `main`, which §5 fixes); 0.59 s per call; 16–19 s one at a time, **2.1–3.7 s with 8 in flight** |
| GitHub, REST, nothing changed | the same requests, conditional | **28 of 31 answered 304**; the search answered 200 (it sends no usable ETag) |
| GitHub, GraphQL | 1 query for all 8 repositories (open PRs with heads, review requests, CI rollup with contexts, default-branch rollup, latest tag) | **cost 12 points**, 1.3–2.6 s; no 304 |

**GitHub's limits:** 5000 core requests an hour, 5000 GraphQL points an hour, 30 searches a minute (`gh api
rate_limit`). The core limit is per user, so grove shares it with `gh`, asst and every agent acting as
`danielnaab`.

**Do 304s count?** GitHub documents that they do not, and the counter agreed: between two readings of
`X-RateLimit-Used`, 9 plain and 40 conditional requests raised it by 11, not 49. The header is noisy (some
responses report a fresh window, `used=0` with a reset an hour ahead), so only readings that carried the current
window's reset time were compared.

**What that means:**

- Worst case, nothing cached and a TUI refreshing every 5 minutes for an hour: 12 × 31 = 372 core requests, 7%
  of the hour's budget. In steady state, with 304s, a refresh costs the search plus whatever changed: 1 to 5.
- GraphQL would cut wall time a little (one 1–3 s round trip against 2–4 s of parallel REST) and cost 12 points
  every refresh, 144 an hour, from a separate bucket. Neither budget is under pressure, so it is not worth a second
  query language and a GitHub-only code shape. Revisit if GitHub repositories grow past about 30.
- Forgejo sends no rate-limit headers and enforces none on this instance as far as the API shows; 42 calls
  finish in under half a second. Nothing to budget.
- **Rate limited anyway** (a 403 or 429 with `X-RateLimit-Remaining: 0`, or a `Retry-After`): that forge's facts
  come from the cache, `refresh` says `rate limited until HH:MM`, and grove makes no request to it before then.

## 9. Token scopes

**Forgejo 11.0.1.** Scopes come in categories, each as `read:` and `write:` (and a bare form that means both):
`activitypub`, `admin`, `issue`, `misc`, `notification`, `organization`, `package`, `repository`, `user`
(Forgejo docs v11.0). Per the docs, `repository` covers `/repos/*` except `/repos/issues/*`, which is `issue`'s.
A scope is required even for public repositories. The docs list no per-repository restriction for 11.0.

grove needs **`read:repository`** (pulls, commit statuses, repository), **`read:issue`** (`/repos/issues/search`)
and **`read:user`** (`/user`, for `me`). Nothing `write:`.

Daniel's current fj login is an admin account's token: `/user` and `/repos/search` answer 200 with it. I did not
determine its scopes: Forgejo answers that only by refusing a request, and finding a missing write scope that way
means attempting a write. No token was created.

**GitHub.** `gh auth token` returns the OAuth token `gh auth status` reports with scopes `admin:org`,
`admin:ssh_signing_key`, `gist`, `repo`, `workflow`: write and admin. A classic token cannot be read-only for
private repositories (`repo` is the only scope that reads them). A fine-grained token can: repository access
limited to `danielnaab`'s repositories, with Pull requests: read, Commit statuses: read, and Metadata: read; a
fine-grained token limited that way also makes the review search see only those repositories. Whether check runs
on private repositories need a permission a fine-grained token can hold is **not verified**; two of the eight
repositories are private. (Decision 1.)

## 10. Isolation from pot roots

The enterprise model says grove runs on the host, never inside a pot context, and agents in a root must not read
its state or forge helpers (§1.3, after the 11-19 `grove-read` leak).

- **grove refuses forge reads inside a pot run.** When `POT_POLICY` is set, grove runs no credential command and
  opens no forge cache: forge facts are unknown (`inside a pot run`), exit 0, like an absent tool. (The inbox note
  makes `grove do` refuse there too.)
- **The credential stays on the host side.** pot's default hidden list already hides `~/.config/gh` from every
  run, so `gh auth token` fails inside one. `pot explain --json` on platform-vm (35 hidden paths) does **not**
  list `~/.local/state/grove` or `~/.local/share/forgejo-cli`. Proposed for the root (`~/.workstation`
  `modules/pot.nix`, `hidden`, beside `~/.cache/forgejo-claude-token`): add both, and the file a dedicated grove
  token lives in. That is Daniel's change, in his workstation repository, not grove's.
- **The cache holds no credential**, only facts. Hiding it keeps private PR titles and the shape of Daniel's
  estate out of agents' runs, which is what the model asks.
- **What agents get instead:** `grove forge --json` run by Daniel or a host-level session. The lead agent reads
  the same JSON when it runs on the host (decision 13 of the grill); inside a pot run it sees `unknown`, and uses
  its own forge tools (`fjg`, `gh`) under its own identity. (Decision 3.)

## 11. `grove forge`

```text
grove forge [ADDRESS] [--refresh | --cached] [--json]
```

Human output, from the cache when it is fresh:

```console
$ grove forge
forge    repos  open PRs  review  CI red  refreshed
forgejo     31         5       1       1  4m ago
github       8         3       0       0  4m ago (28 of 31 unchanged)

repo         PR   head                  author    CI       
assistant    #41  agent/forge-notes     gardener  pending  review requested
assistant    —    main                  —         failure  check / test (push)
workstation  #33  agent/tuteur-0.4.1    danielnaab success
2 forges, 39 repositories, 8 open PRs (1 waiting on you), 1 red default branch
```

`--json`, in `grove/1` (abridged: one repository each):

```json
{
  "schema": "grove/1",
  "command": "forge",
  "forges": [
    {
      "name": "forgejo",
      "kind": "forgejo",
      "url": "https://git.example.org",
      "me": { "value": "daniel", "source": "forgejo", "observed_at": "2026-12-01T15:58:02Z" },
      "refresh": { "value": "ok", "source": "forgejo", "observed_at": "2026-12-01T15:58:03Z" },
      "requests": { "total": 42, "not_modified": 0 },
      "review_requested": {
        "value": [ { "repo": "git.example.org/daniel/assistant", "number": 41 } ],
        "source": "forgejo",
        "observed_at": "2026-12-01T15:58:02Z"
      }
    },
    {
      "name": "github",
      "kind": "github",
      "url": "https://github.com",
      "me": { "value": "danielnaab", "source": "github", "observed_at": "2026-12-01T09:12:40Z" },
      "refresh": { "unknown": "rate limited until 2026-12-01T16:40:00Z", "source": "github", "observed_at": "2026-12-01T16:01:10Z" },
      "requests": { "total": 1, "not_modified": 0 },
      "review_requested": { "value": [], "source": "github", "observed_at": "2026-12-01T15:58:04Z" }
    }
  ],
  "repos": [
    {
      "id": "git.example.org/daniel/assistant",
      "name": "assistant",
      "forge": "forgejo",
      "slug": "daniel/assistant",
      "url": "https://git.example.org/daniel/assistant",
      "default_branch": { "value": "main", "source": "git", "observed_at": "2026-12-01T16:02:11Z" },
      "ci": {
        "value": {
          "ref": "main",
          "sha": "9f1c2e7d4b0a6c3e8f5d2a1b7c4e9f0a3d6b8c2e",
          "state": "failure",
          "contexts": [
            { "name": "check / test (push)", "state": "failure", "url": "https://git.example.org/daniel/assistant/actions/runs/812" }
          ]
        },
        "source": "forgejo",
        "observed_at": "2026-12-01T15:58:03Z"
      },
      "pulls": {
        "value": [
          {
            "number": 41,
            "title": "forge notes",
            "author": "gardener",
            "head": "agent/forge-notes",
            "head_sha": "4b7e0c1d9a2f5e8b3c6d0a7f1e4b9c2d5a8e3f6b",
            "base": "main",
            "draft": false,
            "requested_reviewers": ["daniel"],
            "mine": false,
            "agent": true,
            "review_requested": true,
            "updated_at": "2026-12-01T15:40:19Z",
            "url": "https://git.example.org/daniel/assistant/pulls/41",
            "ci": { "state": "pending", "contexts": [ { "name": "check / test (pull_request)", "state": "pending", "url": "https://git.example.org/daniel/assistant/actions/runs/815" } ] }
          }
        ],
        "source": "forgejo",
        "observed_at": "2026-12-01T15:58:02Z"
      }
    },
    {
      "id": "github.com/danielnaab/workstation",
      "name": ".workstation",
      "forge": "github",
      "slug": "danielnaab/workstation",
      "url": "https://github.com/danielnaab/workstation",
      "default_branch": { "value": "main", "source": "git", "observed_at": "2026-12-01T16:02:11Z" },
      "ci": { "value": { "ref": "main", "sha": "3cb91de0f7a24c55e1d8b96a0c3f2e7d4a1b8c90", "state": "none", "contexts": [] }, "source": "github", "observed_at": "2026-12-01T15:58:04Z" },
      "pulls": { "unknown": "rate limited until 2026-12-01T16:40:00Z", "source": "github", "observed_at": "2026-12-01T15:58:04Z" }
    }
  ]
}
```

- `mine`: the author is `me`. `agent`: the head branch starts with `agent/` (the family's convention, whatever
  the author: agents push as `gardener` on Forgejo and as Daniel on GitHub). `review_requested`: `me` is in
  `requested_reviewers`, or the review search found it.
- `requests` counts this invocation's HTTP requests (0 when served from the cache), so a test or a person can see
  the cost.
- When a refresh fails and the cache has a value, `pulls` is that value with its old `observed_at` (a known
  fact), and the failure is in the forge's `refresh`. It is `unknown` only when nothing is cached, as in the
  example.
- **Exit codes:** 0 when every configured forge read fine, or none is configured, or a credential command is
  absent; 3 when a forge or repository was unreadable (the output is still complete for the rest); 1 for a bad
  address or config. Never 10: the forge view decides nothing.
- `ADDRESS` narrows the repositories (`grove forge @tools`); the review searches still run, filtered to them.

## 12. The facts the inbox consumes

The inbox reads the same library structs the JSON above serializes; it never parses `grove forge` output. Per
the inbox note, its items are `forge.pr` and `forge.ci`. What it gets, per item:

| inbox kind | from | fields |
|---|---|---|
| `forge.pr` | each open PR where `mine`, `agent` or `review_requested`, and each review-search hit outside checked-out repositories | `forge`, `repo` (canonical id), `number`, `title`, `author`, `head`, `head_sha`, `base`, `draft`, `review_requested`, `mine`, `agent`, `ci.state`, `url`, `source`, `observed_at` |
| `forge.ci` | each repository whose default-branch `ci.state` is `failure` | `forge`, `repo`, `branch`, `sha`, `state`, the failing contexts (name, URL), `source`, `observed_at` |

- This matches the inbox note's assumed shape (`{forge, repo, kind, number?, branch?, head_sha, state,
  review_requested?, author, url, source, observed_at}`), plus `mine`, `agent`, `draft` and the contexts.
- **One change to the inbox note:** its `pr:FORGE/OWNER/NAME#N` and `ci:FORGE/OWNER/NAME@BRANCH` ids should use
  the canonical identity of §5 (`git.example.org/daniel/assistant`), not `forge::parse`'s raw host, which is
  `platform-vm` for SSH remotes on the LAN and would change if a remote's URL did. (Decision 6.)
- `rev` inputs for the inbox: `head_sha`, `ci.state`, `review_requested`, `draft`.
- Unknown forge facts produce no new items and end none: the inbox keeps the cached items with their ages.

## 13. HTTP client

The constraints: blocking (no async runtime), no `unsafe` in grove, few dependencies, and `cargo deny check bans
licenses sources` passing with grove's `deny.toml` (allowed: MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception,
Unicode-3.0, BSD-3-Clause, Zlib). Measured in scratch crates with `cargo tree -e normal` and cargo-deny 0.21.0:

| option | crates in the tree | cargo deny with grove's deny.toml | notes |
|---|---|---|---|
| **ureq 3.5.2, `native-tls-no-default`** | 30 | **passes**, no change to the allow list | Linux: OpenSSL through `openssl-sys` (C; `pkg-config` and `openssl` in the Nix build); macOS: Security.framework. System roots |
| ureq 3.5.2, `rustls-no-provider` + ring + `platform-verifier` | 25 | rejects `ring` (Apache-2.0 AND ISC), `rustls-webpki` and `untrusted` (ISC), `webpki-root-certs` (CDLA-Permissive-2.0) | pure-Rust TLS, though ring builds C and assembly |
| ureq 3.5.2, defaults (rustls, ring, webpki-roots, gzip) | 31 | 5 rejections, the same licenses | bundles a root store |
| attohttpc 0.30.1, rustls with native roots | 51 | rejects aws-lc-rs and aws-lc-sys (ISC, MPL-2.0 and more) | largest |
| minreq 2.14.1, `https-rustls-probe` | 15 | rejects ring and its webpki | rustls 0.21, two majors behind |
| `curl` as a subprocess | 0 | nothing to check | grove already runs git; credential through stdin (`-H @-`); a runtime dependency on `curl` and parsing its status |

reqwest is out: its blocking client runs a Tokio runtime underneath, which is the async runtime the dev kit rules
out.

**Recommendation: ureq 3 with `native-tls-no-default`,** root certificates from the platform. It is the only
option that passes grove's cargo-deny policy unchanged, it is blocking, and its tree is no larger than the rustls
variants. The cost is a C dependency on Linux (OpenSSL), which Nix supplies. The first implementation step should
confirm that ureq's platform roots work through native-tls on both the NixOS host and the Mac with one request
each, before anything else is built on it. (Decision 7: the alternative is rustls, with ISC and
CDLA-Permissive-2.0 added to `deny.toml`.) `cargo deny check advisories` was not run.

## 14. Test plan

No test touches the network. Forge tests talk to a fake forge on `127.0.0.1`, and the Nix build sandbox has no
network, so a stray real request fails the gate.

- **The fake forge** (`tests/support/fake_forge.rs`, std `TcpListener`, no new dependency): HTTP/1.1, one
  thread per connection, serving recorded responses from `tests/fixtures/forge/{forgejo,github}/SCENARIO/`, keyed
  by path and query. It sends an `ETag` (the fixture's digest) for GitHub fixtures and answers 304 on a match,
  pages with `X-Total-Count` or `Link`, can be told to answer 401, 403 with rate-limit headers, 404, 500 or to
  stall, and logs each request (path, `If-None-Match`, whether `Authorization` was present and equal to the
  fixture credential, never the value) for assertions. GitHub fixtures live under `/api/v3`, the Enterprise
  layout, so the github kind runs unchanged against it.
- **Fixtures** are trimmed from real responses of Forgejo 11.0.1 and GitHub's REST API (version 2022-11-28),
  with names, titles and SHAs replaced. `tests/fixtures/forge/README.md` says where each came from and when.
- **Transcripts** (`docs/reference/cli/forge.md`) are the reference and the tests. A Rust test
  (`tests/forge_cli.rs`) starts the fake forge, builds the world with `world.sh`, commits a grove.toml whose
  `[forges]` URLs point at the server and whose `credential` is `["printf", "fixture-credential"]`, then runs the
  transcripts through `trycmd` with that `HOME`. URLs with the port are matched with `[..]`.

Cases, each a transcript or an integration test:

1. No `[forges]`: `grove forge` says so with a `try:` pointing at the config reference, exit 0; no request.
2. Credential command not on `PATH`: unknown, exit 0. Command exits 1: unknown with `try:`, exit 3.
3. 401: unknown (`credential refused`), exit 3, the other forge unaffected.
4. A first refresh: the request count of §8's formula for the fixture estate; JSON as in §11.
5. A fresh cache: zero requests (the server log is empty), ages shown.
6. A stale cache: GitHub requests carry `If-None-Match`; 304s keep values and move `observed_at`;
   `not_modified` counts them. Forgejo re-reads in full.
7. `--refresh` with a fresh cache refreshes; `--cached` with an empty cache gives unknown and makes no request.
8. Rate limited: a 403 with `X-RateLimit-Remaining: 0` gives `rate limited until`, and a second invocation before
   the reset makes no request to that forge.
9. One repository 404s: its facts are unknown, the rest are known, exit 3.
10. Paging across two pages on each forge.
11. Default branch from `origin/HEAD` that is not `main`; the repository fallback when there is none.
12. Owners and `skip`: a repository of another owner and a skipped one are never requested (server log), and a
    review-search hit in another owner's repository is dropped.
13. CI folding: check runs and statuses combined, each state in §4's table (one unit test, the logic being
    hard to reach from the CLI).
14. `hosts` mapping: an `ssh://…@platform-vm:2222/…`-style remote maps to the forge URL in `grove ls`, `grove
    forge` and the canonical id.
15. Inside a pot run (`POT_POLICY` set): no credential command runs (a credential script that writes a marker
    file; the file must not exist), no cache read, unknown, exit 0.
16. **The credential never leaks:** after cases 1–15, the fixture credential's bytes appear in no stdout, no
    stderr and no file under `$XDG_STATE_HOME/grove`.
17. Concurrency: two `grove forge --refresh` at once make one refresh's worth of requests, and the cache parses
    after both.
18. A corrupt cache file is treated as empty and rewritten.
19. Deadlines: a stalled endpoint makes that fact unknown within the per-request deadline; the rest return.
20. Read-only: the server log holds only `GET`s, across every case.

## 15. Changes beside this note

These follow when the implementation lands, not in this note's PR:

- [config reference](../reference/config.md): the `[forges.NAME]` table; [read only](read-only.md): its "No
  credentials" bullet becomes the forge-read rule below; [facts](facts.md): sources `forgejo` and `github`, and
  the cache's ages.
- `README.md`'s concepts list links this note (left out here to avoid a conflict with the inbox note's PR, which
  edits the same line).
- Daniel's `~/.workstation`: the `[forges]` entries in `grove/grove.toml`, and the hidden paths of §10 in
  `modules/pot.nix`.

### AGENTS.md changes (Daniel's)

AGENTS.md is Daniel's to edit. Proposed replacements; the inbox note proposes text for the same rule, and the two
agree (credential by command, in memory, never printed or stored; writes only as `next` commands). Merge them into
one when both land.

**Hard rules**, replace the "No secrets" bullet with:

> - **No stored secrets; forge reads only, by a credential command.** grove holds no keys, tokens or push rights,
>   and writes none to `grove.toml`, its state, its cache or its log. The one credential grove handles is a forge
>   read credential: for each refresh it runs the argv in `[forges.NAME] credential` (such as `["gh", "auth",
>   "token"]`), keeps the first line of its output in memory, sends it only in the `Authorization` header to that
>   forge's API over HTTPS, and never prints, logs or caches it. The forge client sends `GET` requests and
>   nothing else; forge writes exist only as `next` commands of their owners' tools (`fj`, `gh`, `asst land
>   --plan`). Without a credential, forge facts are `unknown` and everything else works. Inside a pot run
>   (`POT_POLICY` set) grove runs no credential command and reads no forge cache. `grove config check` rejects
>   values that look like secrets and never prints the value it rejected. Do not add any other feature that
>   needs a credential.

**Hard rules**, the tests bullet, append:

> Forge tests use the fake forge server on `127.0.0.1` (`tests/support/fake_forge.rs`); no test reaches a real
> forge.

**Dev kit**, the dependency sentence (with whatever the inbox note adds):

> Current runtime dependencies: clap, serde, serde_json, toml, glob, ureq (blocking HTTP for forge reads,
> `native-tls-no-default`: no async runtime, and no license outside `deny.toml`'s list).

## Decisions for Daniel

1. **Forge credentials.** Recommend: a new Forgejo token with `read:repository`, `read:issue` and `read:user`
   only, in a `0600` file that the pot root hides, named by `credential = ["cat", PATH]`; and `gh auth token` for
   GitHub in v1, replaced by a fine-grained read-only token once one is shown to read check runs on the two
   private repositories. Alternative: reuse what exists, `gh auth token` and fj's login (read out of fj's
   `keys.json`, since fj has no command that prints it), which hands grove write and admin rights it never uses
   and ties it to fj's file format.
2. **Which owners grove reads.** Recommend: `owners` required per forge (`daniel`, `danielnaab`), plus `skip` for
   repositories of those owners that carry work data, so other organizations' PRs never reach grove's cache or
   an agent reading `grove forge --json`. Alternative: every checked-out repository on a configured forge (10
   more GitHub repositories today, in other organizations).
3. **Agents and forge facts.** Recommend: grove refuses forge reads inside a pot run (unknown, exit 0), and the
   root hides `~/.local/state/grove` and fj's data directory; the lead reads `grove forge --json` only when it
   runs on the host. Alternative: let runs read the cache (it holds no credential), which gives the lead forge
   facts inside pot but contradicts the enterprise model's isolation rule.
4. **Release view from git, not the forge.** Recommend: tags and "commits since the last tag" from local git
   after `grove sync` (no API calls; what the inbox's `release.unreleased` already reads), and no forge reads of
   tags, compare or branches without PRs in v1. Alternative: read tags and compare from the forge as the task
   listed: about 2 more calls per repository per refresh (16 on GitHub, 62 on Forgejo), for facts the fetch
   already has.
5. **TUI refresh while open.** Recommend: refresh on start when stale and on `r`, and also every TTL (5 minutes)
   while the TUI is open, in a background thread; measured cost 31 GitHub requests at worst, a handful with 304s.
   Alternative: only on start and `r`, as the grill's defaults say, so nothing happens unasked and ages simply
   grow.
6. **Canonical forge identity.** Recommend: a `[forges.NAME] hosts` list maps remote hosts to the forge's URL,
   and every id (`grove ls`'s forge page, the inbox's `pr:` and `ci:` ids) uses the URL's host
   (`git.example.org/daniel/assistant`); the inbox note changes its ids to match. Alternative: keep
   `forge::parse`'s raw host (`platform-vm/daniel/assistant` for LAN SSH remotes), which needs no config but
   gives forge pages that do not exist and ids that change with a remote URL.
7. **HTTP client.** Recommend: ureq 3 with `native-tls-no-default` (passes grove's cargo-deny policy unchanged;
   OpenSSL on Linux, Security.framework on macOS). Alternatives: ureq with rustls and ring, adding ISC and
   CDLA-Permissive-2.0 to `deny.toml`; or `curl` as a subprocess, with no new crate and a runtime dependency on
   curl.
