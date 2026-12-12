---
status: draft
sources:
  - grove design record, "For agents" (quoted in the G0 brief, 2026-11-21)
  - "G2 decisions (Daniel, 2026-12-01): docs/concepts/inbox.md (grove#4) §4 and decision 6"
  - "grove forge adapters note (docs/concepts/forge.md), §11"
  - "Daniel's steps through grove (docs/concepts/reserved-steps.md, grove#45) §1.3 and §1.6, decided 2026-12-09"
  - "Daniel's steps through grove, §3 Asks (docs/concepts/reserved-steps.md, grove #45), Decisions 8-11 (Daniel, 2026-12-09)"
  - "Who acts first (docs/concepts/tiers.md) §5 and §8, accepted by Daniel 2026-12-12"
  - "Who acts first (docs/concepts/tiers.md, v0.12) §4 and §8: the settled fact, accepted by Daniel 2026-12-12"
  - "Who acts first (docs/concepts/tiers.md §7.1, §8; D1, D2, D12, D13): exit 11 and the tiers' additions; Daniel accepted 2026-12-12"
---

# JSON output and exit codes

## Exit codes

| code | meaning |
|---|---|
| 0 | ok. Facts from an absent tool (not on `PATH`) are `unknown`, and that alone is still 0; so are forge facts when a forge's credential command is not installed, or inside a pot run |
| 1 | error: nothing useful was produced. This includes usage errors, and `grove do` when nothing ran (an unknown or ended item, inside a pot run) or a step failed |
| 3 | partial: the output is valid, but some sources were unreadable (a pot runner's status file missing or more than an hour old included: `sources.runner`), some remotes failed, or a forge refused, failed, timed out or rate-limited grove (`grove forge`, `grove inbox`, `grove watch --once`); `grove do` with several items, when some ran and some failed |
| 10 | needs you: a person has to decide. `grove inbox` (and `grove watch --once`) when an item that needs you is visible (housekeeping or another host's items alone are 0; 3 wins over it); `grove do` without a terminal, declined, for another host, manual, changing a production repository, or with a stale `--rev`; `grove forge ADDRESS --pr N --expect-head SHA` or `--expect-merged SHA` when the pull request is not as expected (it exits 1 when the forge cannot be read) |
| 11 | for agents: no person has to decide, and an agent has work. `grove inbox` (and `grove watch --once`) when no item that needs you is visible and an item of the `agents` tier is. Precedence: 3, then 10, then 11, then 0. `grove do` never exits 11 |

grove never exits 125, which belongs to pot (design record, "For agents"). A step `grove do` runs that exits 125 makes `grove do` exit 1.

When stdout's reader goes away (`grove inbox | head -1`), output stops quietly and the exit code is the command's
own.

## JSON

Every command takes `--json`. Output is one JSON document on stdout, even for errors (`grove watch`, which runs until
it is stopped, prints one document per line, one per change: [JSON Lines](cli/watch.md#output)):

```json
{
  "schema": "grove/1",
  "command": "status",
  "error": { "message": "no repository named zeta", "try": "grove ls" }
}
```

A **fact** looks like this:

```json
{ "value": "main", "source": "git", "observed_at": "2026-11-21T17:02:11Z" }
```

An unknown fact has `unknown` (the reason) and no `value`:

```json
{ "unknown": "tuteur not found on PATH", "source": "tuteur", "observed_at": "2026-11-21T17:02:11Z" }
```

**Merges** ([reserved steps](../concepts/reserved-steps.md) §1.6, added fields): a `forge.pr`'s `pull` fact has
`mergeable` (bool or null); a merge candidate's item has a `merge` fact, `{ merger, why, ready, blocked_by,
mergeable, ci, approvals: { required, have } | null, style: "merge", allowed, protection: { source, observed_at,
unknown? } }`; an item whose steps merge has `merges` (`repo`, `number`, `base`, `head_sha`, `style`, `ci`,
`mergeable`, `approvals`, `merger`, `why`), as a signing step has `signs`. In `grove forge --json` a candidate's pull
request has `merge` (`protection`, `approvals`, `allow_merge_commits`, `mergeable`). `grove forge ADDRESS --pr N
--expect-… --json` prints `{ check: { repo, slug, pull, ci, parents, source, observed_at }, expect, ok, differs }`.

**Re-read after `grove do`** ([tiers](../concepts/tiers.md) §5, an added field): a `grove do --json` result whose
steps merged or landed pull requests has `reread`, one entry per pull request read again past the cache: `{ pull:
"HOST/OWNER/NAME#N", state, merged, observed_at }`, or `{ pull, unknown: WHY }` when it could not be read; read closed but not recorded in the forge
cache, it has `state` and `merged` beside `unknown`. It is
absent when the steps merged or landed none. The forge cache's closed records are grove's state, not `grove/1`.

**Plans** ([tiers](../concepts/tiers.md) §4, added field): a plan item (`plan.sign`, `plan.land`) has a `settled`
fact, `[{ entry, state }]` in the plan's order, where `entry` is the entry as the lander renders it and `state` is
`done`, `closed`, `taken`, `open` or `unknown`. A plan whose every entry is `done`, `closed` or `taken` has no item.

**Housekeeping** ([tiers note](../concepts/tiers.md) §6, added fields): `git.unpushed`, `git.behind` and `git.dirty`
have a `checkout` fact, `{ path, main }` (`main`: the repository's main checkout, not a worktree). Each entry of a
`git.worktrees` item's `worktrees` fact has `submodules`, `{ count, git_dirs, unclean: [path], unpublished: [name]
}` (`count`: gitlinks, nested ones included; `git_dirs`: the submodule git dirs `--force` would delete; `unclean`:
paths from the worktree's top, including a submodule git could not read; `unpublished`: git dirs by their name under
`modules/` that would lose a commit or could not be read, clean or not, and paths from the admin dir, such as
`modules/partial`, that are no git dir grove can read), and `force`, whether its step is `git
worktree remove --force`.

**Tiers** ([who acts first](../concepts/tiers.md) §8, added fields): an item's `tier` is `needs_you`, `agents`,
`elsewhere` or `housekeeping`. `grove inbox --json` has, beside `housekeeping`, `agents` (one line per repository:
`repo`, `name`, `summary`, `counts` by kind, `items`) and `elsewhere` (one line per host: `host`, `name`,
`summary`, `counts`, `items`); `summary.agents` counts the agents tier, and `summary.elsewhere` is the elsewhere
tier's count. `grove watch --json`'s lines have `agents` and `elsewhere` counts, and `inbox` may be `agents` (nothing
needs you, and an item for agents is visible).

An **ask** (`grove ask add`, [`cli/ask.md`](cli/ask.md)) is an item of kind `ask`, group `asks`, id
`ask:HOST:DATE-SLUG`, whose `facts.ask` holds the agent's words (`title`, `why`, `requested_by`), what grove observed
when it was filed (`filed`: `at`, `user`, `claudecode`, `rex_block`), `ends_when`, `expires` and the `declared` class of
each step; its `next` is the steps with `argv[0]` resolved and each class at least `push`. `sources.asks` is `failed` when grove refused a
file under `asks/` (untrusted, or failing an add-time check), with each file's path and reason, never its contents. `grove ask list`, `status` and `rm` print the stored ask
(`grove-ask/1`'s fields, `id`, `filed`, `closed`: `how`, `at`, `why`, `exit`) with its `short`, `rev`, `status` and
`class`; `grove ask list` also prints `refused` (`file`, `why`). `grove ask add` prints `id`, `short`, `rev`, `class`,
`expires` and `replaced`. The input's schema is
[`contracts/grove-ask-1.schema.json`](../../contracts/grove-ask-1.schema.json).

`grove/1` grows by adding fields. Renaming or removing one is `grove/2`. Paths in JSON are absolute. The
per-command shapes are shown in the [CLI transcripts](cli/).
