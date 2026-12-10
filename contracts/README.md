---
status: current
sources:
  - "Daniel's steps through grove, §3.2 (docs/concepts/reserved-steps.md, grove #45): grove-ask/1 is grove's own contract, with its schema in grove's contracts/"
---

# Contracts grove produces

The contracts grove reads are copied into [`tests/contracts/`](../tests/contracts/) from their owners. These are
grove's own: other tools write to them, and grove is their owner.

| contract | schema | written by | read by |
|---|---|---|---|
| `grove-ask/1` | [`grove-ask-1.schema.json`](grove-ask-1.schema.json) | an agent on the host, through `grove ask add` | grove ([`docs/reference/cli/ask.md`](../docs/reference/cli/ask.md)) |

The schema says the shape. `grove ask add` checks the rest, which a schema cannot: a step's `cwd` is a directory
on this host and in none of its production repositories, `expires` is in the future and at most 7 days away, no
string looks like a secret, and at most 10 asks are open. The transcripts' inputs (`docs/reference/cli/ask.in/`)
are checked against the schema's fields by `tests/contracts.rs`.
