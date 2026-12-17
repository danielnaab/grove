---
status: working
sources:
  - "grove v0.11 brief (2026-12-09, the lead of the inbox cleanup): Daniel's steps should reach him as grove items, run by the lead with `grove do ID` in a Rex pane and confirmed by Daniel with `y`; gaps 1-3"
  - "potting-shed: task grove-inbox-cleanup (notebook/tasks/2026-12/grove-inbox-cleanup.md): five green tuteur v0.6.1 PRs left for Daniel after an agent's `fj pr merge` was denied, 2026-12-09"
  - "potting-shed: docs/boundaries.md, Standing approvals (2026-11-27, 2026-11-30, 2026-12-05): what agents may merge, and what stays Daniel's"
  - "homelab: scripts/forgejo-config.sh at eec3aef (APPROVAL_GATED_REPOS, AGENT_LAND_REPOS, the merge whitelist); nixos/modules/pot-runner.nix; nixos/modules/forgejo-job-log.nix (the least-privilege sudo pattern); nixos/modules/common.nix (wheelNeedsPassword = false)"
  - "potting-shed: notebook/records/sessions/2026-11/2026-11-30-meeting-agents-cutover/next-session.md, Runner grants (the manual procedure)"
  - "flexion-assistant: .forgejo/meeting-kit/agents.sh at 38255b1 (meeting-kit's job: pot dispatch --recipe, then land)"
  - "pot at 8a335af: contracts/runs-2.md (stop, grantedSince), contracts/grants-1.md, docs/reference/pot.md (pot grant, pot runs)"
  - "potting-shed: task grove-ux-pass, Decisions 2026-12-02 (agent requests dropped; no lander, Land is plain git); grove#16, the dropped requests note (branch agent/requests-note, 057db8b)"
  - "gh 2.103.2 (`gh pr merge --help`: --merge, --match-head-commit) and fj v0.7.0 (`fj pr merge --help`: --method, no head guard; `fj -H HOST pr status OWNER/NAME#N` checked read-only, 2026-12-09)"
  - "grove 0.10.1 source: src/inbox/forge.rs, src/inbox/land.rs, src/inbox/runs.rs, src/forge/{forgejo,github,api}.rs"
  - "The independent review of grove #51, 2026-12-10 (findings B1, M1-M4, L1-L7): agent text escaped at every display point, size limits, times checked on read; L1, L4, L6, L7 kept as notes (§3.2)"
  - "Daniel, 2026-12-10, on grove #51 (the asks build): grove refuses untrusted ask files (an ask file or the asks directory not owned by the running user, or group- or world-writable), and re-applies the add-time checks on every read (§3.2)"
---

# Daniel's steps through grove: Merge, runner grants and asks (v0.11 design)

Daniel works through a lead Claude session. Every step reserved for him should reach him as a grove item: the lead
runs `grove do ID` in a Rex pane, and Daniel confirms there with `y` on a real tty. On 2026-12-09 the lead pasted
shell blocks instead, for three kinds of step grove could not offer:

1. **Merging a green pull request** that is his to merge. `forge.pr` opens the page, or Lands a fast-forward; it
   never merges through the forge. Five green tuteur v0.6.1 PRs waited for him that day.
2. **A grant for the `pot-runner` user.** flexion-assistant's meeting agents stopped every 15 minutes after a kit
   pin move ("changed source since its grant"). grove could not see it, since `/var/lib/pot-runner` is `0700`, and
   the fix was a manual procedure with a bundle in `/tmp`, `sudo -u pot-runner -i` and the runner's pot by store
   path.
3. **A step no built-in source produces**, such as attaching a release asset, deploying a host or a one-off grant.

This note is the design for all three, to build test-first. Its open choices are at the end, one line each, under
Decisions for Daniel. Nothing here is implemented.

What does not change: reads never change a repository, and only `grove do` acts. grove's forge client sends `GET`
and nothing else. Forge writes stay `next` commands of `gh` and `fj`, run with their own credentials. Every class
from `push` up needs a fresh `y` on a tty. Inside a pot run grove acts on nothing. grove stores no secret.

## 1. Merge on `forge.pr`

### 1.1 Whose merge it is

The boundaries (potting-shed `docs/boundaries.md`) let agents merge any green pull request in Daniel's Forgejo and
GitHub repositories, with three exceptions: homelab and the other repositories on homelab's `APPROVAL_GATED_REPOS`
(`homelab notebook-app graft-ci workspace-bootstrap`), pull requests that touch authority paths, and whatever the
forge itself refuses the agent. On Forgejo, `scripts/forgejo-config.sh` enforces this as branch protection: approval-gated repositories
require one approval, and elsewhere a merge whitelist names `daniel`, plus `gardener` only on `AGENT_LAND_REPOS`.

grove derives a new fact, **`merger`**: `you` or `agent`, with the reasons. It is `you` when any of these holds:

