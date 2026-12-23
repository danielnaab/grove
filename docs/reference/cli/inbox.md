---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §1-§3 and §10, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - pot's contracts/runs-1.md (runs/1) and tuteur's contracts/status-1.md (status/1)
  - "G2.1 UX pass, slice 1: two tiers, decided by Daniel 2026-12-01 (docs/concepts/inbox.md §12)"
  - "G2.1 UX pass, slice 2: verbs, sentences and alternatives, decided by Daniel 2026-12-01/02 (docs/concepts/inbox.md §13)"
  - "The saved inbox (--cached), for Rex's picker, asked for by Daniel 2026-12-07: a read took 7-8 s on platform-vm"
  - "Read your writes, marked acted items and Write plan (docs/concepts/inbox.md §18), agreed by Daniel 2026-12-08"
  - "Superseded plans end (docs/concepts/tiers.md §4, D14 and D15), accepted by Daniel 2026-12-12"
  - "Housekeeping: old worktrees with submodules and worktrees under a temporary directory (docs/concepts/tiers.md §6, D17 and D18, accepted by Daniel 2026-12-12)"
  - "Who acts first (docs/concepts/tiers.md §1-3, §7): the agents and elsewhere tiers, exit 11, --tier; Daniel accepted D1-D18 2026-12-12"
  - "Landed worktrees without items, and no 'no upstream' for them (docs/concepts/inbox.md §12; grove backlog item 2, 2026-12-16)"
---

# grove inbox

`grove inbox [ADDRESS] [--all] [--tier TIER | --housekeeping] [--cached | --no-wait] [--json]` lists what needs you, as **items**: one thing to look at or do, with the command that does
it (`next`). The inbox is derived from facts each time it runs; nothing marks an item done. An item ends when the
facts that produced it change (the branch is pushed, the run is fetched).

The inbox reads local sources, the host reports grove keeps, and the forges in `[forges]` ([`grove forge`](forge.md), whose transcript shows forge items; none are configured here). The forges' facts come from their cache while it is fresh (5 minutes), and with forges configured the last line says how old they are (`forge read 2m ago (grove forge --refresh reads it again)`):

