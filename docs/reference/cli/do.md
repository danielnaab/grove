---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §4 Actions and §6 The action log, decided by Daniel 2026-12-01 (Decisions 1 and 2)
  - AGENTS.md, Hard rules ("Reads never change a repository; only grove do acts", "A person starts every action")
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - "Read your writes (docs/concepts/inbox.md §18), agreed by Daniel 2026-12-08"
  - "Re-read after grove do (docs/concepts/tiers.md §5, D16), accepted by Daniel 2026-12-12"
---

# grove do

`grove do ITEM… [--rev REV] [--show] [--execute] [--alt KEY] [--json]` runs [inbox](inbox.md) items' `next` steps **on this
host, as you**: each step's argv, exactly as shown, in its `cwd`, with your environment and the terminal attached.
It is the only grove command that changes anything. ITEM is a full id or a unique prefix of 4 or more hex digits
of its `short`.

1. **Re-derive.** grove reads the inbox afresh. An item that has ended is not found (exit 1). With `--rev`, an
   item whose `rev` changed since is shown with both revs and not run (exit 10).
2. **May it run here?** Not when it is another host's (shown, never run here), a step is for a person to do
   (`manual`), a step changes a production repository of this host, or grove is inside a pot run (`POT_POLICY`
   is set: grove refuses, exit 1). Otherwise it prints the steps and the reason, and exits 10.
3. **Show.** grove always prints the host, the class and each step before anything runs. `--show` stops here.
4. **Confirm by class.**

   | class | at a terminal | without one |
   |---|---|---|
   | `read`, `local` | runs at once | prints the action and exits 10; runs with `--execute` |
   | `push`, `sign`, `merge`, `host` | asks; only a fresh `y` runs it, anything else declines (exit 10) | never runs (exit 10) |

   A stopped run's `pot grant` is class `sign`: it grants in your name, so it never runs on one key. An
   [ask](ask.md)'s steps are at least `push` whatever the ask declares, and `grove do` shows each argument on a line
   of its own; before each step it checks that the ask is still on file as shown (same rev, not closed or expired).

   Under an agent marker (`CLAUDECODE`, `CODEX_SANDBOX`, `POT` or `POT_POLICY` set) a confirm class never runs
   (exit 10), tty or not: a guard against an agent answering, not a boundary.
   Several ITEMs run together only when every one is `read` or `local`, or every one is a pull request's Land or
   Merge (`--alt land`, `--alt merge`, or Land or Merge as its `next`): one `y` runs them all, one push or merge
   each, and each is re-derived just before its steps (one that changed is skipped and reported). Any other item
   runs alone. A merging item is re-read past the forge cache before it is shown, and its dialog has a `merges`
   block ([Merge](merge.md)).
5. **Run** the steps in order, stopping at the first that fails. Each step's start and end are appended to the
   [action log](log.md); its output is not kept.
