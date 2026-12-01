---
status: draft
sources:
  - grove inbox model (docs/concepts/inbox.md, grove#4), §1-§3 and §10, decided by Daniel 2026-12-01
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - pot's contracts/runs-1.md (runs/1) and tuteur's contracts/status-1.md (status/1)
---

# grove inbox

`grove inbox [ADDRESS] [--all] [--json]` lists what needs you, as **items**: one thing to look at or do, with the command that does
it (`next`). The inbox is derived from facts each time it runs; nothing marks an item done. An item ends when the
facts that produced it change (the branch is pushed, the run is fetched).

The inbox reads local sources, the host reports grove keeps, and the forges in `[forges]` ([`grove forge`](forge.md), whose transcript shows forge items; none are configured here):

| kind | from | one item per | next (class) |
|---|---|---|---|
| `git.unpushed` | git | branch ahead of its upstream, or with no upstream while the repository has a remote | `git -C PATH push` (push); with no upstream, `git -C PATH push -u REMOTE BRANCH` (push) |
| `git.behind` | git, as of the last fetch | clean branch behind its upstream, not ahead | `git -C PATH merge --ff-only @{u}` (local) |
| `git.dirty` | git | checkout with uncommitted changes | none: committing is yours |
| `run.review` | `pot runs --json` (runs/1) | pot run in `review` | `pot review ID --fetch` in its workspace (read) |
| `run.stopped` | `pot runs --json` (runs/1) | workspace whose newest run is a stop not granted since | pot's `fix`, when it is `pot grant …` (sign); otherwise its text (manual) |
| `pin.behind` | `tuteur status --json` (status/1), `flake.lock` | pin behind its provider's latest release, or off release (as `grove rollout`) | `tuteur upgrade …` or `nix flake update …` (local); a flake input that names its tag is manual |
| `host.step` | `~/.config/grove/activated/REPO` (this host), host reports (others) | host and config repository whose activated commit is not the repository's `HEAD` here | `hosts.HOST.after` as `sh -c` in the repository (host) |
| `host.report` | host reports | report not verified, or older than 2 days | on that host, `grove here --report`, signed and copied (manual) |
| `release.unreleased` | git (local tags, `origin/main` as of the last fetch, remote `agent/release-*`), `tuteur release verify --json` (release/1), the release conventions | repository with a signed `vX.Y.Z` tag and commits on `origin/main` after the latest, that no open landing plan names | `release.prepare` from grove.toml with `{repo}`, `{path}`, `{version}` filled in (push); without it, or with a release branch already prepared, manual |
| `plan.sign` | landing plans (`landing-plan/1`) under `release.plans`, at its checkout's `HEAD` | plan with no `ID.md.sig` beside it, not expired | `ssh-keygen -Y sign -f KEY -n landing-plan ID.md` (sign), then the lander's preflight `asst land --plan ID.md --dry-run --sign-tags --json` (read) |
| `plan.land` | landing plans, their `.sig` and the lander's `ID.outcome.json` | signed plan the lander has not landed in full; or an expired plan not landed | `asst land --plan ID.md --sign-tags` (merge); expired: ask the lead for a new plan (manual) |
| `pot.doctor` | `pot doctor --json` (doctor/1) here, and each host report | row `pot doctor` marks, on a host | pot's `fix`, or "run `pot doctor`" (manual) |
| `forge.pr` | forge facts (`grove forge`), from the cache when fresh | open pull request that is yours, an agent's (`agent/*`), or requests your review; a review request in a repository not checked out | `grove open . --pr N` in the checkout (read); not checked out: open its URL (manual) |
| `forge.ci` | forge facts | default branch whose CI is red | `grove open . --ci` in the checkout (read) |

A `release.unreleased` item's facts are the release conventions (a `CHANGELOG.md` section per tag, signed
`vX.Y.Z` tags, pot's `release.json`) and tuteur's check of the latest release: `latest`, `verified` (release/1),
`unreleased` (commits and `origin/main`), `conventions` (whether `CHANGELOG.md` at the latest tag has its section,
`vX.Y.Z` tags that are not signed, the version file `release.json` names), `prepared` (remote `agent/release-*`
branches) and `version`: the newest `CHANGELOG.md` section at `origin/main` above every version tag, else the patch
after the highest version tag (tags never move, so an unsigned `v1.2.0` makes it `1.2.1`). An open landing plan
that names the repository ends the item: the plan's items carry it from there.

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

A config repository's pull and bump are not host items: its checkout already gives `git.behind` and
`pin.behind` for the same facts. Another host's steps are shown with `where` naming that host and never run
here.

Items you [snoozed or dismissed](snooze.md) are left out and counted (`hidden` in JSON); `--all` lists them
too, each with how it is hidden. Items are grouped (`release`, `runs`, `repos`, then `hosts`), newest first within a
group. `grove inbox` runs nothing; [`grove do`](do.md) runs an item's steps.

Exit codes: **10** when any item is visible (a person has to decide; hidden items do not count), **3** when a
source could not be read (it wins over 10: the list may be missing items), 0 when nothing needs you.

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`, where
the `pot` stub prints the fixture's runs and `tuteur` prints its pins. Short handles of items whose id holds a
path change with the fixture's temporary directory, so they show as `[..]` here.

```console
$ grove inbox
? 10
release
  a16105  plan.sign           plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01        sign
    next: cd ~/records/landing/2026-11 && ssh-keygen -Y sign -f ~/keys/person.pub -n landing-plan 2026-11-30-tool-0.3.0.md
    next: cd ~/records/landing/2026-11 && asst land --plan 2026-11-30-tool-0.3.0.md --dry-run --sign-tags --json
  74675d  plan.land           plan 2026-11-29-site-1.0.1: stopped, 1 of 2 entries landed      merge
    next: cd ~/records/landing/2026-11 && asst land --plan 2026-11-29-site-1.0.1.md --sign-tags
  105d60  release.unreleased  kit: 1 unreleased commit since v1.1.0                           push
    next: cd ~/src/kit && pot dispatch release-prepare -- git.example.org/daniel/kit 1.2.1
  cdec8b  plan.land           plan 2026-11-01-alpha: expired 2026-11-02, not landed           manual
    next: ask the lead for a new plan from the remaining entries
    not here: a step is for a person to do

runs
  40c7fd  run.review          beta: pot run a1b2 in review, 2 commits (1 unsigned)            read
    next: cd ~/src/beta && pot review a1b2 --fetch
  541a0c  run.stopped         alpha: pot run e5f6 stopped for a grant                         sign
    next: cd ~/src/alpha && pot grant agent

repos
  [..]  git.behind          gamma: main 1 behind origin/main                                local
    next: git -C ~/src/gamma merge --ff-only @{u}
    not here: gamma is production on testhost: observed only
  [..]  git.unpushed        beta: main 2 ahead of origin/main                               push
    next: git -C ~/src/beta push
  [..]  git.unpushed        epsilon: main has no upstream                                   push
    next: git -C ~/src/epsilon push -u origin main
  [..]  git.unpushed        gamma (~/src/worktrees/gamma/feature): feature has no upstream  push
    next: git -C ~/src/worktrees/gamma/feature push -u origin feature
    not here: gamma is production on testhost: observed only
  [..]  git.dirty           beta: 1 modified, 1 untracked                                   none
  [..]  pin.behind          app: pattern kit v1.0.0, latest v1.1.0                          local
    next: tuteur upgrade -C ~/src/app kit@v1.1.0

hosts
  88bf10  pot.doctor          mac: pot doctor marks credential api.example                    manual
    next: on mac: chmod 600 /Users/u/token
    not here: it runs on mac; grove shows it and never runs it here
  [..]  host.step           mac: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'sudo darwin-rebuild switch --flake ~/.workstation'
    not here: it runs on mac; grove shows it and never runs it here
  [..]  host.step           testhost: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'home-manager switch --flake ~/.workstation'
  b96fbe  host.report         mac: report from 2026-11-01, older than 2 days                  manual
    next: on mac: grove here --report, signed and copied here (see the setup guide)
    not here: it runs on mac; grove shows it and never runs it here
  92240f  host.report         old-mac: report not verified                                    manual
    next: on old-mac: grove here --report, signed and copied here (see the setup guide)
    not here: it runs on old-mac; grove shows it and never runs it here

17 items: 4 release, 2 runs, 6 repos, 5 hosts; 7 cannot run here

```

## One repository, or a group

`grove inbox ADDRESS` lists only the items about the repositories an [address](../../concepts/repositories.md#addresses)
names: a name, `owner/name`, a path, `.` or `@group`. Items about no repository (a host's report) are left out.

```console
$ grove inbox beta
? 10
runs
  40c7fd  run.review    beta: pot run a1b2 in review, 2 commits (1 unsigned)  read
    next: cd ~/src/beta && pot review a1b2 --fetch

repos
  [..]  git.unpushed  beta: main 2 ahead of origin/main                     push
    next: git -C ~/src/beta push
  [..]  git.dirty     beta: 1 modified, 1 untracked                         none

3 items: 1 runs, 2 repos

$ grove inbox .workstation
? 10
hosts
  [..]  host.step  mac: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'sudo darwin-rebuild switch --flake ~/.workstation'
    not here: it runs on mac; grove shows it and never runs it here
  [..]  host.step  testhost: switch .workstation, activated [..], HEAD [..]  host
    next: cd ~/.workstation && sh -c 'home-manager switch --flake ~/.workstation'

2 items: 2 hosts; 1 cannot run here

$ grove inbox delta
nothing needs you

$ grove inbox zeta
? 1
grove: no repository named zeta
  try: grove ls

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
      "group": "release",
      "title": "plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01",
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
            "asst",
            "land",
...
  "summary": {
    "items": 17,
    "runs_here": 9,
    "elsewhere": 4
  },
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
    }
  }
}

```