| kind | from | one item per | next (class) |
|---|---|---|---|
| `git.unpushed` | git | branch ahead of its upstream, or with no upstream while the repository has a remote (not in an old worktree, whose commits are on the default branch) | `git -C PATH push` (push); with no upstream, `git -C PATH push -u REMOTE BRANCH` (push) |
| `git.behind` | git, as of the last fetch | clean branch behind its upstream, not ahead | `git -C PATH merge --ff-only @{u}` (local) |
| `git.dirty` | git | checkout with uncommitted changes | none: committing is yours |
| `git.worktrees` | git | repository with old worktrees, with items or none (below) | `git -C MAIN worktree remove PATH` per worktree, as text (manual): removing a checkout is yours; `--force` only for a worktree whose submodules are each clean and on a remote or a tag (below) |
| `run.review` | `pot runs --json` (runs/1 or runs/2) | pot run in `review` | `pot review ID --fetch` in its workspace (read) |
| `run.stopped` | `pot runs --json` (runs/1 or runs/2) | workspace whose newest run is a stop not granted since, in a checkout that is still there | pot's `fix`, when it is `pot grant …` (sign); otherwise its text (manual) |
| `runner.stopped` | a pot runner's status file, `pot-runner-status/1` (homelab's), from `hosts.HOST.runners` | repository whose runner's newest run is a grant stop not granted since | `pot-runner-grant grant NAME --from CHECKOUT --commit SHA` in `~` (sign); see [runner.md](runner.md) |
| `pin.behind` | `tuteur status --json` (status/1), `flake.lock` | pin behind its provider's latest release, or off release (as `grove rollout`) | `tuteur upgrade …` or `nix flake update …` (local); a flake input that names its tag is manual |
| `host.step` | `~/.config/grove/activated/REPO` (this host), host reports (others) | host and config repository whose activated commit is not the repository's `HEAD` here | `hosts.HOST.after` as `sh -c` in the repository (host) |
| `host.report` | host reports | report not verified, or older than 2 days | on that host, `grove here --report`, signed and copied (manual) |
| `release.unreleased` | git (local tags, `origin/main` as of the last fetch, remote `agent/release-*`), `tuteur release verify --json` (release/1), the release conventions | repository with a signed `vX.Y.Z` tag and commits on `origin/main` after the latest, that no open landing plan names, and that no landed plan tagged since (a plan whose outcome landed every entry, tagging a newer version at a commit that holds `origin/main`: the tag landed, and the checkout has not fetched it yet) | `release.prepare` from grove.toml with `{repo}`, `{path}`, `{version}` filled in (push); without it, manual. With a release branch already prepared: **Write plan**, `asst land plan OWNER/NAME#PR OWNER/NAME@vX.Y.Z --id DATE-NAME-vX.Y.Z --out PLANS/YYYY-MM` (local); **Commit plan** once written (manual); **Waiting on PR** while it has no pull request (manual, housekeeping) |
| `plan.sign` | landing plans (`landing-plan/1`) under `release.plans`, at its checkout's `HEAD` | plan with no `ID.md.sig` beside it, not expired, and an entry not settled (below) | `ssh-keygen -Y sign -f KEY -n landing-plan ID.md` (sign), then the lander's preflight `asst land --plan ID.md --dry-run --sign-tags --json` (read) |
| `plan.land` | landing plans, their `.sig` and the lander's `ID.outcome.json` | signed plan the lander has not landed in full; or an expired plan not landed; either with an entry not settled (below) | `asst land --plan ID.md --sign-tags` (merge); expired: ask the lead for a new plan (manual) |
| `pot.doctor` | `pot doctor --json` (doctor/1) here, and each host report | row `pot doctor` marks, on a host | pot's `fix`, or "run `pot doctor`" (manual) |
| `forge.pr` | forge facts (`grove forge`), from the cache when fresh | open pull request that is yours, an agent's (`agent/*`), an upgrade bot's (tuteur's `patterns/upgrade`, or a branch in `[inbox] upgrade_branches`), or requests your review; a review request in a repository not checked out | `grove open . --pr N` in the checkout (read); not checked out: open its URL (manual) |
| `forge.ci` | forge facts | default branch whose CI is red | `grove open . --ci` in the checkout (read) |
| `forge.credential` | the forge's credential command | forge whose credential command is not configured, not on `PATH`, or fails | how to make a read token and save it without echoing it (manual) |
| `task.review` | repository facts: `*.facts.json` documents under `tasks/1` (notebook-kit's) at each main checkout's `HEAD` | active task whose `surface_on` is today or earlier (the host's local date) | `git -C CHECKOUT show HEAD:PATH --` (read); none when PATH is not a file at `HEAD`; see [tasks.md](tasks.md) |

In the list, a `forge.pr` title starts with its CI as one character: `✓` success, `✗` failure, `•` pending, `·` none
or unknown; a `forge.ci` title starts with `✗`.

A `release.unreleased` item's facts are the release conventions (a `CHANGELOG.md` section per tag, signed
`vX.Y.Z` tags, pot's `release.json`) and tuteur's check of the latest release: `latest`, `verified` (release/1),
`unreleased` (commits and `origin/main`), `conventions` (whether `CHANGELOG.md` at the latest tag has its section,
`vX.Y.Z` tags that are not signed, the version file `release.json` names), `prepared` (remote `agent/release-X.Y.Z`
branches above the latest release: one at or below it is a left-over, and `agent/release-verify` is no version) and `version`: the newest (first) `CHANGELOG.md` section at `origin/main` when it is above the latest release, else the
patch after the latest release; a version already tagged is passed over (tags never move). It counts from the latest **signed**
release, the one the title names ("since v1.1.0"), never from the highest version tag: tuteur's history holds
graft's `v2.x` tags and changelog sections below its own `v0.4`, and an unsigned `v1.2.0` is no release. An open landing plan
that names the repository ends the item: the plan's items carry it from there. A plan whose every entry is settled
(below) has ended: the release does not wait on it.

**A superseded plan ends** (the [tiers note](../../concepts/tiers.md) §4). A plan item, `plan.sign` or `plan.land`,
signed or not, expired or not, ends when every entry it would land is **settled**, whoever settled it. Each entry is
read from git (the repository's checkout here, as of the last fetch) and the forge facts' open pull requests:

| entry | `done` | `closed` | `taken` | `open` | `unknown` |
|---|---|---|---|---|---|
| `merge REPO#N BASE -> SHA` | SHA is an ancestor of `REMOTE/BASE` | not done (a SHA this checkout does not have counts as not done), and the forge's open pull requests of REPO, read after the plan was written, do not include #N (merged at another head, or closed) | | #N is open | no checkout of REPO here, git cannot read `REMOTE/BASE`, the forge's pull requests of REPO are unknown or were read before the plan was written (`created`, else its commit), or the entry is badly formed (no `pr`, a head that is not 40 hex digits) |
| `tag REPO TAG at SHA` | a signed `TAG` names SHA | | `TAG` names another commit, or is not signed (tags never move) | no `TAG` here | no checkout of REPO here, or the entry is badly formed (no tag, a commit shorter than 7 hex digits) |

Settled is `done`, `closed` or `taken`. One `open` or `unknown` entry keeps the plan, and so does an entry of a kind
grove does not know (`unknown`). A plan that stays has the fact **`settled`**: each entry, as the lander renders it,
with its state, in the plan's order. A state change does not change the item's `rev`.

**A prepared release is handed on** (the [inbox note](../../concepts/inbox.md) §18): Prepare release, Write plan,
Sign plan, Land plan. With a prepared branch, the forge facts give its open pull request, and the next step writes
the landing plan: `asst land plan OWNER/NAME#PR OWNER/NAME@vX.Y.Z --id DATE-NAME-vX.Y.Z --out PLANS/YYYY-MM`
(class `local`, in the checkout), where `OWNER/NAME` is the repository's forge slug, `X.Y.Z` the branch's version,
`DATE` today (UTC), `NAME` the repository's name on the forge, and `PLANS` is `release.plans`. The fact
`hand_off` says which step it is (`state`: `write`, `commit` or `waiting`), with the branch, the pull request and
the plan's id. Plans are read at their checkout's `HEAD`, so once the plan file is written (any day's
`PLANS/*/*-NAME-vX.Y.Z.md`), the step is **Commit plan** (manual: committing is yours), and once it is committed
the item ends and the plan's Sign plan takes over. While the forge has no open pull request from the branch, the
step is someone else's: **Waiting on PR**, manual, and in the housekeeping tier (`N waiting` on the repository's
line), not "needs you". Without the forge's facts for the repository, or without `release.plans`, Write plan is
manual and its text is the command, with what is missing to fill in.

Every item has:

- **`id`**, what the item is about (`KIND:HOST:…`), stable across refreshes; **`short`**, the first 6 hex
  digits of the id's SHA-256, which every command accepts (or any unique prefix of 4 or more); and **`rev`**,
  a digest of the facts whose change makes the item new.
- **`class`**: the highest class of its steps, `read` < `local` < `push` < `sign` < `merge` < `host`, or `manual`
  (grove cannot run it) or `none` (nothing to run).
- **`where`** and **`runs_here`**: the host it runs on, and whether it may run here. It may not when a step
  changes a production repository of this host, the item is for another host, a step is manual, or grove is
  inside a pot run; `why_not` says which.
- **`signs`**, on an item whose step signs (`plan.sign`): the file and its SHA-256, whether it is byte-identical
  to its checkout's `HEAD` blob (`matches_head`; when it is not, the item does not run), the namespace, the key's
  path (`git config user.signingkey`), and the plan's entries. On `plan.land`, `tags` lists the tags the lander
  signs with the same key.
- **`facts`**, each with its `source` and `observed_at`, and `next`: steps of `{argv, cwd, class}` (run without
  a shell) or `{manual}`.
- **`verb`**, what running `next` does, for people (`Push`, `Fast-forward`, `Review run`, `Grant`, `Upgrade pin`,
  `Prepare release`, `Sign plan`, `Land plan`, `Open PR`, `Open CI`, `Clean up`), and **`sentence`**: what
  happened and what you would do, in plain words. The human list shows the verb where it showed the kind.
- **Land** on a pull request that is yours or an agent's, not a draft, checked out here: `git -C REPO fetch
  REMOTE` then `git -C REPO push REMOTE SHA:refs/heads/BASE` (push), pinned to the head SHA the forge gave. Its
  `land` fact says CI at that head, whether it is a fast-forward of the base and which authority paths
  (`AGENTS.md`, `CLAUDE.md`, `.claude/`, `.pi/`, `.github/`, `.forgejo/`) it touches, read with git as of the last
  fetch. Land is the item's `next` (verb `Land`) when CI is green, it is a fast-forward and it touches no authority
  path; otherwise `next` opens the pull request and Land is the `land` alternative. A head that is not a
  fast-forward has no Land. On `agent/release-X.Y.Z`, when `tuteur release check` (tuteur's `release-check/1`) says `pass`, **Land and tag** adds the
  check again and tuteur's tag steps (`tag` alternative, or verb `Land and tag`, class `sign`), and **`signer`** says
  which key signs the tag: the security key in your ssh agent, else git's signing key. The forge marks the pull
  request merged when its commit reaches the base branch. See [the inbox note](../../concepts/inbox.md) §14.
- **`alternatives`**, when there are any: other things to do with the item, from the commands of the tool that
  owns it, each `{key, verb, class, next}`: a run in review offers pot's `show` (`pot review ID`), `log` (`pot
  runs ID`) and `discard` (`pot review ID --discard`, local); a stopped run its `log`; a branch ahead or behind
  `log` (its commits); a dirty checkout `status` (`git status`); a tuteur pin `status` (`tuteur status`); an
  unreleased provider `log`. [`grove do ITEM --alt KEY`](do.md) runs one.

A config repository's pull and bump are not host items: its checkout already gives `git.behind` and
`pin.behind` for the same facts. Another host's steps are shown with `where` naming that host and never run
here.

Items you [snoozed or dismissed](snooze.md) are left out and counted (`hidden` in JSON); `--all` lists them
too, each with how it is hidden. A pot run in a **scratch workspace** (under `/tmp`, `/var/tmp` or `$TMPDIR`,
outside your home directory, and no checkout grove knows: the clones agents make to test in) is hidden the same
way, by default (`"how": "scratch"`, counted in `hidden.scratch`); `--all` shows it. So are the `git.*` items of a
**worktree** (not a main checkout) under one of those directories, outside home, such as a sync job's: the job
removes it, so it is not folded into an old-worktrees item either. grove keeps nothing for it in
`hidden.json`, so `grove unhide` has nothing to remove. `grove inbox` runs nothing; [`grove do`](do.md) runs an
item's steps.

## Four tiers

Every item has a **`tier`**, which says who acts first ([the tiers note](../../concepts/tiers.md)). It is decided
from the item's kind and facts grove already reads, the first rule that holds: another host's item is `elsewhere`;
a step someone else owns (`Waiting on PR`), `git.*` and `pin.behind` are `housekeeping`; `release.unreleased` and
`forge.ci` are `agents`; a `forge.pr` is `agents` or `needs_you` by whose next step it is (below); every other
kind is `needs_you`.

- **`needs_you`**: what a person decides: plans to sign and land, stopped runs to grant and runs to review, pull
  requests whose next step is yours, this host's steps and reports, `pot doctor` marks here. Listed in full,
  grouped (`release`, `runs`, `hosts`, then `forge`), newest first within a group.
- **`agents`**: what an agent acts on first; your part, if any, comes later as a needs-you item: releases to
  prepare (`release.unreleased`: Prepare release, Write plan, Commit plan; Sign plan is yours), red CI on a default
  branch (`forge.ci`), and an agent's pull request that is a draft, waits on CI or has red CI, does not merge
  cleanly, is a release branch that needs a rebase, or that an agent may merge (`merge.merger` is `agent`), and an
  upgrade bot's pull request (tuteur's with the repository's behind, tagged pattern and tuteur pins folded under
  it; another bot's, from [`[inbox] upgrade_branches`](../config.md#upgrade-bots), with none). Listed as **one line per repository**
  (`notebook-app  1 red CI · 1 pull request`, `site  1 upgrade · 2 pins behind`).
- **`elsewhere`**: items whose steps run on another host (its `host.step`, `host.report`, `pot.doctor` and
  `runner.stopped`). Listed as **one line per host** (`mac  1 switch · 1 report · 1 doctor`); on that host the
  same items are its own and listed in full.
- **`housekeeping`**: chores that can wait: `git.behind`, `git.dirty`, `git.unpushed`, `pin.behind`,
  `git.worktrees`, and items waiting on someone else. Listed as **one line per repository** that counts them
  (`beta  1 unpushed · 1 dirty`).

A `forge.pr` is `needs_you` when it requests your review. An upgrade bot's (its head is tuteur's upgrade branch,
`patterns/upgrade`, or one in `[inbox] upgrade_branches`, whoever opened it; `pull.upgrade` in its facts) is `agents` otherwise, even with green CI and a
merge that is yours: an agent checks it first. Otherwise it is `needs_you` when it is yours (its head is not
`agent/*`), when it is a release branch (`agent/release-X.Y.Z`) that is a fast-forward of its base (it lands
through its plan, which you sign), when its merge is yours (`merge.merger` is `you`: an approval, an authority path, or a protection
grove could not read), and when grove has no merge facts for it (no CI, so no merge-readiness). It is `agents`
otherwise, in this order: a draft, CI `pending` or `failure`, `merge.blocked_by` has `not mergeable`, a release
branch whose `land.fast_forward` is `false`, `merge.merger` is `agent`.

**Pins fold under an upgrade.** While a repository has an open upgrade pull request from tuteur's branch (another
bot's folds none), its `pin.behind` items for
patterns and for tuteur's own pin that are `behind` and pinned at a tag fold under it: those are the pins `tuteur
upgrade` moves to a newer release. A pin at a bare commit (no tag) or off release stays housekeeping: the upgrade
leaves it alone. A flake input's pin (`flake input NAME`) does not fold: the inputs tuteur moves besides its own
follow a branch, to its newest signed commit, not to a release. grove does not read which pins the branch moves:
a pin the upgrade held back (a breaking version) folds too. The pull request gains a `pins` fact (`[{ id, title }]`) and a sentence
that says how many pins behind are folded under it; each pin keeps its id and carries `folded_into`, the pull
request's id, and is not listed or counted in housekeeping. When the pull request closes, the pins are
housekeeping again.

`--tier TIER` lists one tier in full, grouped by its lines, instead (`needs_you`, `agents`, `elsewhere`,
`housekeeping`); `--housekeeping` is `--tier housekeeping`.

**Old worktrees fold.** A worktree (not a repository's main checkout) is *old* when its work landed: its `HEAD` is
merged into the repository's default branch (the primary remote's `HEAD`, else its `main` or `master`, as of the
last fetch), behind it, and not on its first-parent history, as a branch merged by a merge commit is. Unmerged work
never folds. Nor does a worktree with no commits of its own, made from the default branch (`wt new` makes them from
`origin/main`) and left behind when it moved on: it sits on that history, and an agent may still be reading there.
A branch merged by fast-forward sits there too, so it is not old either, and a squash or rebase merge leaves `HEAD`
no ancestor of the default branch: those worktrees keep their own items, unfolded. A clean old worktree with no
item of its own is listed too, and an old worktree's branch with no upstream is not also unpushed: its commits are
on the default branch, so there is nothing to push. A repository's old worktrees become one
`git.worktrees` item, whose steps are `git -C MAIN worktree remove PATH`, one per worktree, as text: grove never
removes a checkout (a dirty one says so: git refuses to remove it until you look). git refuses a worktree with
submodules too, and `--force` deletes the worktree's admin dir (`.git/worktrees/NAME`) with every submodule git dir
under it: every branch, tag, note, stash, other ref and reflog in them, even of a submodule the index no longer
names. So grove checks, with reads only, every git dir it finds under that admin dir's `modules/` (at any depth,
by walking the directories): it must have no worktrees of its own, a readable (or unborn) `HEAD`, and no commit
that a ref or reflog reaches and no remote-tracking branch does (`rev-list --all --reflog --not --remotes`; a local
tag does not count as published). Each checked-out submodule, recursively, must be **clean** (no staged, modified
or untracked file; ignored files do not count, since any removal deletes them, an ignored nested clone included).
When at least one such git dir exists, every check passes and the worktree is clean, the step is `git -C MAIN
worktree remove --force PATH (2 submodules: each clean, every commit on a remote)`; when there is none (no
submodule ever initialized), it is the plain step, which git accepts. Otherwise it is the plain step with the first
reason: `(submodule patterns/kit has local changes: look first)`, `(submodule patterns/kit HEAD 1a2b3c4 is on no
remote: push it or look first)`, `(submodule patterns/kit has commit 1a2b3c4 on no remote (a branch, tag, other ref
or reflog): push it or look first)`, `(submodule patterns/kit has a stash: look first)`, `(submodule patterns/kit
has worktrees of its own: look first)`, `(submodule … HEAD cannot be read: look first)`, `(submodule … cannot be
read: look first)` or `(modules/partial is not a git dir grove can read: look first)` for anything under a
`modules/` tree that is no git dir, such as a failed clone, with `; the worktree is dirty too` when it has changes of its own. Their own items keep their ids,
so `grove show` and `grove do` still find them; in JSON they carry `folded_into`, the cleanup item's id, and they
are not counted on their own.

`--json` lists every item of every tier, each with its `tier` (`--tier TIER --json`: that tier's alone), and adds
the folded tiers' lines: `housekeeping` and `agents`, one entry per repository (`repo`, `name`, `summary`, `counts`
by kind, `items`), and `elsewhere`, one per host (`host` instead of `repo`); and `summary.needs_you`,
`summary.agents`, `summary.elsewhere` and `summary.housekeeping`.

Exit codes: **10** when an item that needs you is visible (a person has to decide; hidden items do not count),
**11** when none is and an item for agents is (no person has to decide, and an agent has work), **3** when a source
could not be read (it wins over 10 and 11: the list may be missing items), 0 otherwise: housekeeping or elsewhere
alone is 0. `--tier` does not change the exit: it is a view of the same inbox.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`, where
the `pot` stub prints the fixture's runs and `tuteur` prints its pins. Short handles of items whose id holds a
path change with the fixture's temporary directory, so they show as `[..]` here.

```console
$ grove inbox
? 10
release
  a16105  Sign plan   plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01        sign
    next: cd ~/records/landing/2026-11 && ssh-keygen -Y sign -f ~/keys/person.pub -n landing-plan 2026-11-30-tool-0.3.0.md
    next: cd ~/records/landing/2026-11 && asst land --plan 2026-11-30-tool-0.3.0.md --dry-run --sign-tags --json
  74675d  Land plan   plan 2026-11-29-site-1.0.1: stopped, 1 of 2 entries landed      merge
    next: cd ~/records/landing/2026-11 && asst land --plan 2026-11-29-site-1.0.1.md --sign-tags
  cdec8b  Land plan   plan 2026-11-01-alpha: expired 2026-11-02, not landed           manual
    next: ask the lead for a new plan from the remaining entries
    not here: a step is for a person to do

runs
  40c7fd  Review run  beta: pot run a1b2 in review, 2 commits (1 unsigned)            read
    next: cd ~/src/beta && pot review a1b2 --fetch
  541a0c  Grant       alpha: pot run e5f6 stopped for a grant                         sign
    next: cd ~/src/alpha && pot grant agent

hosts
  [..]  Switch      testhost: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'home-manager switch --flake ~/.workstation'

for agents (grove inbox --tier agents lists them)
  kit  1 release

elsewhere (grove inbox --tier elsewhere lists them)
  mac      1 switch · 1 report · 1 doctor
  old-mac  1 report

housekeeping (grove inbox --tier housekeeping lists it)
  app      1 pin behind
  beta     1 unpushed · 1 dirty
  epsilon  1 unpushed
  gamma    1 unpushed · 1 behind

6 need you: 3 release, 2 runs, 1 hosts; 1 cannot run here · for agents: 1 in 1 repository · elsewhere: 4 on 2 hosts · housekeeping: 6 in 4 repositories

```

`--tier housekeeping` (or `--housekeeping`) lists the housekeeping tier in full, by repository:

```console
$ grove inbox --housekeeping
? 10
app  1 pin behind
  [..]  Upgrade pin   app: pattern kit v1.0.0, latest v1.1.0                          local
    next: tuteur upgrade -C ~/src/app kit@v1.1.0

beta  1 unpushed · 1 dirty
  [..]  Push          beta: main 2 ahead of origin/main                               push
    next: git -C ~/src/beta push
  [..]  See changes   beta: 1 modified, 1 untracked                                   none

epsilon  1 unpushed
  [..]  Push          epsilon: main has no upstream                                   push
    next: git -C ~/src/epsilon push -u origin main

gamma  1 unpushed · 1 behind
  [..]  Fast-forward  gamma: main 1 behind origin/main                                local
    next: git -C ~/src/gamma merge --ff-only @{u}
    not here: gamma is production on testhost: observed only
  [..]  Push          gamma (~/src/worktrees/gamma/feature): feature has no upstream  push
    next: git -C ~/src/worktrees/gamma/feature push -u origin feature
    not here: gamma is production on testhost: observed only

6 housekeeping items in 4 repositories; 2 cannot run here

```

`--tier agents` lists what an agent acts on first: here kit's unreleased commit, whose Prepare release is the
lead's (its Sign plan, later, is yours). `--tier elsewhere` lists another host's items by host; they run there:

```console
$ grove inbox --tier agents
? 10
kit  1 release
  105d60  Prepare release  kit: 1 unreleased commit since v1.1.0  push
    next: cd ~/src/kit && pot dispatch release-prepare -- git.example.org/daniel/kit 1.1.1

1 item for agents in 1 repository

$ grove inbox --tier elsewhere
? 10
mac  1 switch · 1 report · 1 doctor
  88bf10  Fix     mac: pot doctor marks credential api.example               manual
    next: on mac: chmod 600 /Users/u/token
    not here: it runs on mac; grove shows it and never runs it here
  [..]  Switch  mac: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'sudo darwin-rebuild switch --flake ~/.workstation'
    not here: it runs on mac; grove shows it and never runs it here
  b96fbe  Report  mac: report from 2026-11-01, older than 2 days             manual
    next: on mac: grove here --report, signed and copied here (see the setup guide)
    not here: it runs on mac; grove shows it and never runs it here

old-mac  1 report
  92240f  Report  old-mac: report not verified                               manual
    next: on old-mac: grove here --report, signed and copied here (see the setup guide)
    not here: it runs on old-mac; grove shows it and never runs it here

4 items on 2 hosts

```

## One repository, or a group

`grove inbox ADDRESS` lists only the items about the repositories an [address](../../concepts/repositories.md#addresses)
names: a name, `owner/name`, a path, `.` or `@group`. Items about no repository (a host's report) are left out.

```console
$ grove inbox beta
? 10
runs
  40c7fd  Review run  beta: pot run a1b2 in review, 2 commits (1 unsigned)  read
    next: cd ~/src/beta && pot review a1b2 --fetch

housekeeping (grove inbox --tier housekeeping lists it)
  beta  1 unpushed · 1 dirty

1 needs you: 1 runs · housekeeping: 2 in 1 repository

$ grove inbox .workstation
? 10
hosts
  [..]  Switch  testhost: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'home-manager switch --flake ~/.workstation'

elsewhere (grove inbox --tier elsewhere lists them)
  mac  1 switch

1 needs you: 1 hosts · elsewhere: 1 on 1 host

$ grove inbox delta
nothing needs you

$ grove inbox zeta
? 1
grove: no repository named zeta
  try: grove ls

```

## The saved inbox

Every `grove inbox` reads every source in full, which takes seconds on a large estate, and then saves what it read
(every item, before an address or `--all` narrows it) in grove's state, `~/.local/state/grove/inbox.json`
(`$XDG_STATE_HOME/grove`; the file is `0600`, written atomically, and safe to delete). **`--cached`** prints that
instead of reading anything: no git, no pot, no tuteur, no forge. Items you snoozed, dismissed or unhid since are
shown as they are now, but nothing else changes: an item that ended since is still listed and a new one is not, until
the next full read. `observed_at` is the time of the saved read, and the JSON says `"cached": true`; the human list
ends with how old it is. With nothing saved (or a save from another host), `--cached` reads in full and saves, as
`grove inbox` does. The exit codes are the same, computed from what is printed. Inside a pot run (`POT_POLICY` set) the saved inbox is
neither printed nor replaced, since it holds forge facts: every `grove inbox` there reads in full.

**One full read at a time.** A full read holds `inbox.lock` in the same directory (an exclusive `flock`, which the
system lets go when the process ends, however it ends) while it reads and saves. Another `grove inbox` waits for it,
then reads in full itself; `--cached` with nothing saved waits for it, then prints what it saved. **`--no-wait`**
prints the saved inbox instead of waiting (as `--cached` does) when a full read is running (with nothing saved yet,
it waits and prints what that read saved), and reads in full when none is: the Rex picker's background read uses it,
so pressing the key again never stacks reads.

**`grove do` updates it.** After its steps, [`grove do`](do.md) reads again what they touched (that repository's git
facts, and its forge facts past the cache's time) and rewrites those repositories' items in the saved inbox: an
item that ended leaves, one that changed is replaced. It does not touch the save while a full read holds the lock;
that read saves when it is done.

**Acted items are marked.** An item with a step in the [action log](log.md) that ended after the item was read
shows `done N ago · confirming` under it (in JSON, `"acted": {"at", "action", "class"}`), until a fresh read ends
it or shows it as it is. Only a run whose steps all exited 0 and that changed something counts (a step above
`read`). A full read marks nothing: it reads every item afresh.

A stale list is only a view: [`grove do ID --rev REV`](do.md) derives the inbox again before it runs anything, and
refuses an item that has ended or whose rev changed. The [Rex picker](../../guides/rex.md) opens on `--cached` and
reads in full in the background.

```console
$ grove inbox beta --cached
? 10
runs
  40c7fd  Review run  beta: pot run a1b2 in review, 2 commits (1 unsigned)  read
    next: cd ~/src/beta && pot review a1b2 --fetch

housekeeping (grove inbox --tier housekeeping lists it)
  beta  1 unpushed · 1 dirty

1 needs you: 1 runs · housekeeping: 2 in 1 repository
saved [..] ago (grove inbox reads it again)

```

`--json` gives each item in full:

```console
$ grove inbox --json
? 10
{
  "schema": "grove/1",
  "command": "inbox",
  "host": "testhost",
  "observed_at": "[..]",
  "items": [
    {
      "id": "plan:2026-11-30-tool-0.3.0",
      "short": "a16105",
      "rev": "c5c672afe9ec",
      "kind": "plan.sign",
      "verb": "Sign plan",
      "group": "release",
      "tier": "needs_you",
      "title": "plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01",
      "sentence": "A landing plan is not signed yet. Read its entries, then sign it.",
      "repo": null,
      "at": "2026-11-30T09:00:00Z",
      "facts": {
        "created": {
          "value": "2026-11-30T09:00:00Z",
          "source": "landing plan",
          "observed_at": "[..]"
        },
        "entries": {
          "value": [
            "merge git.example.org/daniel/tool#3 main -> aaaaaaaaaaaa",
            "tag git.example.org/daniel/tool v9.9.9 at aaaaaaaaaaaa"
          ],
          "source": "landing plan",
          "observed_at": "[..]"
        },
        "expires": {
          "value": "2099-01-01T00:00:00Z",
          "source": "landing plan",
          "observed_at": "[..]"
        },
        "path": {
          "value": "[HOME]/records/landing/2026-11/2026-11-30-tool-0.3.0.md",
          "source": "landing plan",
          "observed_at": "[..]"
        },
        "settled": {
          "value": [
            {
              "entry": "merge git.example.org/daniel/tool#3 main -> aaaaaaaaaaaa",
              "state": "unknown"
            },
            {
              "entry": "tag git.example.org/daniel/tool v9.9.9 at aaaaaaaaaaaa",
              "state": "open"
            }
          ],
          "source": "git and forge facts",
          "observed_at": "[..]"
        },
        "sha256": {
          "value": {
            "matches_head": true,
            "sha256": "1267b33689860d6a572b9a29f6147db3c0890dde56f30941a360f5a142b3061c"
          },
          "source": "landing plan",
          "observed_at": "[..]"
        },
        "signature": {
          "value": "none",
          "source": "landing plan",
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
            "ssh-keygen",
            "-Y",
            "sign",
            "-f",
            "[HOME]/keys/person.pub",
            "-n",
            "landing-plan",
            "2026-11-30-tool-0.3.0.md"
          ],
          "cwd": "[HOME]/records/landing/2026-11",
          "class": "sign"
        },
        {
          "argv": [
...
  "summary": {
    "items": 17,
    "runs_here": 9,
    "elsewhere": 4,
    "needs_you": 6,
    "agents": 1,
    "housekeeping": 6
  },
  "housekeeping": [
    {
      "repo": "testhost:[HOME]/src/app",
      "name": "app",
      "summary": "1 pin behind",
      "counts": {
        "pin.behind": 1
      },
      "items": [
        "pin:testhost:[HOME]/src/app:pattern kit"
      ]
...
  ],
  "agents": [
    {
      "repo": "git.example.org/daniel/kit",
      "name": "kit",
      "summary": "1 release",
      "counts": {
        "release.unreleased": 1
      },
      "items": [
        "release:git.example.org/daniel/kit"
      ]
    }
  ],
  "elsewhere": [
    {
      "host": "mac",
      "name": "mac",
      "summary": "1 switch · 1 report · 1 doctor",
      "counts": {
        "host.report": 1,
        "host.step": 1,
        "pot.doctor": 1
      },
      "items": [
        "doctor:mac:bindings/credential/api.example",
        "host:mac:switch:.workstation",
        "report:mac"
      ]
    },
    {
      "host": "old-mac",
      "name": "old-mac",
      "summary": "1 report",
      "counts": {
        "host.report": 1
      },
      "items": [
        "report:old-mac"
      ]
    }
  ],
  "sources": {
    "git": {
      "state": "ok"
    },
    "tuteur": {
      "state": "ok"
    },
    "pot": {
      "state": "ok"
    },
    "hosts": {
      "state": "ok"
    },
    "doctor": {
      "state": "ok"
    },
    "landing": {
      "state": "ok"
    },
    "forge": {
      "state": "absent",
      "detail": "no [forges] in grove.toml"
    },
    "runner": {
      "state": "absent",
      "detail": "no runners on testhost in grove.toml"
    },
    "asks": {
      "state": "ok"
    },
    "facts": {
      "state": "ok"
    }
  }
}

```
