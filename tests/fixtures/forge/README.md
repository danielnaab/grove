---
status: current
sources:
  - grove forge adapters note (docs/concepts/forge.md), §3, §4 and §14
  - "Forgejo 11.0.1 API (swagger.v1.json) and GitHub REST API version 2022-11-28: response shapes, as the forge note measured them on 2026-12-01"
---

# The fake forges' fixtures

`tests/support/fake_forge.rs` serves these files on `127.0.0.1`, one server per forge, for `tests/forge.rs` and
the [`grove forge`](../../../docs/reference/cli/forge.md) and [Merge](../../../docs/reference/cli/merge.md)
transcripts (`tests/merge.rs` runs the latter). No test reaches a real forge.

Each file maps a request's path and query to a response: `{"PATH?QUERY": {"body": JSON, "headers": {...}}}`.
`{base}` in a header is the server's `http://127.0.0.1:PORT` (GitHub's `Link`). The bodies keep the fields grove
reads from Forgejo 11.0.1 and GitHub's REST API (2022-11-28), plus a few it ignores, with names, titles and SHAs
replaced by neutral ones. They were written from the APIs' documented and measured shapes, not copied from a real
response.

- `forgejo.json` (API base `/api/v1`, `Authorization: token …`, no ETags): owner `daniel`; the open-PR search
  pages with `X-Total-Count` (2 pages); `alpha` has two open PRs (one yours, one an agent's), `wiki` one that
  requests your review, `beta`'s `main` is red, `epsilon` has no `origin/HEAD` (its default branch comes from
  `/repos/daniel/epsilon`); the review search also finds a PR in another owner's repository (dropped) and one in a
  repository not checked out (`daniel/journal`). For merges (reserved-steps note §1): `/repos/daniel/alpha` (merge
  commits allowed), its `main` protection (no approvals, a merge whitelist of `daniel` and `bot`), alpha's pull
  requests #3 and #4 by number, and #2, merged with merge commit `9999…` whose parents are `1111…` and `7777…`.
- `github.json` (API base `/api/v3`, the Enterprise layout; `Authorization: Bearer …`; every response has an
  `ETag` and a matching `If-None-Match` gets a 304): owner `danielnaab`; `tool`'s pulls page with `Link` (2
  pages); `lib`'s default branch is `trunk` (from `origin/HEAD`) and red (a failed check run beside a green
  status); a review request on `lib` #9 comes from the search. For merges: `/repos/danielnaab/lib` (merge commits
  allowed) and lib #9 by number (`mergeable`, `mergeable_state` `clean`).

The world (`tests/forge.rs`, `forge_world`) adds checkouts with these remotes to the base fixture world:
`wiki` (`ssh://git@platform-vm:2222/daniel/wiki.git`, the LAN host mapped by `hosts`), `other` (another owner),
`tool`, `lib` and `corp` (another owner) on `github.com`. gamma is skipped by `skip = ["@infra"]`.