6. **Read your writes, then re-derive** and say whether the item ended. First grove reads again what the steps
   touched: the forge facts of the item's repository (and of each repository a landing plan names) are refreshed
   past the forge cache's 5 minutes, for those repositories alone, so a pull request a step merged or landed is no
   longer listed as open. Then it derives the inbox again and updates the [saved inbox](inbox.md#the-saved-inbox)
   with what it read of those repositories: an item that ended leaves it, and one that changed is replaced, so Rex's
   picker shows the new state at once. The rest of the saved inbox is left as it was.

   After a step that merges or lands a pull request exits 0 (a pull request's Merge, Land or Land and tag, as
   `next` or `--alt`; a landing plan's Land, for each of its `merge` entries), grove also reads that pull request
   by number, past the cache ([tiers](../../concepts/tiers.md) §5). Read closed, it is recorded in the forge cache;
   a merged one's record outranks an open list the forge sent before it (GitHub's 304 included), so the item ends
   at once here, in the saved inbox and in every later read of the cache, until a list fetched after it decides
   again, for a day at most (one closed unmerged can be reopened, so only a list ends it). A
   landed pull request the forge still has open is read at most twice more, 1 s and then 2 s later; if it is still
   open, grove says so, and the saved inbox keeps the item, marked **done N ago · confirming**:

   ```text
   landed; the forge has not marked it merged yet: grove show 3f2a9c
   ```

   When that read fails, nothing is recorded, the item stays marked the same way, and grove says why:

   ```text
   could not read daniel/alpha#4 again (forge error (500)): it stays in the inbox, done and confirming
     try: grove forge --refresh
   ```

   Read closed but not recorded (another grove held the forge cache's lock past the deadline), it says `read
   daniel/alpha#4 closed but could not record it (…)`, with the same `try:`.

   Only the saved inbox (Rex's picker, `grove inbox --cached`) shows that mark after a still-open or failed re-read.
   The dashboard and a live `grove inbox` derive the item from the forge facts the re-read refreshed, which are
   newer than the step, so they show it without the mark; marking it there needs a change to how the mark is
   judged, left for later.

   The steps' own exit still decides `grove do`'s. While another grove's refresh holds the forge cache's lock,
   grove waits for it, and takes its facts only when that refresh started after the steps ended; otherwise it reads
   the repositories itself: reading your writes needs a read that began after the write.

Exit codes: **0** every step exited 0 (or `--show`); **1** nothing ran (an unknown or ended item, inside pot), or
a step failed: grove names it; a step's own exit code is never passed through, so pot's 125 inside a step is 1;
**3** several items, some ran and some failed; **10** a person has to decide (no terminal, declined, another
host's, manual, production, `--rev` changed).

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`, without
a terminal. The `pot` stub's `pot review ID --fetch` only says what it would fetch, so the run stays in review.

Without a terminal, a `read` item prints what it would run and asks for `--execute`:

```console
$ grove do 40c7
? 10
run.review  40c7fd  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  on testhost, class read
  1  cd ~/src/beta && pot review a1b2 --fetch
not run: no terminal; read and local steps run without one only with --execute
  try: grove do 40c7fd --execute

$ grove do 40c7 --show
run.review  40c7fd  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  on testhost, class read
  1  cd ~/src/beta && pot review a1b2 --fetch

$ grove do 40c7 --execute
run.review  40c7fd  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  on testhost, class read
  1  cd ~/src/beta && pot review a1b2 --fetch
step 1 of 1: pot review a1b2 --fetch
pot (fixture): fetched run a1b2
step 1 of 1: exit 0
still in the inbox: grove show 40c7fd

```

`--alt KEY` runs one of the item's alternatives instead of its `next`: the other things to do with it, from the
commands of the tool that owns it, which [`grove show`](show.md) lists under `also` and the dashboard's `.` menu
offers (a run in review: pot's `show`, `log` and `discard`). The alternative is confirmed by its own class, by the
same rules, and logged as the item's action:

```console
$ grove do 40c7 --alt discard --show
run.review  40c7fd  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  on testhost, class local
  alternative discard: Discard run
  1  cd ~/src/beta && pot review a1b2 --discard

$ grove do 40c7 --alt accept
? 1
grove: 40c7fd has no alternative accept (its alternatives: show, log, discard)
  try: grove show 40c7fd

```

`--execute` never runs a confirm class. alpha's stopped run offers `pot grant` (class `sign`), and testhost's
switch is class `host`:

```console
$ grove do 541a --execute
? 10
run.stopped  541a0c  alpha: pot run e5f6 stopped for a grant
  on testhost, class sign
  1  cd ~/src/alpha && pot grant agent
not run: sign steps need a fresh y at a terminal, and never run without one

$ grove do host:testhost:switch:.workstation --execute
? 10
host.step  [..]  testhost: switch .workstation, activated [..], HEAD [..]
  on testhost, class host
  1  cd ~/.workstation && sh -c 'home-manager switch --flake ~/.workstation'
not run: host steps need a fresh y at a terminal, and never run without one

```

A landing plan is signed only on a fresh `y` too. grove shows what it signs: the file, its SHA-256, whether it
is the plan committed at `HEAD`, the namespace, the key's path (`git config user.signingkey`; grove never reads
the key) and the plan's entries. Immediately before `ssh-keygen` runs, grove reads the file again and signs
nothing (exit 1) unless it still has that SHA-256 and still equals its `HEAD` blob. The lander's dry run then
verifies the new signature:

```console
$ grove do a161 --execute
? 10
plan.sign  a16105  plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01
  on testhost, class sign
  1  cd ~/records/landing/2026-11 && ssh-keygen -Y sign -f ~/keys/person.pub -n landing-plan 2026-11-30-tool-0.3.0.md
  2  cd ~/records/landing/2026-11 && asst land --plan 2026-11-30-tool-0.3.0.md --dry-run --sign-tags --json
  signs  ~/records/landing/2026-11/2026-11-30-tool-0.3.0.md
         sha256 1267b33689860d6a572b9a29f6147db3c0890dde56f30941a360f5a142b3061c, the plan at HEAD
         namespace landing-plan, key ~/keys/person.pub
         merge git.example.org/daniel/tool#3 main -> aaaaaaaaaaaa
         tag git.example.org/daniel/tool v9.9.9 at aaaaaaaaaaaa
not run: sign steps need a fresh y at a terminal, and never run without one

```

Another host's item, and a manual one, are shown and never run:

```console
$ grove do host:mac:switch:.workstation --execute
? 10
host.step  [..]  mac: switch .workstation, activated [..], HEAD [..]
  on mac, class host
  1  cd ~/.workstation && sh -c 'sudo darwin-rebuild switch --flake ~/.workstation'
not run: it runs on mac; grove shows it and never runs it here

$ grove do report:old-mac
? 10
host.report  92240f  old-mac: report not verified
  on old-mac, class manual
  1  on old-mac: grove here --report, signed and copied here (see the setup guide)
not run: it runs on old-mac; grove shows it and never runs it here

```

`--rev` guards against acting on a state you did not see; an item that has ended is not found:

```console
$ grove do 40c7 --rev 000000000000 --execute
? 10
run.review  40c7fd  beta: pot run a1b2 in review, 2 commits (1 unsigned)
  on testhost, class read
  1  cd ~/src/beta && pot review a1b2 --fetch
not run: it changed since rev 000000000000; it is now rev 89815fcb827e
  try: grove show 40c7fd

$ grove do run:testhost:ffff:2026-11-01T00:00:00
? 1
grove: no item run:testhost:ffff:2026-11-01T00:00:00 in the inbox (it may have ended)
  try: grove inbox

```

## JSON

`--json` prints the results; the steps' own output goes to stderr (shown first here), so stdout stays one JSON
document. A result whose steps merged or landed pull requests adds `reread`, one entry per pull request: `{"pull":
"HOST/OWNER/NAME#N", "state": "closed", "merged": true, "observed_at": …}`, or `{"pull": …, "unknown": WHY}` when it
could not be read. A pull request read closed but not recorded has `state` and `merged` beside `unknown`.

```console
$ grove do 40c7 --execute --json
pot (fixture): fetched run a1b2
{
  "schema": "grove/1",
  "command": "do",
  "host": "testhost",
  "results": [
    {
      "id": "run:testhost:a1b2:2026-11-20T09:00:00",
      "short": "40c7fd",
      "rev": "89815fcb827e",
      "class": "read",
      "ran": true,
      "confirmed": "--execute",
      "steps": [
        {
          "argv": [
            "pot",
            "review",
            "a1b2",
            "--fetch"
          ],
          "cwd": "[HOME]/src/beta",
          "exit": 0
        }
      ],
      "why_not": null,
      "ended": false
    }
  ]
}

```
