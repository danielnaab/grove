---
status: current
sources:
  - "Daniel, 2026-12-12: accepted all eighteen decisions (D1-D18) as recommended; the AGENTS.md exit-11 row is his edit"
  - "Daniel's decision, 2026-12-12 (potting-shed: task grove-inbox-cleanup, notebook/tasks/2026-12/grove-inbox-cleanup.md, 'grove tiers decided'): build all five of the lead's proposals: an agents tier with its own exit code, other hosts' items folded, superseded plans ended, a re-read after grove do, and housekeeping for worktrees with submodules and under /tmp"
  - "The lead's grove v0.12 brief, 2026-12-12: the evidence of 2026-12-09..12 (7 needs-you items on platform-vm, 1 real: 4 for another host, 1 superseded plan, 1 merged pull request, and the red forge.ci for notebook-app main among them)"
  - "potting-shed landing records: notebook/records/landing/2026-12/2026-12-10-grove-v0.11.0.md and its outcome (entry 1 failed its check at head 3248e7c9a882; entry 2 not reached), and 2026-12-10-grove-v0.11.0-b.md (#56 merged at 275660def7db, v0.11.0 tagged there): the superseded plan's head and tag are not the ones that landed (§4)"
  - "potting-shed: task grove-inbox-cleanup, 'More items (2026-12-11)': 19 landed worktrees removed, assistant's and .workstation's with --force after the lead checked every submodule (clean, every commit on a remote) (§6)"
  - "grove 0.11.0 source (275660d): src/inbox/mod.rs (tier_of, finish, Summary, housekeeping, in_scratch), src/inbox/forge.rs, src/inbox/merge.rs (merger, blocked_by), src/inbox/land.rs, src/inbox/plans.rs, src/inbox/release.rs, src/inbox/git.rs, src/sources/landing.rs, src/forge/read.rs (one_forge, pull_check), src/act.rs (read_again), src/commands/{inbox,do_,watch}.rs, src/status.rs, src/tui/{app,view}.rs"
  - "Daniel's decision, 2026-12-16 (potting-shed: task grove-backlog, notebook/tasks/2026-12/grove-backlog.md, item 1): upgrade-bot pull requests are in the agents tier, and the pin.behind items they fix fold under them; asst keeps alerts, failed scheduled runs and steward issues (§2.4)"
  - "Daniel's decision, 2026-12-17: grove is public, so its code may name only what a public family tool documents: tuteur's patterns/upgrade stays built in, other upgrade bots' branches come from [inbox] upgrade_branches in grove.toml and fold no pins (§2.4)"
  - "tuteur's upgrade workflow and ci.sh, as installed on platform-vm 2026-12-16 (template/.forgejo/workflows/tuteur-upgrade.yaml: BRANCH patterns/upgrade, PR_TOKEN from TUTEUR_PR_TOKEN; tuteur-lib/ci.sh: the pr step's allowed paths and the title 'tuteur: upgrade') (§2.4)"
  - "The inbox note (docs/concepts/inbox.md) §12 Two tiers, §18 Read your writes; the reserved-steps note (docs/concepts/reserved-steps.md) §1.1 whose merge, §1.2 merge-ready, §1.4 ('the tier does not change ... deferred until after the cleanup')"
---

# Who acts first: the agents tier, other hosts, and items that end (v0.12 design)

grove's `needs_you` tier is meant to say "Daniel has to act". On 2026-12-12 it listed 7 items on platform-vm, and 1
was real. Four were for another host (`pot.doctor` three times and a `host.step` switch for the Mac), which nothing
on platform-vm can do. One was `plan.land` for an expired plan whose release a later plan had landed. One was a pull
request merged hours before. The real one, `forge.ci` for notebook-app `main`, was an agent's to diagnose, and sat
for a day among the noise. Five `release.unreleased` items that week were the lead's to prepare, not Daniel's.

Daniel decided (2026-12-12) to build all five changes below as grove v0.12. This note makes them exact. It is to
be built test-first. The choices the decision left open are numbered (**D1** …) where they come up, and listed one
line each under [For Daniel](#for-daniel) at the end. grove v0.12 implements it.

What does not change: ids, `rev`, `short`, classes, steps, `grove show`, `grove do` and its confirm rules. A tier
says who acts first; it never makes a step run, and it never changes who may confirm one. An agent still cannot
answer a `y` (agent markers, `/dev/tty`); an agents-tier item whose step is `push` or above is done by the agent with
its own tools (`gh`, `fj`, `release-prepare`), as today.

## 1. Four tiers

| tier | means | listed | counts toward |
|---|---|---|---|
| `needs_you` | Daniel decides or confirms | in full | exit 10, `blocked` |
| `agents` (new) | an agent acts first; Daniel's part, if any, comes later as a needs-you item | one line per repository | exit 11, the agents count |
| `housekeeping` | chores that can wait | one line per repository | nothing |
| `elsewhere` (new) | the item runs on another host | one line per host; in full on that host | nothing |

The tier is a pure function, `inbox::tier::of(kind, verb, facts, where, host)`, in a new module
`src/inbox/tier.rs`, which replaces `tier_of` and the `WAITING_ON` branch in `finish`. Its inputs are the item's
kind and facts grove already derives: the `pull`, `merge` and `land` facts of a pull request, the verb's
"Waiting on" prefix, and `where`. It reads nothing new, so the tier is the same in `grove inbox`, `--json`, the
saved inbox, `grove watch` and the dashboard. It is applied in this order; the first rule that holds decides:

1. `where` is not this host: **`elsewhere`** (§3).
2. The verb starts with `Waiting on`: **`housekeeping`** (as §18 of the inbox note; unchanged).
3. `git.*`, `pin.behind`: **`housekeeping`** (unchanged); and `check.unrun` and `facts.unpushed` ([commit facts](commit-facts.md) §5, Daniel, 2026-12-24).
4. `release.unreleased`: **`agents`** (§2.1).
5. `forge.ci`: **`agents`** (§2.2).
6. `forge.pr`: by §2.3's table (an upgrade bot's: §2.4).
7. Every other kind: **`needs_you`** (unchanged: `plan.*`, `run.*`, `runner.stopped`, `host.*` and `pot.doctor`
   of this host, `forge.credential`, `ask`).

