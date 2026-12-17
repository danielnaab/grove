---
status: draft
sources:
  - "Daniel's steps through grove (docs/concepts/reserved-steps.md, grove#45), §1, decided by Daniel 2026-12-09 (decisions 1-5)"
  - "potting-shed docs/boundaries.md (what agents may merge, and what stays Daniel's), as the note cites it"
  - tests/fixtures/forge/README.md (the fake forges these transcripts run against)
---

# Merge

A green pull request that is yours to merge is offered as **Merge** (class `merge`): the forge's own tool merges it
with a merge commit, guarded by the head SHA grove showed. grove itself still only reads the forge (every request is
a `GET`); the merge is `gh`'s or `fj`'s, with their own credentials, run by [`grove do`](do.md) on a fresh `y` at a
terminal, never without one.

**Whose merge it is** (`merger` in the item's `merge` fact) is derived, not configured. It is `you` when any of
these holds, else `agent` (the lead or the agent that opened it may merge it):

1. the head branch is not `agent/*`: a person's pull request (or, on `patterns/upgrade`, an upgrade bot's pull
   request);
2. the base branch's protection requires approvals (Forgejo `branch_protections`: the rule named for the base,
   else the first whose glob name matches it; a repository with rules none of which matches the base is yours);
3. that rule's merge whitelist does not name the pull request's author;
4. the head touches an authority path (`AGENTS.md`, `CLAUDE.md`, `grants.json`, `allowed_signers`, `.claude/`,
   `.pi/`, `.github/`, `.forgejo/`), or which paths it touches is unknown (read with git, as of the last fetch);
5. the protection could not be read.

GitHub has no such gate in this setup, so only rules 1 and 4 apply there.

**Merge-ready** means: open, no draft, CI `success` at the head, the forge says it merges cleanly (Forgejo's
`mergeable`; GitHub's `mergeable` with `mergeable_state` `clean` or `has_hooks`), the required approvals given at
the head (official, neither stale nor dismissed), and merge commits allowed. Only such candidates cost the extra
reads: the repository (cached a day), its branch protection (cached a day), and the pull request itself (GitHub) or
its reviews (Forgejo, when the rule requires approvals). A draft, CI `pending` or `none`, or a repository that allows
no merge commits gives no Merge.

**Enter's action** (the `.` menu holds the rest):

| case | Enter | menu |
|---|---|---|
| yours, merge-ready, no authority rule | Merge | Open PR; Land when it is offered |
| yours because of an authority path | Open PR | Merge when merge-ready: a deliberate choice after reading |
| yours, the required approval missing | Open PR ("needs your approval in the browser first") | Land when offered |
| an agent's to merge | Land when ready, else Open PR ("an agent may merge this") | Merge when merge-ready |
| `agent/release-X.Y.Z` | Land and tag, as before | Merge when merge-ready |

The world here has two fake forges on `127.0.0.1` ([fixtures](../../../tests/fixtures/forge/README.md)). alpha's
`main` requires one approval, its merge whitelist names only `daniel`, and its agent pull request #4 has an official
approval at its head; lib's #9 asks for your review. `[ALPHA]` and `[LIB]` are their heads.

```console
$ grove inbox alpha
? 10
forge
  [..]  Merge    ✓ alpha #4: alpha: fix the build (an agent's, CI success)  merge
    next: cd ~ && grove forge ~/src/alpha --pr 4 --expect-head [ALPHA]
    next: cd ~ && fj -H [FORGEJO] pr merge 'daniel/alpha#4' --method merge
    next: cd ~ && grove forge ~/src/alpha --pr 4 --expect-merged [ALPHA]
  [..]  Open PR  ✓ alpha #3: alpha: tidy the README (yours, CI success)     read
    next: cd ~/src/alpha && grove open . --pr 3

housekeeping (grove inbox --tier housekeeping lists it)
  alpha  1 behind

2 need you: 2 forge · housekeeping: 1 in 1 repository
? runs: pot not found on PATH
? pins: tuteur not found on PATH
forge read [..] ago (grove forge --refresh reads it again)

```

On Forgejo, `fj pr merge` has no head guard, so grove brackets it with two read checks of its own: before, that the
pull request is still open at the head shown, green and mergeable; after, that it merged with a merge commit whose
parents include that head. A head that moved in the seconds between them is never silent. All three steps run in the
home directory, so no tool touches a checkout; the branch is never deleted. alpha #3's head has not been fetched, so
the authority paths it touches are unknown (rule 4): Enter opens it, and Merge waits in its menu.

On GitHub the guard is `gh`'s own `--match-head-commit`: one step. lib's red `trunk` is an agent's to fix, so it is folded
into the `for agents` line ([tiers](inbox.md#four-tiers)).

```console
$ grove inbox lib
? 10
forge
  [..]  Merge  ✓ lib #9: lib: faster parsing (review requested, CI success)  merge
    next: cd ~ && gh pr merge 9 --repo [GITHUB]/danielnaab/lib --merge --match-head-commit [LIB]

for agents (grove inbox --tier agents lists them)
  lib  1 red CI

housekeeping (grove inbox --tier housekeeping lists it)
  lib  1 unpushed

1 needs you: 1 forge · for agents: 1 in 1 repository · housekeeping: 1 in 1 repository
? runs: pot not found on PATH
? pins: tuteur not found on PATH
forge read [..] ago (grove forge --refresh reads it again)

```

## The read checks

`grove forge ADDRESS --pr N --expect-head SHA` reads that one pull request now, past the cache, and exits 0 when it is
open, its head is SHA, CI there is `success` and the forge says it merges cleanly. Otherwise it says what differs and
exits 10 (a person has to look); it exits 1 when the forge cannot be read. `--expect-merged SHA` exits 0 when the pull
request merged and its merge commit's parents include SHA, and says loudly when another head was merged.

```console
$ grove forge alpha --pr 3 --expect-head aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
daniel/alpha#3: open at aaaaaaa, CI success, merges cleanly: as expected

$ grove forge alpha --pr 2 --expect-merged 7777777777777777777777777777777777777777
daniel/alpha#2: merged as 9999999, a merge commit of 7777777: as expected

$ grove forge alpha --pr 2 --expect-merged 8888888888888888888888888888888888888888
? 10
grove: daniel/alpha#2 merged ANOTHER HEAD: merge commit 9999999's parents are 1111111, 7777777, not 8888888
  try: grove open alpha --pr 2

```

## Running a merge

[`grove do`](do.md) re-reads a merging item's repository past the forge cache before it shows anything, so the head,
CI and `mergeable` it shows are the forge's now; with `--rev`, a change runs nothing (exit 10), and so does a re-read
that fails (the cache's facts are not shown as current). A check that exits 10 inside `grove do` stops the steps,
and `grove do` exits 1 naming that step, as for any failed step. Under an agent marker (`CLAUDECODE`,
`CODEX_SANDBOX`, `POT`, `POT_POLICY`) no confirm class runs (exit 10): a guard, not a boundary. Its dialog shows a
`merges` block beside the steps: the repository, `#N`, base, head SHA, the merge commit style, CI, mergeable,
approvals and whose merge it is, with the reasons. Without a terminal a merge never runs, `--execute` or not (exit
10).

Several pull requests go together under one `y`: `m` marks them in the dashboard and Enter runs each one's Merge or
Land; `grove do A B` (or `--alt merge`, `--alt land`) is the CLI's form. Each is re-derived just before its steps,
and one that changed since it was shown is skipped and reported. After the steps, grove reads the repository's forge
facts again past the cache, so a merged pull request leaves the inbox at once.
