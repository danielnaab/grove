---
status: draft
sources:
  - "Daniel's steps through grove, §3 Asks (docs/concepts/reserved-steps.md, grove #45, 6b29b5b); Decisions 8-11 accepted as recommended by Daniel, 2026-12-09"
  - "Untrusted ask files are refused: Daniel, 2026-12-10, on grove #51 (reserved-steps.md §3.2)"
  - "The independent review of grove #51, 2026-12-10: escaping, sizes, times on read (reserved-steps.md §3.2)"
  - AGENTS.md, Hard rules ("A person starts every action", "No stored secrets", "grove runs on the host, never inside a pot run")
  - tests/fixtures/README.md (the world these transcripts run in)
---

# grove ask

An **ask** is a step no built-in source produces (attach a release asset, deploy a host, a one-off grant) that an
agent on the host files for you to run. It becomes an inbox item of kind `ask`, group `asks`, verb **Do**, which
you run with [`grove do`](do.md) like any other, on a fresh `y`.

```text
grove ask add [FILE | -] [--json]     validate a grove-ask/1 ask, then file it; prints its id and handle
grove ask list [--all] [--json]       open asks (--all: closed ones too, with how each ended)
grove ask status ID [--json]          open | ran (exit, at) | ended (at) | expired | withdrawn | declined
grove ask rm ID [--why TEXT] [--json] close it: withdrawn when CLAUDECODE is set (an agent), else declined (you)
```

ID is an ask's id (`ask:HOST:DATE-SLUG`) or 4 or more hex digits of its handle.

## The input: `grove-ask/1`

grove's own contract; its schema is [`contracts/grove-ask-1.schema.json`](../../../contracts/grove-ask-1.schema.json).
[`release-files.json`](ask.in/release-files.json) is an example:

```json
{
  "ask": 1,
  "slug": "pot-v0-11-1-release-files",
  "title": "Attach pot v0.11.1's release files",
  "why": "The v0.11.1 release has no tarball; pot-action pins its sha256.",
  "requested_by": { "agent": "claude", "thread": "notebook/tasks/2026-12/grove-inbox-cleanup.md" },
  "host": "testhost",
  "steps": [
    { "argv": ["gh", "release", "upload", "v0.11.1", "/tmp/pot-0.11.1.tar.gz"], "cwd": "/", "class": "push" }
  ],
  "ends_when": { "ran": true },
  "expires": "2026-12-12T15:00:00Z"
}
```