**D8.** No other kind moves in v0.12. `run.review` (a pot run's commits to fetch) and `run.stopped` are candidates,
but a run's review is where Daniel sees an agent's work, and a stop asks for his grant, so they stay `needs_you`.
Alternative: `run.review` to `agents`. Not recommended without evidence that the lead reviews runs for him.

## 2. The agents tier

### 2.1 `release.unreleased`

Every state of the item is the lead's: Prepare release (`release-prepare`, which the lead runs as the
potting-shed script), Write plan (`local`) and Commit plan (manual). Daniel's part starts at Sign plan, which is a
`plan.sign` item and stays `needs_you`. Waiting on PR stays `housekeeping` (rule 2 comes first).

**D7.** Prepare release stays the item's `next`, class `push`, as today: grove still offers it to Daniel's key when
he wants it. Only the tier moves. Alternative: make the step manual text for the lead. Not recommended: it removes
a working path and changes a class, which this design avoids.

### 2.2 `forge.ci`

A red default branch is an agent's to diagnose and fix, on every repository. The fix is a pull request; if its merge
is Daniel's (an approval-gated repository), that pull request becomes a needs-you item in its own right (§2.3).

**D3.** `forge.ci` is `agents` on approval-gated repositories too. Alternative: `needs_you` where the protection
requires approvals (homelab, notebook-app). Not recommended: grove reads protection only for merge candidates, so
the rule would need a new read, and the evidence item (notebook-app `main`, an approval-gated repository) was an
agent's to fix.

### 2.3 `forge.pr`

Whose next step it is, from facts the producer already computes (`pull`, `merge` from reserved steps §1.1-1.2,
`land` from inbox note §14). First row that holds:

| # | the pull request | tier | why |
|---|---|---|---|
| 1 | requests Daniel's review (`pull.review_requested`), checked out or not | `needs_you` | he was asked |
| 2 | head not `agent/*` (`pull.agent` false: Daniel's own) | `needs_you` | his own work (**D6**) |
| 3 | an agent's, `pull.draft` | `agents` | the agent is still working |
| 4 | an agent's, `pull.ci.state` is `failure` or `pending` | `agents` | waiting on CI, or CI to fix |
| 5 | an agent's, `merge.blocked_by` has `not mergeable` | `agents` | a conflict: a rebase is the agent's |
| 6 | an agent's release branch (`agent/release-X.Y.Z`) whose `land.fast_forward` is `false` | `agents` | Land and tag needs a fast-forward: a rebase |
| 7 | an agent's release branch, otherwise | `needs_you` | its landing is the plan's, which Daniel signs (**D5**) |
| 8 | an agent's, `merge.merger` is `agent` | `agents` | an agent may merge it (reserved steps §1.1) |
| 9 | an agent's, `merge.merger` is `you` | `needs_you` | his merge or his approval (rules 2-5 of §1.1) |
| 10 | an agent's, no `merge` fact (CI `none`, or no merge facts read) | `needs_you` | grove cannot say an agent may merge it (**D4**) |

- A `merger: you` pull request that is blocked only by `mergeable unknown` (GitHub computes it lazily) stays
  `needs_you` (row 9): unknown never moves work to an agent, and a tier that flips on a lazy field would make the
  watcher flicker.
- `needs approval`, `approvals unknown` and `merge commits not allowed` keep row 9: each is for Daniel (approve in
  the browser, or merge there).
- The item's verb, steps, sentence and alternatives are unchanged. The sentence gains nothing: the tier says who.

**D4.** Row 10: an agent's pull request with CI `none` (no CI) stays `needs_you`. Alternative: `agents`. Not
recommended: without CI, merge-readiness is never computed (reserved steps §1.2), so "an agent may merge it" is not
a fact grove has.

**D5.** Row 7: release branches are never `agents` by `merger`, even where an agent may merge (grove on GitHub): a
release lands through a plan, merge and tag together, and a release branch merged alone would leave its plan's
merge entry to fail. Alternative: apply rule 8 to release branches too.

**D6.** Row 2: Daniel's own pull requests stay `needs_you` even with red CI. Alternative: row 4 for his too. Not
recommended: nobody but Daniel works on his branches.

### 2.4 Upgrade pull requests (2026-12-16)

On 2026-12-16 thirteen of tuteur's weekly upgrade pull requests were open with CI green, and `grove inbox` said
"Nothing needs you": their head is not `agent/*` and nobody requested a review, so no `forge.pr` item was made.
Daniel decided (2026-12-16) that they are in the agents tier, and that the `pin.behind` items they fix fold under
them.

- **Recognised by the branch.** tuteur's upgrade workflow pushes to `BRANCH: patterns/upgrade` (since tuteur
  0.3.0; before, `tuteur/upgrade`, which the job now deletes) and opens the pull request with the token in
  `TUTEUR_PR_TOKEN`, a user's, which differs per repository. So the head branch, which the producer documents, is
  the rule, not the author or the title. The forge read sets `pull.upgrade` (`forge::read::is_upgrade`), and
  `grove forge` notes `upgrade`.
