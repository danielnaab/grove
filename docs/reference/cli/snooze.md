---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §5 Snooze and dismiss, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
---

# grove snooze, dismiss and unhide

Hiding an item is a preference, never a fact: it changes nothing but grove's own state file.

- `grove snooze ITEM [DURATION]` hides an item until a time **or until its `rev` changes**, whichever comes first.
  DURATION is `Nh`, `Nd` or `Nw`; the default is `1d`.
- `grove dismiss ITEM` hides it **until its `rev` changes**, with no time limit: "I have seen this state".
- `grove unhide ITEM` shows it again.
- `grove inbox --all` lists hidden items too, each with how it is hidden (`hidden` in JSON: `how`, `until`, `rev`,
  `at`). `grove show` and `grove do` find hidden items as well.

An item's `rev` is a digest of the facts whose change makes it new (a branch's tip, a run's state), so a dismissed
branch comes back when a commit lands on it. An entry is dropped when it expires, when the item's `rev` changes,
and when a refresh whose source read fine no longer produces the item (it ended; if it comes back, it is new).
An item whose source could not be read stays hidden.

The state is `~/.local/state/grove/hidden.json` (`$XDG_STATE_HOME`), safe to delete. Writes take
`hidden.json.lock` and replace the file atomically, so two grove processes cannot lose each other's entries.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`.

```console
$ grove snooze 40c7
snoozed run.review 40c7fd until [..], or until it changes

$ grove inbox beta
housekeeping (grove inbox --tier housekeeping lists it)
  beta  1 unpushed · 1 dirty

nothing needs you · housekeeping: 2 in 1 repository · 1 hidden (grove inbox --all)

$ grove inbox beta --all
runs
  40c7fd  Review run  beta: pot run a1b2 in review, 2 commits (1 unsigned)  read
    next: cd ~/src/beta && pot review a1b2 --fetch
    hidden: snoozed until [..], or until it changes

housekeeping (grove inbox --tier housekeeping lists it)
  beta  1 unpushed · 1 dirty

1 needs you: 1 runs · housekeeping: 2 in 1 repository · 1 hidden

$ grove snooze 40c7 2w
snoozed run.review 40c7fd until [..], or until it changes

$ grove snooze 40c7 tomorrow
? 1
grove: a duration is Nh, Nd or Nw (such as 1d), not tomorrow
  try: grove snooze 40c7 1d

```

Dismissing holds until the item changes; `unhide` brings it back at once:

```console
$ grove dismiss 541a
dismissed run.stopped 541a0c until it changes (rev be951eeae0ae)

$ grove inbox alpha
nothing needs you (1 hidden: grove inbox --all)

$ grove unhide 541a
unhid run.stopped 541a0c

$ grove unhide 541a
run.stopped 541a0c is not hidden

$ grove inbox alpha
? 10
runs
  541a0c  Grant  alpha: pot run e5f6 stopped for a grant  sign
    next: cd ~/src/alpha && pot grant agent

1 needs you: 1 runs

```

## JSON

```console
$ grove snooze 40c7 12h --json
{
  "schema": "grove/1",
  "command": "snooze",
  "id": "run:testhost:a1b2:2026-11-20T09:00:00",
  "short": "40c7fd",
  "hidden": {
    "how": "snooze",
    "rev": "89815fcb827e",
    "until": "[..]",
    "at": "[..]"
  }
}

$ grove inbox beta --all --json
{
  "schema": "grove/1",
  "command": "inbox",
  "host": "testhost",
  "observed_at": "[..]",
  "items": [
    {
      "id": "run:testhost:a1b2:2026-11-20T09:00:00",
...
      "hidden": {
        "how": "snooze",
        "rev": "89815fcb827e",
        "until": "[..]",
        "at": "[..]"
      },
      "ends_when": "the run is fetched or discarded"
    },
...
  ],
  "hidden": {
    "snoozed": 1,
    "dismissed": 0,
    "scratch": 0
  },
  "summary": {
    "items": 3,
    "runs_here": 2,
    "elsewhere": 0,
    "needs_you": 1,
    "agents": 0,
    "housekeeping": 2
  },
...
}

```
