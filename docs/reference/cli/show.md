---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §2 Handles, §3 and §7, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
---

# grove show

`grove show ITEM [--json]` shows one [inbox](inbox.md) item in full: its facts with their sources and ages, its
steps, its class and where it may run. ITEM is a full id or a unique prefix of 4 or more hex digits of its
`short`. The inbox is derived afresh, so an item that has ended is not found.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`.

```console
$ grove show 3d9a
run.review  3d9a3f  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  id         run:testhost:a1b2:2026-11-20T09:00:00
...

```

By full id, with `--json`:

```console
$ grove show run:testhost:a1b2:2026-11-20T09:00:00 --json
{
  "schema": "grove/1",
  "command": "show",
...
}

```

## Errors

```console
$ grove show 0000
? 1
grove: no item 0000 in the inbox (it may have ended)
  try: grove inbox

$ grove show 3d
? 1
grove: an item handle needs at least 4 hex digits: 3d
  try: grove inbox

```
