---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §6 The action log, decided by Daniel 2026-12-01
  - do.md (the actions these transcripts read)
---

# grove log

`grove log [--item ITEM] [--since DURATION] [--json]` lists what [`grove do`](do.md) ran, newest first: one row
per step, from the action log `~/.local/state/grove/actions.jsonl` (`$XDG_STATE_HOME`).

`grove do` appends two lines per step: `start` before it runs (who, when, host, item and rev, class, how it was
confirmed, argv, cwd) and `end` after (exit code or signal, and how long it took). `grove log` pairs them; a start
with no end, from a step killed mid-way, shows `no end (killed?)`. Only what ran is logged: a declined or refused
action ran nothing, and no step's output, environment or credential is ever written. The file is grove's own;
its lines carry `"log": 1`. It is safe to delete.

- `--item ITEM`: one item's actions, by full id or a prefix (4 or more hex digits) of its handle. The item need
  not be in the inbox any more.
- `--since DURATION`: actions that started in the last `Nh`, `Nd` or `Nw`.

This transcript runs after [do.md](do.md), in the same world: `grove do 40c7 --execute` ran there twice.

```console
$ grove log
WHEN                  ITEM    CLASS  CONFIRMED  EXIT  STEP
[..]  40c7fd  read   --execute  0     cd ~/src/beta && pot review a1b2 --fetch
[..]  40c7fd  read   --execute  0     cd ~/src/beta && pot review a1b2 --fetch

2 actions

$ grove log --item 541a
no actions

$ grove log --since 1d --item run:testhost:a1b2:2026-11-20T09:00:00
WHEN                  ITEM    CLASS  CONFIRMED  EXIT  STEP
[..]  40c7fd  read   --execute  0     cd ~/src/beta && pot review a1b2 --fetch
[..]  40c7fd  read   --execute  0     cd ~/src/beta && pot review a1b2 --fetch

2 actions

$ grove log --since 3m
? 1
grove: --since takes Nh, Nd or Nw (such as 2d), not 3m
  try: grove log --since 2d

```

## JSON

```console
$ grove log --json
{
  "schema": "grove/1",
  "command": "log",
  "actions": [
    {
      "action": "[..]",
      "item": "run:testhost:a1b2:2026-11-20T09:00:00",
      "short": "40c7fd",
      "rev": "89815fcb827e",
      "at": "[..]",
      "who": "[..]",
      "via": "cli",
      "host": "testhost",
      "class": "read",
      "confirmed": "--execute",
      "step": 1,
      "of": 1,
      "argv": [
        "pot",
        "review",
        "a1b2",
        "--fetch"
      ],
      "cwd": "[HOME]/src/beta",
      "exit": 0,
      "signal": null,
      "ms": [..],
      "ended_at": "[..]"
    },
...
  ]
}

```