| # | rule | read from |
|---|---|---|
| 1 | the head branch is not `agent/*`: a person's pull request, Daniel's own or one requesting his review (an upgrade bot's, on `patterns/upgrade`, too: [tiers note](tiers.md) §2.4) | the `pull` fact |
| 2 | the base branch's protection requires approvals (the approval-gated repositories) | Forgejo: `GET /repos/{o}/{r}/branch_protections`, the rule whose `rule_name` is the base, `required_approvals > 0` |
| 3 | the protection has a merge whitelist that does not name the pull request's author (gardener outside `AGENT_LAND_REPOS`; hermes) | the same rule: `enable_merge_whitelist`, `merge_whitelist_usernames` |
| 4 | the head touches an authority path, or which paths it touches is unknown | the `land` fact (§14 of the inbox note), read with git at the head |
| 5 | the protection could not be read | `merger: you`, reason `protection unknown` |

Otherwise it is `agent`: the lead or the agent that opened the pull request may merge it.

- **No copy of the repository lists in grove.toml.** The forge's protection is what the lists produce, so reading it
  keeps one source and follows any change to the script. GitHub repositories have no such gate in Daniel's setup
  (tuteur, pot, grove, notebook-kit, meeting-kit), so on GitHub only rules 1 and 4 apply.
- **The protection read** is one `GET` per repository with a merge candidate (see 1.2), cached for a day, like the
  default branch. Forgejo serves branch protection to repository admins. Daniel owns these repositories, and
  `read:repository` covers a `GET`. The first live read checks this. Until it is confirmed, rule 5 keeps the
  result safe: an unreadable protection makes the merge Daniel's.
- **Authority paths** gain `grants.json` and `allowed_signers` (any directory) beside today's `AGENTS.md`,
  `CLAUDE.md`, `.claude/`, `.pi/`, `.github/` and `.forgejo/`, because the boundaries name "grants, signers" too
  (`land::authority`).

### 1.2 When the merge is ready

A pull request is **merge-ready** when every one of these holds, each shown in the item's new `merge` fact:

- it is open and not a draft, and grove knows its head SHA;
- CI at the head is `success`. A repository with no CI shows `none`, which is not green: such a merge is offered in
  the menu only (1.4);
- the forge says it merges cleanly. On Forgejo this is the pull request's `mergeable`, which the list call already
  returns. On GitHub it is `mergeable: true` with `mergeable_state` `clean` or `has_hooks`, from `GET
  /repos/{o}/{r}/pulls/{n}`, read only for candidates (below) with its ETag. GitHub computes it lazily, so a
  `null` is unknown and is read again next refresh;
- the required approvals exist at the head. Forgejo: `GET /repos/{o}/{r}/pulls/{n}/reviews`, counting `APPROVED`
  reviews that are `official`, neither `stale` nor `dismissed`, and whose `commit_id` is the head. This is read only
  when rule 2 applies;
- the repository allows merge commits. Forgejo: `allow_merge_commits`; GitHub: `allow_merge_commit`, both from
  `GET /repos/{o}/{r}` (already read for the default branch, cached a day). An absent field is unknown and counts
  as allowed, since the forge refuses a disallowed style and nothing changes.

A **candidate** is an open pull request that is Daniel's, an agent's or requests his review (today's `forge.pr`
filter), is not a draft, and has CI `success` at its head. Only candidates cost the extra reads: on platform-vm
that is a handful of pull requests, well inside the measured budget (forge note §8).

### 1.3 The steps, per forge

The merge style is always a **merge commit**. Since 2026-12-05 edge moves have taken the pull request's signed head
behind a merge commit (boundaries), and squash or rebase would rewrite the commits that pins and signatures name.
A repository that allows no merge commits offers no Merge. Its sentence says "this repository allows no merge
commits: merge in the browser". Branches are never deleted by the merge (no `-d`): removing a branch is the
owning agent's cleanup.

**GitHub**: one step, class `merge`, run in the home directory so that gh never touches a checkout:

```text
gh pr merge 12 --repo github.com/danielnaab/grove --merge --match-head-commit 6847c9b35aff…(40 hex)
```

`--match-head-commit` makes GitHub refuse the merge when the head moved after Daniel saw it. `--repo` takes the
canonical identity as it is (`HOST/OWNER/NAME`).

**Forgejo**: `fj pr merge` has no head guard (fj v0.7.0), so grove brackets it with two read checks of its own:

```text
1  grove forge ~/src/notes --pr 41 --expect-head 6847c9b35aff…        read
2  fj -H git.example.org pr merge daniel/notes#41 --method merge        merge
3  grove forge ~/src/notes --pr 41 --expect-merged 6847c9b35aff…      read
```

- `-H` is the host of the forge's `url`, the one fj logs in to. `OWNER/NAME#N` addresses the pull request without
  a checkout. This was checked with `fj -H … pr status daniel/potting-shed#45` from `/tmp`. The step's cwd is the
  home directory.
- **`grove forge ADDRESS --pr N --expect-head SHA`** is a new read: a narrowed refresh of that one pull request past
  the cache (inbox note §18). It exits 0 when the pull request is open, its head is SHA, CI at SHA is `success`
  and it is mergeable. Otherwise it prints what differs (`grove: daniel/notes#41 moved: its head is 1a2b3c4, not
  6847c9b`) and exits 10, because a person has to look. It exits 1 when the forge cannot be read.
- **`--expect-merged SHA`** exits 0 when the pull request is merged and its merge commit's parents include SHA
  (Forgejo: `merged`, `merge_commit_sha`, then `GET /repos/{o}/{r}/git/commits/{sha}` for the parents). If another
  head was merged, it says so loudly and exits 10; so does a pull request that is not merged. It exits 1 when the
  forge cannot be read, as `--expect-head` does. A pre-check cannot close the gap of a few seconds between steps
  1 and 2. Step 3 makes sure that gap is never silent. Inside `grove do` either check is a step like any other: a
  check that exits 10 stops the steps, and `grove do` exits 1 with that step and its exit 10 in its report, since a
  step's own exit is never passed through (inbox note §4). (Settled in grove#53's review, 2026-12-10.)