| field | rule |
|---|---|
| `ask` | `1` |
| `slug` | `[a-z0-9][a-z0-9-]{0,63}`. The id is `ask:HOST:DATE-SLUG`, with the UTC day `grove ask add` filed it. A second ask with the same slug that day replaces the first |
| `title`, `why` | one line each, at most 120 and 600 characters; control characters and bidi overrides are rejected |
| `requested_by` | an object of one-line strings: the agent's claim, shown as its words. grove adds what it observed itself (`filed`: `at`, `user`, whether `CLAUDECODE` and `REX_BLOCK` were set) |
| `host` | this host: `grove ask add` files only where it runs |
| `steps` | 1 to 5, each `{ argv, cwd, class }`: `argv` not empty, `cwd` absolute and a directory here, not in a production repository of this host, `class` one of `read`, `local`, `push`, `sign`, `merge`, `host` |
| `ends_when` | optional; exactly one of `{ "ran": true }` (the default: a logged run of this ask's rev whose every step exited 0), `{ "item": ID }` (that grove item ended: it is gone and its source read fine; an `ask:` id, when that ask closed) or `{ "file": PATH }` (the absolute PATH exists, by `stat` only). **Never a command** |
| `expires` | required, `YYYY-MM-DDTHH:MM:SSZ`, in the future and at most 7 days away |

`grove ask add` also rejects any string that looks like a secret by [`grove config check`](config-check.md)'s rules
(naming where it is, never printing it), and an eleventh open ask: at most **10 open asks**.

## How grove shows and runs an ask

- **The class floor.** Every step runs with class `max(declared, push)`: an ask may raise its class (to `sign`,
  `merge` or `host`) and never lower it, so every ask needs a fresh `y` on a terminal, one invocation at a time.
  `--execute` never runs one (exit 10). As for every confirm class, the `y` is read from `/dev/tty`, and under an
  agent marker (`CLAUDECODE`, `CODEX_SANDBOX`, `POT`, `POT_POLICY`) an ask never runs, terminal or not
  ([`grove do`](do.md)).
- **What is shown is what runs.** grove resolves each step's `argv[0]` to an absolute path once, when it reads the
  ask, and that argv is both shown and run. `grove do` lists each argument on a line of its own; a word with a
  control character or a bidi control is shown in `$'…'` form, escaped. A program that is not on `PATH` makes the
  item not run here, as does a `cwd` that is gone or in a production repository.
- **The agent's words.** The title, why and `requested_by` are quoted as the agent's, beside what grove observed
  when it was filed. Nothing an agent wrote or a file holds is shown raw: text is plain ASCII with every other
  character as `\u{HEX}`, in quotes the agent cannot close; an argv word or cwd with anything outside printable
  ASCII is shown in `$'…'` form with those characters escaped (`$'a\u200bb'`), and the step is flagged; a word
  starting with `~` is quoted (`'~/x'`), since grove never expands it. The dashboard's dialog never clips: when it
  cannot show every line it says how many are hidden and offers no `y`.
- **Sizes.** At most 64 argv words per step of at most 1024 bytes each, a `cwd` or `ends_when.file` of at most 4096
  bytes, `ends_when.item` of at most 512, and `requested_by` of at most 8 keys (32 characters) with values of at
  most 200. Title, why, `requested_by` and `ends_when` reject control, bidi and invisible characters.
- **Changed after it was shown.** The item's `rev` covers the steps, `ends_when` and host (not the title or why).
  `grove do ID --rev REV` and the dashboard refuse an ask whose rev changed; before each step, `grove do` reads the
  ask's file again and runs nothing more when it changed, was closed or expired.
- **How it ends.** Its `ends_when` holds, it expires, or `grove ask rm` closes it. An ask that ran with a failed step
  stays open, so you can run it again or decline it. `grove ask status` and `list` see a logged run, a path and
  expiry at once; an `item` condition is seen by the next inbox read (`grove inbox`, the dashboard, `grove watch`).
- **Where it lives.** `~/.local/state/grove/asks/ID.json` (`$XDG_STATE_HOME`), the directory `0700`, the files
  `0600`, written under `asks.lock` with an atomic rename. Closed asks move to `asks/closed/` with how they ended
  and are pruned 14 days later.
- **Untrusted files are refused** (Daniel, 2026-12-10). An ask file not owned by you, group- or world-writable, or a
  symbolic link, is refused, and so is every ask when `asks/` itself is not yours or is group- or world-writable
  (`grove ask add` then fails and names the `chmod` that fixes it). Every read also re-applies the add-time checks
  above (the slug, the fields, secrets, a production `cwd`, the sizes, 5 steps, `filed.at` not in the future,
  `expires` within 7 days of filing and of now, 10 open asks: the oldest ten are kept). A refused file is never offered, run or closed: `grove ask list` (`refused` in JSON: `file`
  and `why`) and the inbox's `asks` source show its path and the reason, never what it holds (exit 3).
- **Not from a pot run.** With `POT_POLICY` set, `grove ask add` and `grove ask rm` refuse (exit 1): an ask is a
  command you run as yourself, outside the sandbox.

Exit codes: **0** ok; **1** rejected or refused (nothing filed), or no such ask; **3** `grove ask list` refused a
file.

An ask's id carries the day it was filed, and its `expires` must be within 7 days of now, so the asks that are filed
are shown by `tests/asks.rs`, not here. These transcripts run in the
[fixture world](../../../tests/fixtures/README.md), on host `testhost`, from `ask.in/`.

```console
$ grove ask --help
File a step for a person to run as an inbox item (agents), list asks, withdraw or decline one

Usage: grove ask [OPTIONS] <COMMAND>

Commands:
  add     Validate a grove-ask/1 ask and file it in grove's state; print its id and handle
  list    Open asks, newest first
  status  How one ask stands: open, ran, ended, expired, withdrawn or declined
  rm      Close an open ask: withdrawn by an agent (CLAUDECODE set), else declined by you
  help    Print this message or the help of the given subcommand(s)

Options:
      --json  Print JSON (schema grove/1)
  -h, --help  Print help

```

Inside a pot run, nothing is filed:

```console
$ POT_POLICY=/etc/pot/policy.json grove ask add release-files.json
? 1
grove: grove is inside a pot run (POT_POLICY is set): grove ask add changes no ask there; an ask is a command you run as yourself, outside the sandbox
  try: ask the lead on the host to file it, if it agrees

```

What `grove ask add` rejects names the field, and nothing is filed:

```console
$ grove ask add bidi-title.json
? 1
grove: ask rejected: title has a control, bidi or invisible character: one plain line
  try: grove ask add --help

$ grove ask add six-steps.json
? 1
grove: ask rejected: steps must hold 1 to 5 steps, not 6
  try: grove ask add --help

$ grove ask add manual.json
? 1
grove: ask rejected: steps[0].class must be one of read, local, push, sign, merge, host
  try: grove ask add --help

$ grove ask add command.json
? 1
grove: ask rejected: ends_when must be exactly one of {"ran": true}, {"item": ID} or {"file": PATH}: never a command
  try: grove ask add --help

$ grove ask add password.json
? 1
grove: ask rejected: steps[0].argv[2] looks like a secret (a URL with a password); grove stores no secrets, and asks are grove's state
  try: grove ask add --help

$ grove ask list
no open asks

$ grove ask status ask:testhost:2026-12-10-none
? 1
grove: no ask ask:testhost:2026-12-10-none
  try: grove ask list --all

```
