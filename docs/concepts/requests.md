---
status: draft
sources:
  - "Motivation: a lead agent's turn endings on 2026-12-01 (potting-shed lead sessions): merge-then-tag blocks, merge-then-switch blocks, `pot grant` with expected lines, and a token to create and save by hand"
  - "potting-shed: docs/boundaries.md, Standing approvals (release tags, pot grants, authority files and signers are Daniel's; merges and tags in a signed landing plan run by the lander)"
  - "grove inbox note, docs/concepts/inbox.md: items, identity, rev, confirm by class, the action log, hidden.json, POT_POLICY refusal"
  - "grove forge note, docs/concepts/forge.md: GET only; forge writes only as next commands of fj, gh and asst land --plan; §10 isolation from pot roots"
  - "landing-plan/1 fixture, tests/contracts/landing-plan-1/, and src/sources/landing.rs (plans read at HEAD, one toml block)"
  - "Host reports' signing, src/hosts.rs and docs/guides/setup.md (namespace grove-report, grove/allowed_signers at HEAD)"
  - "pot docs/concepts.md (contexts, output is untrusted) and contracts/runs-1.md (the host-observed after event, the Pot-Run trailer), pot 0.8.0"
---

# Agent requests: steps only Daniel can do, filed into the inbox (design)

Agents end turns with command blocks for Daniel: "merge grove #12, then `git tag -s v0.4.0 …; git push origin
v0.4.0`", "merge workstation #35 and #36, then switch home-manager", "`pot grant WORKSPACE` with these lines",
"create a read-only Forgejo token at URL and save it with `(umask 077; read -rs t; printf …)`". Daniel copies them
out of chat, edits paths and runs them by hand. Nothing records that he did, and the agent finds out only by
asking.

grove's inbox cannot carry these today: `forge.pr` only opens the page, an expired plan stops at "ask the lead",
and nothing lets an agent file an item. This note proposes **agent requests**: a file an agent writes that grove
turns into an inbox item, which Daniel runs from grove (Enter, then a fresh `y`) like any other item. Its open
questions end in a numbered decisions list for Daniel. Nothing here is implemented.

What does not change: grove's reads never change a repository and only `grove do` acts; grove never writes to a
forge; inside a pot run grove acts on nothing. **A request is only a proposal.** Daniel's `y` is the authority,
and nothing an agent writes lowers what that `y` must show.

## 1. Where requests live, and their format

| option | how an agent files | pot runs | other hosts | provenance | cost |
|---|---|---|---|---|---|
| A. grove's state, `~/.local/state/grove/requests/` | `grove request add FILE` | cannot: the root hides grove's state (forge decision 3) | no | none: any process as `daniel` can write there | small; agents in pot are shut out |
| B. a drop folder outside grove's state, bound read-write into runs by a root kit | write a file | yes, with a new grant | no | none, unless signed (§2 B) | a new grant and binding; any run can drop anything |
| **C. files in a records repository, read at `HEAD`** | commit a file, as landing plans are | yes: a `work` run commits in place, a dispatch run's commits come back through review | yes, after a pull | the commit: its signature and `Pot-Run:` trailer, checked against pot's log | a commit per request; Daniel's checkout must be at the commit |
| D. a forge issue with a label | `gh issue create`, `fj issue create` | needs a forge write identity | yes | the forge account | grove would read issues (forge note §1 leaves them out) and agents need write tokens |

**Recommendation: C**, the landing plans' pattern, which grove already reads (`src/sources/landing.rs`):

- grove.toml: `[requests] dirs = ["~/src/potting-shed/notebook/records/requests"]`, read from each checkout's
  `HEAD` tree, never the working tree (inbox Decision 5's rule for plans). A file edited but not committed is not
  a request.
- One Markdown file per request, `YYYY-MM/YYYY-MM-DD-SLUG.md`, with frontmatter (`type: Agent request`, so it is
  a note in the vault) and exactly one ```` ```toml ```` block. Prose around it is for people and ignored.
- The block's contract is **`grove-request/1`**, owned by grove: its schema and golden fixtures live in grove's
  `contracts/` (the first contract grove produces rather than reads), versioned like asst's `landing-plan/1`.