- When fj gains a head guard (Forgejo's merge API already takes `head_commit_id`), the steps shrink to that one
  command. That is an upstream patch to forgejo-cli, not grove's work.

Both forms come from the producer (`src/inbox/merge.rs`, beside `land.rs`), as argv. Nothing is parsed from a
string.

**`grove do` re-derives past the cache.** If that read fails (the forge, or its credential), the merge runs nothing
(exit 10, with the reason): the cache's facts are never shown as current (grove#53's review, 2026-12-10). For an
item with a `merge` step, step 1 of `grove do` (inbox note §4)
re-reads that repository's forge facts past the cache, as read-your-writes does, before it shows anything. A head,
CI state or `mergeable` that changed since `--rev` runs nothing (exit 10). The dialog shows a new **`merges`**
block, as `signs` does for a signing step: repository, `#N`, base, head SHA, style `merge commit`, CI, mergeable,
approvals, and `merger` with its reasons.

### 1.4 `next` or `--alt merge`

`forge.pr`'s verb, `next` and alternatives become:

| case | Enter (`next`) | `.` menu (`--alt`) |
|---|---|---|
| `agent/release-X.Y.Z`, as today | Land and tag (or Land, or Open PR) | unchanged, plus `merge` when merge-ready |
| `merger: you`, merge-ready, no authority path touched | **Merge** (class `merge`) | `open`; `land` when Land is offered |
| `merger: you` because of an authority path (rule 4) | Open PR (read) | `merge` when merge-ready: a deliberate choice after reading |
| `merger: you`, approvals missing (rule 2) | Open PR. Sentence: "needs your approval in the browser first (requires 1)" | `land` when offered (Daniel's own pull request in a gated repository, which he cannot approve himself) |
| `merger: agent` | as today: Land when ready, else Open PR. Sentence: "an agent may merge this" | `merge` when merge-ready |

- **Merge rather than Land as Enter** for Daniel's merges, because Land works only from a checkout on this host and
  only when the head is a fast-forward of the base. With several agent pull requests landing in a wave, most are
  not. The forge also records who merged, and a merge commit is how these repositories already merge. Land stays
  in the menu. This revisits "Land is plain git" (2026-12-02) for this case only; see Decisions.
- **The tier does not change.** `forge.pr` stays "needs you" whoever may merge. Whether an agent-mergeable pull
  request belongs in housekeeping is the tier work deferred until after the cleanup (task grove-inbox-cleanup).
- **Several at once.** `m` marks pull requests, and Enter on the marked ones runs Merges and Lands after one `y`
  that lists every one of them. Each pull request is re-derived just before its steps, and a pull request that
  changed is skipped and reported. `grove do A B --alt merge` is the CLI's form. Inbox note §14's "only Lands go
  together" becomes "only Lands and Merges go together".
- **Verb**: `Merge`, short form `Merge` (the column takes six characters, inbox note §16).

### 1.5 How the item ends

A merged pull request leaves the forge's open list, so the producer stops emitting it and the item has ended.
`ends_when` stays "the pull request is closed or merged". After the step, read-your-writes (inbox note §18)
re-reads the repository past the cache, so the item leaves at once, and the `acted` mark covers the moment before.
A failed merge (a moved head refused by `--match-head-commit`, Forgejo's 409, a conflict) exits non-zero. The item
stays, and the next read shows the new head as a new `rev`.

### 1.6 Facts and `grove/1`

- `pull` gains `mergeable` (bool or null); the cache entry gains it too (an added field).
- A new `merge` fact: `{ merger, why: [rule words], ready, blocked_by: [words], mergeable, ci, approvals: {
  required, have } | null, style: "merge", allowed: bool | null, protection: { source, observed_at } }`.
- `rev` adds `mergeable`, `merger` and `approvals.have`. The id is unchanged (`pr:FORGE_HOST/OWNER/NAME#N`).
- The item gains `merges` (above) when a step merges.

## 2. pot-runner grants

### 2.1 What pot already gives

- A stopped run is in the runner's own `pot runs --json` (runs/2) as `state: stopped` with `stop: { reason, kits:
  [{ id, status, digest, source }], fix, grantedSince }` and `workspace: [{ id, path, name }]`. `grantedSince`
  turns `true` once every wanted kit has a grant of that digest and source on the machine, so pot already
  computes when the stop is over.
- That state lives in `~pot-runner/.local/state/pot`, and the grants in `~pot-runner/.config/pot/grants.json`,
  under `/var/lib/pot-runner` (`0700`). Only `pot-runner` (or root) can read either.
- `pot grant` is for people. It reads its answers from `/dev/tty`, and refuses with no terminal, inside a run, and
  under an agent marker (`CLAUDECODE`). With no kit named, it prompts for every kit that a stopped run in an
  existing workspace waits for, and for each stale kit of the workspace it runs in. It shows `source: tree A -> tree
  B` and asks each powerful item alone.
- The runner's job checkout is gone after the job, so the grant needs a checkout of its own whose origin URL
  normalizes to the same repo-kit identity as the job's (`repo:…/daniel/flexion-assistant`). In the manual
  procedure that was `~/fa-grant`, fed from a bundle.

### 2.2 How grove learns of the stop

| option | how | for | against |
|---|---|---|---|
| **A. a published status** | a root service runs pot as `pot-runner` on a timer and writes a filtered JSON, world-readable, to `/var/lib/pot-runner-status/status.json` | a file read: no privilege, works in every refresh, the TUI's 10 s loop included; root-owned, so a job cannot forge it | up to one timer period stale (5 min, against a 15-minute schedule) |
| B. `sudo -n pot-runner-grant status --json` (NOPASSWD) | grove runs sudo as a source | always fresh | grove would run sudo in its reads, every refresh, in the auth log; a credential-like privilege in a read path that grove's rules keep free of them |
| C. declarative runner grants | the runner's grants file comes from homelab, made by `pot grant` against an export as machine `runner` | reviewed in git | every kit pin move becomes a homelab merge and deploy (class `host`), slower than the stop it fixes |
| D. open the state | group-readable `/var/lib/pot-runner` | nothing to build | exposes the runner's state and secrets' neighbours; pot hides its state from everything on purpose |

**Recommendation: A for status, and a narrow helper for the grant.** grove reads a file. The one privileged step is
Daniel's, on `y`.

### 2.3 The homelab side (a homelab PR, Daniel's to merge)

`nixos/modules/pot-runner.nix` gains a helper in two halves, following `forgejo-job-log.nix`'s pattern (a wrapper
as daniel, an inner command run by `sudo -n -u USER`):

**`pot-runner-grant`**, the wrapper, is on `PATH` and runs as daniel:

```text
pot-runner-grant grant NAME --from CHECKOUT --commit SHA
pot-runner-grant status [--json]
```

- `grant` refuses under an agent marker (`CLAUDECODE` and pot's other markers, checked here because sudo's
  `env_reset` would hide them from pot) and without a tty on stdin and stderr. It then streams `git -C CHECKOUT
  bundle create - HEAD` into `sudo -n -u pot-runner INNER grant NAME SHA`. The bundle passes through a pipe, never
  a world-readable file in `/tmp` as before. When the inner command succeeds, the wrapper runs `sudo -n systemctl
  start pot-runner-status.service`, so the status flips at once.
- `status` runs `sudo -n -u pot-runner INNER status`, for a person to look.

**INNER** runs as pot-runner, with the runner's pot baked in by Nix (no store-path hunting through `systemctl
show`):

- `grant NAME SHA`: NAME must be a key of `homelab.potRunner.grantRepos` (default `{ flexion-assistant = { url =
  "http://192.168.1.51:9001/daniel/flexion-assistant"; }; }`, the URL the job checks out from). SHA must be 40 hex
  characters. It writes stdin to a `0600` temporary file in its home and runs `git bundle verify`. Then it
  initializes or reuses `~/grants/NAME` with `origin` set to the configured URL, so the repo kit's identity is the
  job's, and fetches the bundle's `HEAD` into `refs/grant/head`. It requires `SHA^{commit}` to be present, then
  `checkout --detach SHA`, `submodule update --init`, removes the bundle, and runs `exec POT grant` with `HOME` set.
  pot prompts on `/dev/tty`, so Daniel answers pot's own `[y/N]` for what is granted.
- `status --json` prints **`pot-runner-status/1`** (below), filtered from `pot runs --json`.

**sudoers** (`security.sudo.extraRules`, NOPASSWD like forgejo-job-log: wheel is already NOPASSWD on these hosts,
so a password would add no gate):

- daniel as `pot-runner`: `INNER grant *` and `INNER status *`;
- daniel as root: `systemctl start pot-runner-status.service`.

The gates are the ones Daniel sees: grove's `y`, which shows NAME, the checkout and SHA, and pot's own prompt,
which shows the requests. The agent-marker check in the wrapper keeps an agent from calling the helper around
grove by mistake. It is a guard, not a boundary: while wheel is NOPASSWD, an agent running as daniel could call
sudo directly. pot's `/dev/tty` prompt is what still needs a person.

**The status service.** `pot-runner-status.service` (oneshot, `User=root`) runs `runuser -u pot-runner -- INNER
status --json`. It writes the result to a temporary file and renames it to `/var/lib/pot-runner-status/status.json`
(`StateDirectory=pot-runner-status`, mode `0755`; the file `0644`, owned by root, so no job can write it).
`pot-runner-status.timer`: `OnBootSec=2min`, `OnUnitActiveSec=5min`.

**`pot-runner-status/1`** is homelab's contract. Its schema and golden fixtures live in homelab and are copied into
grove's `tests/contracts/`. It holds no command line, no environment and no path beyond the grant checkout's name:

```json
{
  "schema": "pot-runner-status/1",
  "runner": "pot-runner",
  "host": "platform-vm",
  "observed_at": "2026-12-09T15:05:00Z",
  "pot": "0.11.1",
  "repos": [
    {
      "name": "flexion-assistant",
      "url": "http://192.168.1.51:9001/daniel/flexion-assistant",
      "newest": { "run": "8b3f", "state": "stopped", "started": "2026-12-09T14:45:02" },
      "stop": {
        "run": "8b3f", "reason": "grant", "granted_since": false, "fix": "pot grant flexion-assistant",
        "kits": [ { "id": "repo:192.168.1.51:9001/daniel/flexion-assistant", "status": "changed source",
                    "digest": "sha256-…", "source": { "tree": "4b1e…" } } ]
      }
    }
  ]
}
```

There is one entry per `grantRepos` name, matched by the workspace's identity. `stop` is the newest run's stop, or
`null` when the newest run is not stopped.

### 2.4 The grove item: `runner.stopped`

| | |
|---|---|
| kind | `runner.stopped`, group `runs`, tier needs you, verb `Grant` |
| id | `runner:HOST:RUNNER:REPO_ID`, with the repository's canonical identity, e.g. `runner:platform-vm:pot-runner:git.crushingpennies.com/daniel/flexion-assistant` |
| emitted when | an entry's `stop.reason` is `grant` and `granted_since` is false |
| rev | the wanted kits' digests and sources, as `run.stopped`. Not the commit: the production mirror's `main` moves with every synthesis, and the item must not reappear each time |
| facts | `runner` (name, status file, `observed_at`), `run`, `started`, `wanted`, `fix`, `granted_since`, `checkout` (the local checkout grove found for the URL) and `commit` (its `HEAD`, read at derive time) |
| next | `pot-runner-grant grant flexion-assistant --from /home/daniel/src/flexion-assistant --commit SHA`, cwd `~`, class **`sign`** (it grants in Daniel's name, inbox Decision 1) |
| alternatives | `status`: `pot-runner-grant status` (read) |
| where | the status's `host`. On another host the item is shown and never run |
| ends when | the status's newest run of that repository is not stopped for a grant, or its stop is `granted_since` (the next scheduled job starts it; nothing to restart) |

- **Which commit.** The grant is for what the next job runs: the local checkout's `HEAD` for that repository. On
  platform-vm that is the production mirror a timer fast-forwards. `grove do` re-derives just before it shows the
  step, so the SHA in the dialog is current, and INNER checks out exactly that SHA from the bundle. Creating a
  bundle only reads the checkout, so the production rule ("never runs a step that changes it") is kept, and the
  producer does not set `blocked`.
- **Finding the checkout.** The status's `url` goes through the canonical-identity rule (forge note §5): its host
  `192.168.1.51` must be one of the Forgejo forge's `hosts` in grove.toml. Without a checkout of the repository on
  this host the step is manual text: "clone or pull REPO here first".
- **Config**: `[hosts.platform-vm.runners.pot-runner] status = "/var/lib/pot-runner-status/status.json"` in
  grove.toml. grove builds the argv itself from the item's values: NAME must match `[a-z0-9][a-z0-9-]*`, the SHA is
  grove's own read, and the path is grove's checkout. The status file is data, never a command.
- **A stale or unreadable status** (missing, unparsable, or `observed_at` older than one hour) is the source
  `runner` in `sources`, unknown with a reason. As with any local source, that is exit 3 and no items from it.
- **Read your writes**: the wrapper restarts the status service on success, so the refresh after the step
  usually finds the stop gone. Until then the `acted` mark shows "done N ago · confirming".

## 3. Asks: a queue agents write to

### 3.1 Why this is not grove#16

The agent-requests note (grove#16) was dropped on 2026-12-02 as too heavy: agents committing request files to a
records repository for grove to read, with step kinds, provenance checks and a records layout. Built-in items now
cover most of what it carried: grants (`run.stopped`, `runner.stopped`), switches (`host.step`), credentials
(`forge.credential`), merges (§1). What is left is a small residue of one-off steps, so asks are deliberately
smaller:

- **No commits and no records repository.** An ask is a file in grove's own state, written by grove itself:
  `grove ask add`. Writing grove's state is what `snooze` already does; it changes no repository.
- **No step kinds.** An ask carries argv steps, as every item's `next` does. Typed kinds were grove#16's main
  weight.
- **Short-lived.** Every ask expires within 7 days.

### 3.2 Where asks live, and their shape

`$XDG_STATE_HOME/grove/asks/ID.json`, one file per ask, written under `asks.lock` with an atomic rename (as
`hidden.json`). Closed asks move to `asks/closed/` and are pruned after 14 days.

```text
grove ask add [FILE | -] [--json]     validate, then write; prints the item's id and short
grove ask list [--all] [--json]       open asks (--all: closed ones too, with how each ended)
grove ask status ID [--json]          open | ran (exit, at) | expired | withdrawn | declined
grove ask rm ID [--why TEXT]          withdraw (the agent) or decline (Daniel): the file moves to closed/
```

The input is **`grove-ask/1`**, grove's own contract. Its schema and fixtures live in grove's `contracts/`:

```json
{
  "ask": 1,
  "slug": "pot-0.11.1-release-files",
  "title": "Attach pot v0.11.1's release files",
  "why": "The v0.11.1 release has no tarball; pot-action pins its sha256 4f0aea7a…",
  "requested_by": { "agent": "claude", "thread": "notebook/tasks/2026-12/grove-inbox-cleanup.md", "pane": "block:7f2c" },
  "host": "platform-vm",
  "steps": [
    { "argv": ["gh", "release", "upload", "v0.11.1", "/home/daniel/src/pot/result/pot-0.11.1.tar.gz"],
      "cwd": "/home/daniel/src/pot", "class": "push" }
  ],
  "ends_when": { "ran": true },
  "expires": "2026-12-12T15:00:00Z"
}
```

| field | rule |
|---|---|
| `slug` | `[a-z0-9][a-z0-9-]{0,63}`. The ask's id is `ask:HOST:DATE-SLUG`, with the date `grove ask add` wrote it. A second ask with the same slug that day replaces the first (a new `rev`) |
| `title`, `why` | one line each, at most 120 and 600 characters; control characters and bidi overrides are rejected |
| `requested_by` | a claim, shown as the agent's text. grove adds what it observed itself: `filed.at`, `filed.user`, and whether `CLAUDECODE` and `REX_BLOCK` were set |
| `host` | must be this host (`grove ask add` writes only where it runs) |
| `steps` | 1 to 5, each `{ argv, cwd, class }`. `argv` is not empty, `cwd` is absolute and exists, and `class` is one of grove's classes (`read` … `host`) |
| `ends_when` | one of `{ "ran": true }` (default: a logged run of this `rev` whose every step exited 0), `{ "item": ID }` (another grove item's id has ended, e.g. a `pr:` or `stop:`), or `{ "file": PATH }` (the path exists, by `stat` only). Never a command: grove would run agent text without a `y` |
| `expires` | required, in the future and at most 7 days away |

`grove ask add` also rejects any string that matches `grove config check`'s secret patterns (never printing it),
a step whose `cwd` is in a production repository, and an eleventh open ask. At most 10 open asks keep a confused
agent from flooding the inbox.

**Untrusted ask files (Daniel, 2026-12-10).** grove writes an ask itself, but anything running as Daniel can write a
file under `asks/` too, so grove checks every file on every read:

- An ask file not owned by the user grove runs as, or group- or world-writable, or a symbolic link, is refused.
  So is every ask in an `asks/` directory that is not the user's or is group- or world-writable; grove then writes
  nothing there either (`grove ask add` fails, and names the `chmod` that fixes it).
- The add-time checks apply on every read as well: the slug rule, the field rules, the secret check, a production
  `cwd`, 5 steps, `expires` within 7 days of filing, and 10 open asks (the oldest ten are kept). A file that fails
  one is refused. Only a `cwd` that went away since filing makes the item not run instead.
- A refused file is never offered, run or closed. `grove ask list` and the inbox's `asks` source show it as
  refused with its path and the reason, never with what it holds (exit 3).

This does not tell a file grove wrote from one another process of the same user wrote in the right shape: grove
holds no key to sign its own. The class floor (§3.3) and the fresh `y` on a terminal stay the gate.

**What a person reads (review of #51, 2026-12-10).** Every string an ask's dialog shows is the agent's or read from
a file, so none reaches the screen raw:

- Text (title, why, `requested_by`, `filed`, `ends_when`, `expires`) is shown as plain ASCII, each other character
  as `\u{HEX}`; title, why and the claim in double quotes the agent cannot close (`\"`). The inbox's sentence quotes
  them the same way and labels `requested_by.agent` as a claim, never as its subject.
- A step's argv words and cwd are shown in `$'…'` form when they hold anything outside printable ASCII, each such
  character escaped (`\u200b`, `\u0430`), and the step is flagged; a word with a shell character, `~` included, is
  single-quoted, so `'~/x'` is the literal word. The `[y/N]` line uses the same form.
- At add and on read, title, why, `requested_by`, `ends_when.item` and `ends_when.file`, `filed.user` and a closed
  ask's `why` reject control, bidi and invisible characters (zero-width, format, line and paragraph separators,
  variation selectors, tags).