- **Other bots' branches are config** (Daniel, 2026-12-17). grove is public, so its code names only what a public
  family tool documents: tuteur's branch is built in. Another upgrade bot's head branches are listed in grove.toml,
  `[inbox] upgrade_branches = ["example-kit/upgrade"]` ([config](../reference/config.md#upgrade-bots)), added to
  the built-in one. A pull request from one is an upgrade as tuteur's is (an item, `agents`, its merge a person's)
  but folds no pins: the pins grove reads are tuteur's to move. `grove config check` rejects a value that is no
  git branch name, `patterns/upgrade` itself, and an agent's `agent/*` branch.
- **An item.** An open upgrade pull request is a `forge.pr` (`pr:FORGE_HOST/OWNER/NAME#N`, as every pull request),
  titled `… (an upgrade bot's, CI success)`; its sentence says it `is an upgrade bot's`. It is a merge candidate
  (reserved steps §1.2) as an agent's is, and its merge is a person's (`merger: you`, why `an upgrade bot's pull
  request`): the steps are the ones a pull request already has (Open PR, Merge when ready). It gets no Land: Land
  is for your and agents' branches (inbox note §14).
- **The tier.** Row 1 (review requested) still comes first. After it, an upgrade bot's pull request is `agents`,
  whatever its CI, conflict or merger: an agent reads the upgrade first (what moved, whether the checks pass, what
  `tuteur migrate` says), and Daniel's part, a merge, comes to him when the agent brings it.
- **Pins fold under it** (tuteur's only). While it is open, the repository's `pin.behind` items for patterns (`pattern NAME`) and
  for tuteur's own pin (`tuteur`) that are `behind` and pinned at a tag carry `folded_into`, the pull request's
  id, as old worktrees fold into their cleanup item (inbox note §12): not listed or counted in housekeeping, and
  still found by id. `tuteur upgrade` moves a tagged pin to a newer tag; it leaves a pattern pinned at a bare
  commit alone, and a pin off release is at no release to move on from, so those stay housekeeping and stay wrong
  after the merge. Flake inputs (`flake input NAME`) do not fold: the inputs tuteur moves are its own (the `tuteur`
  pin) and inputs that follow a branch, such as pot, which it moves to the branch's newest signed commit, not to
  the release grove compares the pin with. The pull request gains a `pins` fact (`[{ id, title }]`) and its
  sentence says `N pins behind in this repository are folded under it`. Its agents line reads `app  1 upgrade · 1
  pin behind`.
- **Which pins, exactly, is not read.** A pin the upgrade held back (a breaking version) folds too. Knowing exactly
  would need no forge read: `grove sync` fetches `origin/patterns/upgrade`, and the gitlinks at that ref
  (`git ls-tree origin/patterns/upgrade patterns/`) against each pin's commit say which ones it moves. That is
  **U2** below.

## 3. Other hosts fold

An item whose `where` is not this host (another host's report: `host.step`, `host.report`, `pot.doctor`,
`runner.stopped`) has tier `elsewhere` on this host. On its own host the same item (same id) is derived with
`where` equal to that host, so it gets its kind's tier there and is listed in full.

- **Lines.** `elsewhere` items show as one line per host, like housekeeping's per repository:
  `flexion-mac-L4C4WDQCLK · 1 switch · 3 doctor`. The parts, in this order: `N switch`, `N pull`, `N bump` (the
  `host.step` steps, from the id's `STEP`), `1 report` (`host.report`), `N doctor` (`pot.doctor`), `N grant`
  (`runner.stopped`).
- **Counts.** They count toward neither 10 nor 11, nor `blocked`. `summary.elsewhere` (already "items for another
  host") is now exactly the `elsewhere` tier's count.
- **Run.** Unchanged: `grove do` shows a cross-host item and exits 10 without running it.

**D13.** `elsewhere` is a tier value, decided before every other rule. Alternative: keep the kind's tier and add a
fold flag. Recommended because every consumer (the exit, `grove watch`, the dashboard's title, a script reading
`--json`) already filters on `tier`, so one value changes all of them consistently, and `tier == "needs_you"` keeps
meaning "on this host, for Daniel".

## 4. Superseded plans end

A plan item (`plan.sign` or `plan.land`, expired or not) ends when every entry it would land is **settled**,
whoever settled it. The evidence plan, `2026-12-10-grove-v0.11.0`, shows what "settled" has to cover: its merge
entry's head `3248e7c9a882` failed its check and was never merged (the branch was rebased; #56 merged at
`275660def7db`), and its tag entry names `v0.11.0 at 3248e7c9a882`, while `v0.11.0` exists, signed, at
`275660def7db`. Under a rule of "merged heads, tags at the plan's SHA" alone, this plan would never end.

An entry is, from the plan's facts plus git (the repository's checkout here, as of the last fetch) and the forge
facts' open pull requests:

| entry | state | when |
|---|---|---|
| `merge REPO#N BASE -> SHA` | `done` | SHA is an ancestor of `REMOTE/BASE` in a checkout of REPO here (`git merge-base --is-ancestor`) |
| | `closed` | not done (a head missing here is not done), and the forge's open pull requests of REPO, read after the plan was written, do not include #N: it was merged at another head, or closed. The lander would refuse it |
| | `open` | #N is open and its head is not on BASE: landable |
| | `unknown` | no checkout of REPO here, git cannot read it, or the forge's pull requests of REPO are unknown |
| `tag REPO TAG at SHA` | `done` | a signed `TAG` exists locally and names SHA |
| | `taken` | a `TAG` exists locally and names another commit, or is not signed: tags never move, so this entry can never land |
| | `open` | no `TAG` locally |
| | `unknown` | no checkout of REPO here |

**Settled** is `done`, `closed` or `taken`. A plan ends when every entry is settled; one `open` or `unknown` entry
keeps it (unknown is not ended, inbox note §2). An entry kind grove does not know keeps it too.

- **Where.** `src/sources/landing.rs`: `Entry` gains the merge entry's `pr`, `base` ref and full `head` SHA
  (`merge: Option<MergeEntry>`); the tag entry already has `tags`. `src/inbox/plans.rs`: a new
  `settle(ctx, setup, drafts, open)` that drops settled plans' drafts and adds the `settled` fact (below) to the
  rest. It runs in `collect_with` after the forges are read, beside `release::hand_off`, because `closed` needs
  the open pull requests (`OpenPulls`, which already carries numbers).
- **Fact** (added): `settled`, a list of `{ entry, state }` in the plan's order, on every plan item, so a plan that
  stays says which entries are still open. `rev` does not change: a state change of an entry is not new to Daniel
  until it ends the item.
- **`release.unreleased`** reads plans to decide "a plan for it exists". An ended (settled) plan no longer counts
  there either, whether git or the forge's pull requests settled it: `release::items` notes which open plans hold
  each release, and `release::unheld` drops a release item only while one of them stays after `settle` (lead's
  decision in the review of #60, 2026-12-12: it only shows more work, never less).
- **A stale list.** A pull request missing from its repository's list is `closed` only when the list was read after
  the plan was written (its `created`, else when its file was committed). A list from the cache, or one served
  after a failed refresh, may predate a pull request the plan names: then the entry is `unknown` (review of #60).
- **Badly formed entries** are `unknown`: a merge entry with no `pr` (or 0) or a head that is not 40 hex digits (it
  never reaches git as a revision), a tag entry with no tag or a commit shorter than 7 hex digits.

**D14.** `closed` and `taken` count as settled, not only `done`. Alternative: the strict rule (merged heads, tags at
the plan's SHA). Not recommended: it does not end the evidence plan, nor any plan replaced after a rebase, which is
the usual way a plan is superseded.

**D15.** A settled plan ends whether it is signed, unsigned or expired; no outcome is required. Alternative: only
expired plans. Not recommended: an unsigned plan whose entries all landed elsewhere is a request to sign something
moot.

## 5. Re-read after `grove do`

Today `grove do` already reads the touched repositories' forge facts again past the cache (inbox note §18), and
still printed "still in the inbox" after every merge or land that week. Two causes in the source:

- `read_again` refreshes through the forge cache's lock. When another grove (`grove watch`, the dashboard) is
  refreshing, `one_forge` waits, sees that the cache's `refreshed_at` changed, and serves the cache, although that
  refresh may have started before the merge (`Locked::Waited`); or it gives up (`Locked::Busy`).
- The list it reads is the list of open pull requests: GitHub's is a conditional request (`If-None-Match`), and a
  forge marks a pull request merged after a Land's push only when it has processed the push.

**The re-read.** After the steps of an item that merges or lands a pull request exit 0, grove reads each such pull
request by number, past the cache, unconditionally: the existing `forge::read::pull_check` (`GET
/repos/{o}/{r}/pulls/{n}`), the read `--expect-merged` uses. Which items:

| item | pull requests re-read |
|---|---|
| `forge.pr` run as Merge, Land, or Land and tag (`next` or `--alt`) | itself |
| `plan.land` | each `merge` entry's `REPO#N` |

- **Closed.** When the read says `closed` (merged or not), grove records it in that forge's cache as a **closed
  record**, `closed["OWNER/NAME#N"] = { merged, head_sha, observed_at }`, under the cache lock (waiting for it, up
  to the refresh deadline). The `forge.pr` producer drops an open pull request that has a closed record observed
  after the list entry was. So the derive that `read_again` does next, the saved inbox, and every later read of
  the cache, show it ended at once. A closed record is dropped when a list read after it no longer has the pull
  request, or after a day. A pull request reopened later shows again as soon as a list read is newer than the
  record.
- **Still open after a Land.** The forge has not processed the push yet. grove reads it again, at most twice more,
  1 s and then 2 s later. If it is still open, the item stays with its `acted` mark ("done N ago · confirming",
  §18), and `grove do` prints `landed; the forge has not marked it merged yet: grove show ID` instead of "still in
  the inbox".
- **The read fails** (forge, credential): nothing is recorded, the item stays with its `acted` mark, and `grove do`
  says so with `try: grove forge --refresh`. The steps' own exit decides `grove do`'s exit, as today.
- **The lock.** `read_again`'s narrowed refresh no longer accepts a refresh that finished while it waited unless
  that refresh started after the steps ended (its `refreshed_at` is the time it started): read-your-writes needs
  a read that began after the write.
- **`grove/1`:** `grove do --json`'s result gains `reread: [{ pull: "HOST/OWNER/NAME#N", state, merged,
  observed_at }]` or `reread: [{ pull, unknown: WHY }]`. The cache's closed records are grove's state, not
  `grove/1`.
- **Where.** `src/act.rs` (`read_again`: the pull reads, the retries, the closed records), `src/forge/read.rs` (the
  lock rule in `one_forge`; a `record_closed` beside `pull_check`), `src/forge/cache.rs` (the `closed` map, its
  pruning), `src/inbox/forge.rs` (drop closed), `src/commands/do_.rs` and `src/tui/mod.rs` (the message).

**D16.** The closed record lives in the forge cache and outranks an older list. Alternative: only remove the item
from the saved inbox. Not recommended: the next derive from the cache (the dashboard's 10 s refresh, `grove inbox`
within the cache's 5 minutes, a 304 from GitHub) would bring it back.

The potting-shed #46 case (merged by someone else, hours before, still listed) is not an after-`grove do` case; see
[Not settled](#not-settled).

## 6. Housekeeping

### 6.1 Old worktrees with submodules

git refuses `git worktree remove` for a worktree that contains submodules, even clean ones. The lead removed such
worktrees with `--force` after checking every submodule by hand. The `git.worktrees` producer (`src/inbox/git.rs`)
does the same check for each old worktree, with reads only (`git --no-optional-locks`).

`git worktree remove --force` deletes the worktree's admin dir, `$(git -C WT rev-parse --git-dir)`
(`.git/worktrees/NAME`), and with it every submodule git dir under its `modules/`: every branch, tag, note, stash,
other ref and reflog in them, whether or not the index still names the submodule (`git rm` of a submodule, or a
rename, leaves its git dir there). So the check is one rule over every such git dir (amended by the lead after two
reviews of the build, 2026-12-12: it narrows when `--force` is offered, keeping this section's intent, no lost
work):

1. **Which git dirs.** Every git dir under the admin dir's `modules/`, found by walking the directories, at any
   depth, including the `modules/` inside each git dir (a directory with a `HEAD` is one; a name may hold slashes);
   not from the index or `.gitmodules`. A directory without a `HEAD` is part of a name with slashes only when it
   holds directories alone, and at least one; anything else under a `modules/` tree (a partial or failed clone, a
   stray file, an empty or unreadable directory) fails: `(modules/X is not a git dir grove can read: look first)`.
   Also any `submodule.<name>.gitdir` the worktree's config sets, read relative to the admin dir (untested: git
   writes the key only with `extensions.submodulePathConfig`, and no fixture does), and the git dir of a
   checked-out submodule that keeps it inside its checkout.
2. **Published.** A git dir `G` counts as published when `git --git-dir G rev-list -n1 --all --reflog --not
   --remotes` prints nothing: no branch, tag, note, stash, other ref or reflog reaches a commit that no
   remote-tracking branch does. Only `refs/remotes` counts as published; a tag local to a submodule is deleted with
   it. grove reads `G` with `--work-tree G`, since the checkout `G`'s `core.worktree` names may be gone.
3. It fails when `G/worktrees/` is not empty (`submodule X has worktrees of its own: look first`), and when its
   `HEAD` cannot be read: an unborn `HEAD` (`symbolic-ref -q HEAD` names a ref that is not there) is fine, any other
   `HEAD` that names no commit is not.
4. **Clean.** Each checked-out submodule (the gitlinks of `git -C WT ls-files --stage`, mode `160000`, recursively
   into each checked-out submodule's own) is clean when `git -C SUB status --porcelain=v2 --untracked-files=normal
   --ignore-submodules=none` prints nothing; a submodule not checked out must have an empty directory. Untracked
   files count, since `--force` deletes them. Ignored files do not, since any removal deletes them, plain `worktree
   remove` too: that includes an ignored nested clone, which is lost either way.
5. The worktree itself must be clean (today's `dirty` fact).
6. Any read that fails is a failure.

`--force` is offered only when at least one such git dir exists (git's own refusal of a plain `worktree remove`
triggers on any `modules/` dir), every one is published, every checked-out submodule is clean, and the worktree is
clean. When there is none (every submodule never initialized), the step is the plain `git worktree remove`. The
step stays text (class `manual`):

- every check passes: `git -C MAIN worktree remove --force WT (2 submodules: each clean, every commit on a
  remote)`, counting the git dirs;
- otherwise: `git -C MAIN worktree remove WT` as today, followed by the first reason, adding `; the worktree is dirty
  too` when the worktree has changes of its own besides its submodules': `(submodule nix/patterns/kit has local
  changes: look first)`, `(submodule … HEAD 1a2b3c4 is on no remote: push it or look first)`, `(submodule … has a
  stash: look first)`, `(submodule … has commit 1a2b3c4 on no remote (a branch, tag, other ref or reflog): push it
  or look first)`, `(submodule … has worktrees of its own: look first)`, `(submodule … HEAD cannot be read: look
  first)`, `(submodule … cannot be read: look first)`, or with no submodule failing `(dirty: look first; git refuses
  to remove it)`. A git dir is named by its path under `modules/`; one inside another's `modules/` as `OUTER/INNER`.

The `worktrees` fact's entries gain `submodules: { count, git_dirs, unclean: [path], unpublished: [name] }` and
`force: bool` (added fields): `count` gitlinks, `git_dirs` the git dirs `--force` would delete. `unclean` also lists
a submodule git could not read; `unpublished` lists every git dir that fails, clean or not, and
each path under the admin dir that is no git dir grove can read. `rev` adds `force`, so a
worktree that becomes safe is new.

**D17.** The step stays manual text with `--force` in it. Alternative: make it a runnable `local` step. Not
recommended now: removing a checkout is the person's call (inbox note §12), and `--force` is a deletion.

### 6.2 Worktrees under a temporary directory

`git.*` items of a **worktree** (not its repository's main checkout) under `/tmp`, `/var/tmp` or `$TMPDIR`,
outside the home directory, are hidden by default as scratch (`"how": "scratch"`), like scratch runs (§12): `--all`
and the dashboard's `a` show them, `hidden.scratch` counts them. Such a worktree is not folded into a `git.worktrees`
cleanup either: its owner (a job such as vault-sync) removes it.

- To make the rule derivable from the item alone (it also marks the saved inbox, `mark_hidden`), `git.unpushed`,
  `git.behind` and `git.dirty` gain a fact `checkout: { path, main: bool }` (added).
- **Where.** `src/inbox/mod.rs` `in_scratch` (one more case), `src/inbox/git.rs` (the fact; temp worktrees not
  folded).

**D18.** Only worktrees, not a main checkout under a temporary directory: grove knows a main checkout only through
the scan globs in `grove.toml`, so one under `/tmp` was configured on purpose. Alternative: any checkout.

## 7. Exit codes, status and views

### 7.1 Exit codes

| code | `grove inbox`, `grove watch --once` |
|---|---|
| 3 | some sources unreadable (wins over 10 and 11) |
| 10 | a `needs_you` item is visible |
| 11 (new) | no `needs_you` item is visible, and an `agents` item is |
| 0 | otherwise: housekeeping or elsewhere alone, or nothing |

**D1.** Agents-only exits **11**, a new family code meaning "for agents: no person needs to decide". Alternatives:
0 (the agents' work invisible to scripts), or 10 (Daniel's watcher stays blocked, which is what this fixes). 11 is
unused in the family. AGENTS.md's table is an authority file, so the row is Daniel's to add (see the end).

**D2.** Precedence 3 > 10 > 11 > 0, as 3 already wins over 10: a partial read's list may be missing a needs-you item.

`src/exit.rs` gains `Exit::ForAgents` (11), placed after `NeedsYou` in the enum. `grove do` never returns 11.

### 7.2 `grove inbox`

```text
release
  c41e9a  Sign plan   plan 2026-12-12-tuteur-v0.7.0: unsigned, expires 2026-12-13   sign
    next: …

for agents (grove inbox --tier agents lists them)
  notebook-app   1 red CI · 1 pull request
  tuteur         1 release

elsewhere (grove inbox --tier elsewhere lists them)
  flexion-mac-L4C4WDQCLK   1 switch · 3 doctor

housekeeping (grove inbox --tier housekeeping lists it)
  assistant   14 old worktrees · 1 unpushed

1 needs you: 1 release · for agents: 3 in 2 repositories · elsewhere: 4 on 1 host · housekeeping: 15 in 1 repository
```

- Needs you in full, then the three folded tiers in this order, each as lines. An agents line's parts: `N release`,
  `N red CI`, `N pull request(s)`.
- `--tier TIER` lists one tier in full, grouped by its lines, as `--housekeeping` does today; `--housekeeping`
  stays as its alias. The exit is the whole inbox's, as now.
- With nothing needing Daniel: `nothing needs you · for agents: 3 in 2 repositories · …`.

**D9.** The agents tier is folded (one line per repository) in `grove inbox` and in the dashboard alike, and listed
with `--tier agents` or `--json`. Alternative: list it in full in `grove inbox`, folded in the dashboard. Recommended
because the two views have agreed since §12, and the lead reads `--json` or `--tier agents`, not the human list.

**D10.** `--tier TIER` (`needs_you`, `agents`, `elsewhere`, `housekeeping`) instead of `--agents` and
`--elsewhere`, keeping `--housekeeping`. Alternative: one boolean flag per tier.

### 7.3 `grove watch` and the terminal status

`status::Judge`, which the dashboard and `grove watch` share:

| the inbox | `state` | title |
|---|---|---|
| a `needs_you` item visible (10) | `blocked` | `grove: 3 need you` (unchanged) |
| agents-only (11) | `idle` | `grove: nothing needs you · 2 for agents` |
| nothing (0) | `idle` | `grove: nothing needs you` |
| partial, nothing needs you | as today: the last complete read's state while young, else `error` | |

- A complete agents-only read settles the state `idle`, as exit 0 does today.
- `grove watch --json` lines gain `agents` and `elsewhere` counts; `inbox` gains the value `agents` for an
  agents-only read.

**D11.** Agents-only is `idle`, with the count in the title. Alternative: `working`, which Rex draws as progress,
and which would claim that something runs. Daniel's watcher should read blocked only for him.

**D12.** `inbox: "agents"` is a new value of an existing field. Alternative: keep `"clear"` and let readers check the
new `agents` count. Recommended because `clear` with agents' items listed would be false; a reader that matches
the old values sees an unknown value, not a wrong one.

### 7.4 The dashboard

- **Title:** `grove · platform-vm · 1 needs you · 3 for agents · 4 elsewhere · 15 housekeeping (2 hidden) · …`; a
  part with 0 is left out except `N need(s) you`.
- **List:** needs-you items as now; then `for agents`, `elsewhere` and `housekeeping` headings, each with its lines,
  opened and closed exactly as housekeeping lines are (Enter, space, →, ←, a click), its items under the line. The
  status line on a line says its key (repository or host) and its summary.
- **Code:** `inbox::housekeeping` becomes `inbox::lines(tier, items)`, keyed by repository for `agents` and
  `housekeeping` and by host for `elsewhere`; `Row::Group` carries its tier; the list's heading is the tier's.
- The dashboard's own status record follows 7.3.

### 7.5 `grove status REPO` and `grove show`

`grove status` (a repository's facts) shows no items and does not change. `grove show` prints the tier's words on
its class line (`for agents`, `on flexion-mac-L4C4WDQCLK`); its JSON already has `tier`.

## 8. `grove/1` additions

All added; nothing renamed or removed.

| where | added |
|---|---|
| item `tier` | the values `agents` and `elsewhere` |
| `summary` | `agents`, counted as `needs_you` is |
| top level | `agents` and `elsewhere`: lines, each `{ repo, name, summary, counts, items }` as `housekeeping`'s, with `host` instead of `repo` for `elsewhere` |
| plan items' facts | `settled`: `[{ entry, state }]` (§4) |
| `git.unpushed`, `git.behind`, `git.dirty` facts | `checkout: { path, main }` (§6.2) |
| `git.worktrees` fact `worktrees[]` | `submodules`, `force` (§6.1) |
| `grove do --json` results | `reread` (§5) |
| `grove watch --json` | `agents`, `elsewhere`; `inbox: "agents"` |

## 9. Test plan (test-first)

1. **Tiers** (`tests/tiers.rs`; `docs/reference/cli/inbox.md`): every row of §2.3 against the fake forge (an
   agent's draft, CI pending, CI failure, not mergeable, merger agent, merger you, CI none, review requested,
   Daniel's own, a release branch fast-forward and not); `forge.ci` and `release.unreleased` are `agents`; exit 11
   when only those are visible, 10 with a needs-you item, 3 over both; `--tier agents`; the lines and the summary
   line.
2. **Elsewhere** (`tests/tiers.rs`; `inbox.md`): the estate's `mac` report gives `elsewhere` items, one line, no
   exit 10; with `GROVE_HOST=mac` the same ids are `needs_you` and listed in full.
3. **Views** (`tests/watch.rs`, `docs/reference/cli/watch.md`, `tests/tui.rs` snapshots, `dashboard.md`): agents-only
   is `idle` with `for agents` in the title, `--once` exits 11; the dashboard's title and the three folded headings.
4. **Plans** (`tests/plans.rs`): the two-plan evidence case in the fixture world (a rebased head, the tag landed at
   another commit by a second plan): the first plan ends; a plan with one open entry stays with its `settled` fact;
   the forge unknown keeps a `closed`-only plan; an unsigned plan whose entries all landed ends; `release.unreleased`
   no longer waits on a settled plan.
5. **Re-read** (`tests/do_.rs`, `tests/forge.rs`): with a stub `gh` that merges in the fake forge, `grove do --alt
   merge` (or `--execute` on a Land in a fixture where it runs) prints `ended`; a fake forge that still lists the pull
   request as open with a 304 is outranked by the closed record; a Land the fake forge marks merged only on the
   third read; the forge failing leaves the `acted` mark and says why; the lock rule with a refresh that started
   before the steps.
6. **Housekeeping** (`tests/housekeeping.rs`, new): an old worktree with a clean, published submodule offers
   `--force`; with an untracked file, or a submodule commit on no remote, it says why not; an uninitialized
   submodule passes; a worktree under `$TMPDIR` (outside the fixture home) is hidden as scratch and not folded.
   The fixture's submodules use `-c protocol.file.allow=always` on the fixture side only.
7. **Read only** (`tests/read_only.rs`): the new git reads (submodule status, `for-each-ref --contains`) change no
   repository.

## 10. Changes beside this note

- **AGENTS.md** (an authority file; Daniel's edit, in its own PR). In "Family CLI conventions" item 5's table, after
  the row for 10, add: `| 11   | for agents: no person has to decide, and an agent has work (`grove inbox` with
  visible agents items and no needs-you item) |`.
- **The inbox note** §12 points here for the tiers; the builders revise its tier list with the code.
- **Reference docs** with the code: `docs/reference/cli/{inbox,watch,dashboard,show,do}.md` and
  `docs/reference/json-and-exit-codes.md` (exit 11, the additions of §8).
- **Daniel's watcher** needs no change: it reads `state`, and agents-only becomes `idle`.

## Not settled

- **potting-shed #46, merged hours before and still listed.** It was merged outside `grove do`, so §5 does not
  cover it. The source suggests two ways a full refresh can serve an old list (the lock's `Busy` path, and a
  refresh that fails and serves the cache), but which one happened on 2026-12-12 is not known from the evidence.
  The `forge read N ago` line under `grove inbox` would have shown it. A builder should not guess; the lead can
  check `grove forge --json`'s `refresh` and the cache's `refreshed_at` the next time it happens.

## For Daniel

Daniel accepted all eighteen as recommended (2026-12-12). The AGENTS.md row for exit 11 (§7.1) is his edit.
Each with the recommendation; the alternative and why are at the decision.

1. **D1.** Agents-only exits 11, a new family code. Recommend 11.
2. **D2.** Precedence 3 > 10 > 11 > 0. Recommend.
3. **D3.** `forge.ci` is `agents` on approval-gated repositories too. Recommend.
4. **D4.** An agent's pull request with no CI stays `needs_you`. Recommend.
5. **D5.** Release branches (`agent/release-X.Y.Z`) are never `agents` by `merger`, only when CI, a conflict or a
   rebase blocks them. Recommend.
6. **D6.** Daniel's own pull requests stay `needs_you`, even with red CI. Recommend.
7. **D7.** `release.unreleased` moves tier only; Prepare release stays a `push` step offered to Daniel's key.
   Recommend.
8. **D8.** No other kind moves in v0.12 (`run.review`, `run.stopped`, asks, plans stay `needs_you`). Recommend.
9. **D9.** The agents tier is folded per repository in both `grove inbox` and the dashboard. Recommend.
10. **D10.** `grove inbox --tier TIER`, keeping `--housekeeping` as an alias. Recommend.
11. **D11.** Agents-only reports `idle`, `grove: nothing needs you · N for agents`. Recommend.
12. **D12.** `grove watch --json`'s `inbox` gains the value `agents`. Recommend.
13. **D13.** `elsewhere` is a fourth tier value, decided first. Recommend.
14. **D14.** A plan entry is settled when done, its pull request closed, or its tag taken at another commit.
   Recommend: the strict rule would not end the evidence plan.
15. **D15.** A settled plan ends whether signed, unsigned or expired. Recommend.
16. **D16.** After a merge or land, a closed record in the forge cache outranks an older open list. Recommend.
17. **D17.** Clean up with submodules stays manual text, with `--force` only when every check passes. Recommend.
18. **D18.** Only worktrees under a temporary directory are scratch, not main checkouts. Recommend.

Upgrade pull requests (§2.4, 2026-12-16), built as recommended; for Daniel to confirm:

1. **U1.** An upgrade bot's pull request is `agents` even when it is green and its merge is his (`merger: you`).
   Alternative: §2.3's rows 3-10 as for an agent's, which would have put the thirteen green ones of 2026-12-16 in
   needs-you. Recommend `agents`, as decided; the agent brings the merge to him.
2. **U2.** Fold every behind, tagged pattern and tuteur pin of the repository, not exactly the ones the branch
   moves.
   Alternative: compare the gitlinks at `origin/patterns/upgrade` (fetched by `grove sync`; a git read, no forge
   read) with each pin's commit, and fold only those that move. Recommend the exact form as a follow-up.
3. **U3.** Recognise the branch `patterns/upgrade` alone, whoever opened the pull request. Alternative: also
   require the author or the title `tuteur: upgrade` (the title gains `[checks failing] ` when the checks fail).
   Recommend the branch alone: it is what tuteur's workflow names. Daniel decided (2026-12-17): tuteur's branch
   built in, other bots' branches from `[inbox] upgrade_branches`, folding no pins.