```toml
request = 1
id = "2026-12-01-forgejo-read-token"
title = "Create grove's read-only Forgejo token"
created = 2026-12-01T15:10:00Z
expires = 2026-12-04T15:10:00Z            # required; at most 14 days after created
filed_by = { principal = "agent@platform-vm", run = "9b0e" }   # a claim; §2 shows what is verified
record = "../../sessions/2026-12/2026-12-01-grove-forge-token.md"
reason = "grove's forge facts are unknown on both hosts until the token exists (forge decision 1)."
supersedes = []                           # ids of earlier requests this replaces

[[step]]
id = "create"
kind = "manual"
host = "platform-vm"
text = "Create a Forgejo token with read:repository, read:issue and read:user only."
url = "https://git.example.org/user/settings/applications"

[[step]]
id = "save"
kind = "secret"
after = ["create"]
host = "platform-vm"
path = "~/.config/grove-forge/forgejo"
prompt = "Paste the token (not echoed)"
```

C's costs are real but small: the lead already commits records to potting-shed's `main`; on another host the
request appears after `git.behind` is pulled, which the inbox already offers. A records repository keeps each
request's history next to the session record that explains it, which a spool cannot.

## 2. Who may file, and how grove trusts a request

Anyone who can commit to a requests directory can file. That includes a confused or compromised agent, so trust
comes from three rules, not from the filer.

**Rule 1: a request never authorizes and never lowers a confirmation.** Every request step needs a fresh `y` on
a tty, one per step, whatever class the request claims. A request asks for exactly the steps an agent may not do
itself; a `read` or `local` step that ran on one key would be a way around that. The class a step shows is grove's
(§3), never the request's.

**Rule 2: grove renders the command, not the agent.** For every kind but `run` (§3), the request gives typed
fields (a workspace, a host, a path) and grove builds the argv itself from grove.toml and checks the fields: the
workspace must be a known checkout, the host must be in `hosts`, a path must be under an allowed directory. The
agent never supplies a shell string except in a `run` step, which is marked as the agent's own command.

**Rule 3: show provenance as facts, beside the claim.** The item shows, each with its source:

- the claim: `filed_by`, `record`, `reason`, in a quoted block marked "agent's text";
- the commit that last changed the file at `HEAD`: its SHA, git's signature status and signer principal
  (`%G?`, `%GS` against the repository's `gpg.ssh.allowedSignersFile`), and its `Pot-Run:` trailer;
- when the trailer names a run on this host, whether pot's host-observed `after` event for that run lists the
  commit (runs/1). That is evidence; the trailer alone is a claim. Otherwise: `not a pot run` or `run not on this host`.

Options for signing:

| option | what it gives | cost |
|---|---|---|
| **A. the commit's provenance only** (above) | who committed, and whether pot saw the run make it | nothing new |
| B. a detached signature, `ssh-keygen -Y sign -n grove-request` by an agent key, verified against `grove/allowed_signers` (as host reports are) | a signer independent of git | an agent key bound into runs as a credential, and its rotation |
| C. require a verified signature before a request shows | fewer unreviewed requests | a confused agent with a valid key passes anyway; a missing key hides real requests |

**Recommendation: A, and never gate on provenance.** Provenance helps Daniel judge; the `y` is the gate. An
unsigned or unverified request is shown with that fact first, not hidden, because hiding it would push the step
back into chat.

**Threat model.** A compromised or confused agent files a harmful step, or a harmless-looking one.

| attack | answer |
|---|---|
| a step that does something other than its title | the dialog shows host, cwd and the exact argv, one argument per line, `argv[0]` resolved to an absolute path; the title is agent's text, shown as such |
| a claimed class lower than the effect | Rule 1: every request step needs `y`; the shown class is grove's, at least `local`, and `run` steps are at least `push` |
| shell injection through a field | Rule 2: typed fields are validated and passed as separate argv elements; a `secret` path goes to `sh -c` as a positional argument (§3) |
| terminal escapes or lookalike text in title, reason or text | control characters and bidi overrides are rejected by `grove request check` and replaced by `?` when shown |
| the file changes between show and `y` | the item's `rev` covers the file's digest at `HEAD`; `grove do` re-derives and runs nothing if it changed (inbox §4, `--rev`) |
| a secret written into a request | the same secret patterns `grove config check` uses; a match makes the request invalid, shown as `rejected: looks like a secret in step save`, never the value |
| a flood of requests | at most 20 open requests show; the rest collapse to one item "N more requests in DIR" |
| a step on a production repository, or on another host | refused or shown-only, exactly as other items (inbox §4) |
| an agent inside pot reads what Daniel ran | grove's state stays hidden from runs; outcomes are facts the agent can read itself (§4) |

## 3. What steps a request may hold

| kind | fields | grove renders | class | done when |
|---|---|---|---|---|
| `grant` | `workspace` (a checkout), `expect` (lines the agent expects pot to show) | `pot grant NAME` in the workspace, as `run.stopped` does | `sign` (inbox Decision 1) | no `run.stopped` for the workspace, and a newer run started, or the log shows exit 0 |
| `switch` | `host`, `repo` (a key of `hosts.HOST.after`) | `hosts.HOST.after` as `sh -c` (grove's string, from grove.toml) | `host` | activated commit = `HEAD` (as `host.step`) |
| `secret` | `host`, `path` (under `~/.config/`), `prompt` | `sh -c 'umask 077; mkdir -p -- "$(dirname -- "$1")"; IFS= read -rs t; printf "%s\n" "$t" > "$1"' sh PATH` | `local` | the file exists, is non-empty and mode `0600` (grove stats it, never reads it) |
| `manual` | `host`, `text`, optional `url` | nothing to run; Enter opens `url` in the browser, `c` copies the text | `manual` | Daniel marks it done (§4) |
| `run` | `host`, `cwd`, `argv`, `why` | the argv as given, marked "agent's command"; `sh -c` allowed but labelled `shell` | at least `push` | the log shows exit 0 |
| `after` only | `plan = "ID"` | a dependency, not a step: waits for a landing plan's outcome | - | the plan's outcome has every entry done |

**Merges and tags are not request steps; they are landing plans.** Options:

| option | merge | tag | fits forge.md |
|---|---|---|---|
| **A. landing plans** (`landing-plan/1`, signed `-n landing-plan`, run by `asst land --plan`) | fast-forward to the plan's SHA, so signed commits stay signed | made in Daniel's session with `--sign-tags`, pushed only if it verifies as a release signer's | yes: `asst land --plan` is a listed forge writer |
| B. a typed `merge` step: `gh pr merge N --match-head-commit SHA` / `fj pr merge` | one `y` | none | yes, as a `next` of `gh`/`fj` |
| C. `run` steps with `git tag -s` and `git push` | anything | unverified, outside the release flow | no: the release conventions would be bypassed |

**Recommendation: A.** "Merge grove #12, then tag v0.4.0" is exactly a landing plan, and the inbox already carries
it (`plan.sign`, `plan.land`). "Merge workstation #35 and #36" is a merge-only plan; the switch that follows is a
`switch` step with `after = { plan = "ID" }`, or simply the `host.step` item grove derives once the merge is
pulled. B rewrites or merges commits on GitHub without fast-forward and pins nothing beyond the head; C is what
the release flow exists to prevent. So requests add no forge write, and forge.md's rule holds unchanged.

**Sequencing.** `after = ["STEP"]` orders steps inside a request; `after = { plan = "ID" }` waits for a plan.
grove shows a step whose dependencies are not done as `waiting: create` and offers only the first ready step.
Enter runs one step after its own `y`; grove re-derives, and the next step is offered. A failed step (non-zero
exit) stops the request at that step until Daniel runs it again or declines.

**Secrets never travel in a request.** The `secret` kind exists so the agent never writes the `printf` line:
grove builds it with the path as `$1`, reads from the terminal, captures no output, and logs only the argv
(which holds no secret). The token's file path should also be in the pot root's hidden list; grove cannot check
that and says so in the step ("make sure pot hides PATH").

## 4. When a request ends, and how the agent learns

A request item ends, by facts, when any of these holds:

1. **Done:** every step is done by its row in §3. Fact-backed checks (grant, switch, secret, plan) are re-derived
   on every refresh, so a step Daniel did by hand counts too.
2. **Expired:** `expires` is past. Required, at most 14 days; an expired request is no longer offered and shows
   only in `grove request list --all`.
3. **Superseded:** a newer request lists its id in `supersedes`.
4. **Withdrawn:** the file is gone from `HEAD`.
5. **Declined:** Daniel ran `grove request decline ITEM [--why TEXT]`.

Two steps have no fact to read: a `manual` step and a `run` step. A `run` step is done by its logged exit 0. A
`manual` step is done by `grove request done ITEM STEP`. Both `done` and `decline` are new action-log events
(`"event": "mark"`, with `mark: "done"` or `"decline"`, `why`), the only log lines that are not a step that ran.
The log's `log: 1` covers them: adding an event kind is grove's change.

A changed file (same id, new digest at `HEAD`) is the same item with a new `rev`: it is shown again and a
snooze or dismissal lapses, as for every item.

**How the agent learns the outcome.** Options: (a) it re-derives the facts itself: the PR merged, the tag on the
remote, `pot runs` shows a new run, the file exists (an agent can `test -s` a path it may see); (b) `grove request
status ID --json` (each step's state and the `mark` events), on the host; (c) grove writes an outcome file beside
the request. **Recommendation: (a) and (b).** (c) breaks "reads never write outside grove's state". Inside a pot
run grove's state is hidden and `grove request status` says `unknown (inside a pot run)`, exit 0, as forge reads
do; that agent uses (a), or the lead reads (b) when it runs on the host (forge decision 3's pattern).

## 5. How requests show

**Inbox.** Kind `request`, group `requests`, id `request:ID` (the plan-style id is already unique), `rev` over
the file's digest at `HEAD`, the steps' done states and the provenance commit. It is in the **needs-you tier**
when a step is ready on this host, and in the lower tier when every open step is waiting or elsewhere. The title
is `request ID: <title> (step 2 of 3: save)`, the class column shows the ready step's class.

**Detail pane and `grove show`**, provenance first:

```text
request 2026-12-01-forgejo-read-token                                     4be1c0
agent's text  "Create grove's read-only Forgejo token"
              filed_by agent@platform-vm, pot run 9b0e; expires in 2d
              reason "grove's forge facts are unknown on both hosts until …"
commit        a1b2c3d4e5f6 in ~/src/potting-shed, signed by gardener (G), Pot-Run 9b0e: made by that run (pot log)
steps         1 ✓ manual  Create a Forgejo token with read:repository, … (done 15:22)
              2 ▸ local   on platform-vm, in ~
                          /bin/sh
                          -c
                          umask 077; mkdir -p -- "$(dirname -- "$1")"; IFS= read -rs t; printf "%s\n" "$t" > "$1"
                          sh
                          /home/daniel/.config/grove-forge/forgejo
```

**Confirm dialog** (CLI prompt and TUI dialog, the one `act` function): a first line `REQUESTED BY AN AGENT, not
derived by grove`, then provenance, host, class, cwd and the argv one element per line; only `y` runs.

**CLI.**

| who | command | does |
|---|---|---|
| agent | `grove request template [KIND…]` | prints a request skeleton with today's `created` and a 3-day `expires` |
| agent | `grove request check FILE [--json]` | validates against `grove-request/1` and the checks of §2 and §3, prints the steps as grove would show them, exit 0 or 1; reads no state, so it works inside pot |
| agent, Daniel | `grove request status ITEM [--json]` | each step's state, its source and the `mark` events (host only) |
| Daniel | `grove request list [--all] [--json]` | open requests; `--all` adds ended ones with why |
| Daniel | `grove do ITEM` | runs the first ready step, after its `y` |
| Daniel | `grove request done ITEM STEP`, `grove request decline ITEM [--why]` | §4 |
| Daniel | `snooze`, `dismiss`, `unhide` | as for every item |

There is no `grove request add`: filing is a commit, and grove writes no repository.

## 6. Interplay with existing items

**Rule: a step whose target is already an item folds into that item.** One item per thing, the producer's `next`
(grove's, derived from facts) wins, and the request adds `requested_by`, `reason` and `expires` to it.

| request step | existing item | result |
|---|---|---|
| `grant` for workspace W | `run.stopped` `stop:HOST:W` | one item: the stop, with the request's `expect` lines beside pot's |
| `grant` with no stop yet | none | the request item, with `pot grant` |
| `switch` HOST REPO | `host.step` `host:HOST:switch:REPO` | one item: the host step |
| `after = { plan }` | `plan.sign`, `plan.land` | the plan items show "requested in ID"; the request waits |
| a plan merging PR #N | `forge.pr` `pr:…#N` | both stay (reviewing and merging differ); the PR's detail says "in plan ID" |
| `secret` at a forge credential path | forge facts `unknown: no credential` | the request item; the forge source note names it |
| two requests for the same target | - | the newer one folds into the older's item; both are listed in its detail |

A folded request still ends by §4, and its step is done when the item it folded into ends.

## 7. Changes beside this note

- AGENTS.md (Daniel's): "A person starts every action" gains "a request step always needs a fresh `y`, whatever
  class it claims"; "Contracts grove reads" gains `grove-request/1`, grove's own.
- `docs/concepts/inbox.md` §1 and §2 gain the `request` row; the action log (§6) gains the `mark` event.
- potting-shed (lead's records): `notebook/records/requests/` with an index, and the lead's instructions say to
  file a request instead of ending a turn with a command block.
- `~/.workstation` grove.toml: `[requests] dirs`. No pot change: the records repository is already writable in
  the lead's runs.

## Decisions for Daniel

1. **Where requests live:** Markdown files with one ```` ```toml ```` block in a records repository, read at
   `HEAD` from `[requests] dirs` (potting-shed `notebook/records/requests/`), as landing plans are; not a spool
   in grove's state, a drop folder bound into runs, or forge issues. *Recommended.*
2. **Format:** contract `grove-request/1` (`request = 1`), owned by grove, schema and fixtures in grove's
   `contracts/`; `expires` required, at most 14 days. *Recommended.*
3. **Trust:** provenance from the commit (signature, signer, `Pot-Run:` checked against pot's `after` event),
   shown beside the agent's claims; no agent signing key and no gating on provenance in v1. *Recommended.*
4. **Confirmation:** every request step needs a fresh `y`, one per step, whatever class it claims; the shown
   class is grove's, at least `local`, and `run` steps at least `push`. *Recommended.*
5. **Merges and tags:** never request steps; they go in a landing plan (merge-only plans allowed), and a request
   may wait on a plan with `after = { plan }`. No `gh pr merge` or `fj pr merge` step. *Recommended.*
6. **Step kinds in v1:** `grant`, `switch`, `secret`, `manual`, and `run` (the agent's argv, marked as such,
   `sh -c` labelled `shell`). *Recommended, including `run`;* the alternative is v1 without `run`, so every
   step is typed.
7. **Secrets:** the `secret` kind, with grove's own `sh -c` taking the path as `$1`, paths under `~/.config/`
   only, done by a stat (non-empty, `0600`); requests containing secret-looking values are rejected.
   *Recommended.*
8. **Ending:** fact-derived per step; `run` by logged exit 0; `manual` by `grove request done`; expiry,
   `supersedes`, withdrawal (gone from `HEAD`) and `grove request decline`; `done` and `decline` are new `mark`
   events in `actions.jsonl`. *Recommended.*
9. **Outcome to agents:** the facts themselves plus `grove request status --json` on the host; grove writes no
   outcome file. *Recommended.*
10. **Folding:** a step whose target is already an item (`run.stopped`, `host.step`, plan items) folds into it;
    no duplicate items. *Recommended.*
11. **Display and CLI:** kind `request` in the needs-you tier when a step is ready here; provenance first and a
    "requested by an agent" line in the confirm dialog; at most 20 shown; `grove request
    template|check|status|list|done|decline`, and no `grove request add`. *Recommended.*