- **Sizes**: at most 64 argv words per step and 1024 bytes per word; a `cwd` and `ends_when.file` of at most 4096
  bytes; `ends_when.item` of at most 512; `requested_by` at most 8 keys of at most 32 characters, values of at
  most 200; `filed.user` at most 64. The dashboard's confirm dialog never clips: when it cannot show every line, it
  says how many are hidden and offers no `y`.
- **Times on read**: `filed.at` at most 5 minutes ahead of this host's clock, and `expires` within 7 days of both
  `filed.at` and now, so a file cannot claim to be older than the others to win the ten.
- `grove ask rm` refuses inside a pot run, as `add` does.

Known limits, kept as notes (review of #51):

- **L1.** The trust checks work on paths, not on an opened file descriptor (`symlink_metadata`, then `fs::read`;
  `read_dir` before checking the directory), and the parents of `asks/` are not checked. Only someone who can
  already write `asks/` or a parent can race it; `openat` with `O_NOFOLLOW` plus `fstat` would close it.
- **L4.** `argv[0]` is resolved to a path but not canonicalized: a symlink's target, or a `../` in it, is not shown,
  and the binary's contents or the link's target can change between show and run. A process of the same user can
  always do this.
- **L6.** `ends_when.file` follows symlinks and accepts any absolute path. It can probe whether a file exists, and a
  hung NFS or FUSE path would stall inbox reads. It cannot run anything.
- **L7.** Steps inherit the pane's environment, which the dialog does not show (`LD_PRELOAD`, say). This holds for
  every item, not only asks.

### 3.3 The class rule

An agent's ask cannot be trusted to set its own class. A `read` or `local` step would run on one key, or with
`--execute` with no tty at all, the very gate an ask exists to reach. Two rules were weighed:

- **A floor**: every ask step is at least `push`, whatever it declares, so it always needs a fresh `y` on a tty,
  one invocation at a time.
- **An allowlist of `argv[0]`**: either too narrow for one-off steps (a deploy is `nixos-rebuild`, `ssh`, `nix`), or
  it must include `sh`, `sudo` or `gh`, which allow anything. It also judges the program, not the arguments (`gh
  api -X DELETE`).

**Recommendation: the floor, and no allowlist.** A step's class is `max(declared, push)`: an ask may raise its class
(to `sign`, `merge` or `host`, so the dialog says what it is) and never lower it. Then:

- The dialog shows the ask as **the agent's command**: its title and `why` quoted as the agent's text, the
  `requested_by` claim beside what grove observed, and each step's argv one argument per line, with `argv[0]`
  resolved to an absolute path.
- **The hard rule holds.** "`grove do` runs a producer's printed `next` argv, exactly as shown, with the class the
  producer assigned": the producer is grove's ask producer (`src/inbox/asks.rs`), not the agent. It reads the
  agent's declared class as a fact, like any other, and assigns `max(declared, push)` by a rule of the kind. It
  never parses the command line, which is the hard rule's point. The proposed AGENTS.md sentence (§5) says so
  explicitly.
- Production repositories, other hosts and pot runs refuse an ask's step exactly as any item's.

### 3.4 The item and how it ends

| | |
|---|---|
| kind | `ask`, group `asks`, tier needs you, verb `Do` (the detail pane leads with the ask's title) |
| id, short | `ask:HOST:DATE-SLUG`; short as for every item |
| rev | the SHA-256 of the canonical JSON of `steps`, `ends_when` and `host` (an edited title or `why` is not a new ask) |
| class | the highest step class after the floor |
| next | the steps as given; no alternatives |
| ends when | its `ends_when` holds, it expires, or it is withdrawn or declined (`grove ask rm`) |

The agent learns how its ask ended from `grove ask status ID --json`, or from the fact itself: the pull request is
merged, the file exists. It never learns from output, because `grove do` keeps none. An ask that ran with a failed
step stays open, so Daniel can run it again or decline it. `snooze` and `dismiss` work on asks as on any item.

### 3.5 Not from pot runs

`grove ask add` refuses when `POT_POLICY` is set (exit 1). The asks directory is in grove's state, which pot roots
already hide from runs. **Decided: pot runs cannot write asks.** An ask is a command Daniel runs as himself, outside the
sandbox, with his credentials. One written from a run would be a way out of the sandbox, with a request that looks
like the lead's. A run that needs more asks pot (a stop, then a grant) or says so in its result. The lead, on the
host, reads the run and files an ask in its own name if it agrees, so a person-side agent always stands behind an
ask.

## 4. Test plan (test-first)

Transcripts (`docs/reference/cli/`) and integration tests, each failing before its code exists:

1. **`merge.md`** (fake forge, both kinds; stub `gh` and `fj` on `PATH` that record their argv):
   - a gardener pull request in a fixture repository whose protection has `required_approvals: 1` and no approval:
     Enter is Open PR, the sentence asks for approval, and there is no `merge` alternative;
   - the same with an official approval at the head: Enter is Merge, and `grove show` lists the three Forgejo steps;
   - a whitelist without the author gives `merger: you`; with the author, `merger: agent` and Merge in the menu;
   - GitHub: one step with `--match-head-commit`; `mergeable: null` is not ready;
   - an authority path gives Open PR, with Merge in the menu;
   - a draft, CI `pending` or `none`, or `allow_merge_commits: false` gives no Merge;
   - `grove do ID` without a tty exits 10 and prints the action; `--execute` still exits 10 (class `merge`).
2. **`forge.md`** additions: `--pr N --expect-head SHA` exits 0, then 10 after `FakeForge::replace` moves the head,
   then 1 with the route failing; `--expect-merged` exits 0, and 10 when the merge commit's parent differs.
3. **Integration** (`tests/merge.rs`): the protection read fails, so `merger: you` with the reason `protection
   unknown`; `grove do` re-reads past the cache and refuses a moved head (exit 10, the stub `fj` never called); two
   marked pull requests run after one confirmation (the `y` path unit-tested through `act`'s prompt, as today);
   the cache keeps `mergeable` across a 304.
4. **`runner.md`**: a `pot-runner-status/1` golden fixture, copied from homelab, with a grant stop. The fixture
   world's checkout has that URL's identity, and the item has its id, `sign` class and argv. `granted_since: true`
   gives no item. A status older than an hour gives `? runner` and exit 3. Another host's status is shown with
   `elsewhere`. A NAME outside the pattern makes the step manual.
5. **`ask.md`**:
   - `grove ask add -` with a `local` step shows class `push`, and `--execute` exits 10;
   - rejected: control characters, a secret-looking string, an `expires` 8 days out, a production `cwd`, an
     eleventh ask, and `POT_POLICY` set (exit 1);
   - `ends_when.ran` ends after a logged exit 0; `ends_when.item` ends with the named item;
   - `grove ask rm` and `status`.
6. **Read-only guarantee**: `inbox`, `show`, `ask list` and `forge --expect-*` change no repository (hash before and
   after, as `read_only.rs`); `grove ask add` writes only under the state directory.
7. **Contracts**: the `pot-runner-status/1` schema and fixtures in `tests/contracts/`, with homelab's commit noted;
   the `grove-ask/1` schema in `contracts/`, checked against the transcripts' inputs.

## 5. Changes beside this note

- **AGENTS.md (an authority file; Daniel's edit, in its own PR).** Under "A person starts every action", add "An
  ask's steps are at least `push`, whatever the ask declares." Under "Contracts grove reads", add
  `pot-runner-status/1` (homelab's) and `grove-ask/1` (grove's own, the first contract grove produces).
- **homelab** (Daniel's to merge: homelab is approval-gated): the helper, the sudo rules, the status service and
  timer, `grantRepos`, and the contract with its schema and fixtures (§2.3). The module's "TO TURN IT ON" step 4
  becomes "grove's `Grant` item".
- **`~/.workstation` grove.toml**: `192.168.1.51` in `[forges.forgejo] hosts`, and
  `[hosts.platform-vm.runners.pot-runner]`, after the grove release that knows them.
- **forgejo-cli upstream** (optional): `fj pr merge --head-commit SHA`, which removes steps 1 and 3 of 1.3.
- **grove docs**: `config.md` (`runners`), `json-and-exit-codes.md` (`merge`, `merges`, `ask`), and inbox note §1's
  table gains `runner.stopped` and `ask`, with Merge in `forge.pr`'s row, in the implementation PR.

## Decisions for Daniel

**Decided (Daniel, 2026-12-09):** all eleven as recommended. On 7, Daniel noted he does not use a sudo password on
this machine (`wheelNeedsPassword = false`), so the NOPASSWD rules take nothing away; `pot grant`'s own `y` stays the
gate.


1. **Whose merge:** derive it from the forge's branch protection plus authority paths (1.1), with no repository
   list in grove.toml. Recommend yes.
2. **Merge, not Land, is Enter** for merge-ready pull requests that are yours to merge; Land moves to the menu.
   This revisits "Land is plain git" (2026-12-02) for this case. Recommend yes.
3. **Merge style:** always a merge commit; a repository that disallows them gets no Merge. Recommend yes.
4. **The Forgejo head guard:** grove's `--expect-head` and `--expect-merged` read checks around `fj pr merge` until
   fj has one. Recommend yes, and send fj the patch.
5. **Merges with Lands under one `y`** for marked pull requests. Recommend yes.
6. **Runner status:** a root-owned, world-readable status file refreshed every 5 minutes (option A), not sudo in
   grove's reads. Recommend A.
7. **Runner grant:** the `pot-runner-grant` wrapper and inner helper with NOPASSWD rules as forgejo-job-log has, and
   class `sign`. Recommend yes.
8. **Asks live in grove's state**, written by `grove ask add`, with no commits or records repository. Recommend yes.
9. **The class floor:** every ask step is at least `push`, and there is no `argv[0]` allowlist. Recommend the floor.
10. **No asks from pot runs:** `grove ask add` refuses under `POT_POLICY`. Recommend yes.
11. **Ask limits:** at most 10 open asks, at most 5 steps each, expiry within 7 days. Recommend these numbers.
