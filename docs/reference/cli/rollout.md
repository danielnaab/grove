---
status: draft
sources:
  - grove design record (potting-shed, 2026-11-19-grove-design/design.md), §1 "The convergence view", §3, §4 "Host reports", §8 G1
  - tests/fixtures/README.md, "The estate" (the world these transcripts run in)
  - tuteur's contracts/release-1.md (tuteur 0.3.1) and pot's contracts/doctor-1.md (pot 0.7.0)
---

# grove rollout

`grove rollout [PROVIDER] [--json]` is the convergence view: for each provider, its latest release against every
pin of it, in every repository and on every host. It is derived each time from git and host reports, never
stored, and it changes nothing.

- **A provider** is a repository grove finds with at least one **signed** release tag `vMAJOR.MINOR.PATCH`. Its
  latest release is the highest such tag, read from the checkout's own tags (`git sync` brings new ones in; grove
  does not ask the network). A tag with no signature, or with a suffix (`v1.2.0-rc.1`), is not a release. grove
  checks that a signature is there, not whose it is: verifying it is the provider tool's job.
- **A consumer** pins a provider in one of two ways, both read from the main checkout:
  - a tuteur pattern or tuteur itself, from `tuteur status --json` (`status/1`);
  - a flake input, from `flake.lock` at `HEAD` (the root's direct inputs).
- **A host** pins what its config repository pinned at the commit it activated: the repositories named in
  `hosts.HOST.after`. For this host grove reads the commit from `~/.config/grove/activated/REPO`, which the
  host's config writes at activation. Other hosts send reports (see [`grove here`](here.md)).
- A pin and a provider are matched by URL: any remote of the provider's checkout, or an `aliases` entry in
  grove.toml (for a mirror). grove never guesses an identity.
- **The latest release, checked**: grove asks `tuteur release verify -C PROVIDER --json TAG` (tuteur's
  `release/1`, from tuteur 0.3.1) whose signature the tag carries (a principal of the release branch's
  `.forgejo/allowed_signers`), whether the release branch contains it, and whether each remote has the same tag.
  The `release:` line gives tuteur's result, and the reason for each fact that did not pass. With no tuteur on
  `PATH`, or a tuteur older than 0.3.1, the releases are unknown, said once at the end: still a result, not an
  error, and the exit code is unchanged.
- **Each host's pot**, from its report (or `pot doctor --json` for this host): the pot version its root was built
  with, whether pot is on, and the backend `pot CMD` runs under. A report from grove 0.2.0 has none.

| state | meaning |
|---|---|
| `current` | at the latest release |
| `behind` | at an older release. `next` is the command that moves it, and the host it runs on |
| `off release` | at a commit or tag that is not a signed release |

These transcripts run in the [estate](../../../tests/fixtures/README.md#the-estate), on host `testhost`, which
activated an older commit of `~/.workstation` than its `HEAD`.

```console
$ grove rollout
kit v1.1.0  ~/src/kit
  release: pass (signed by fixture@person, on main, on every remote)
  CONSUMER  VIA          PIN     STATE
  app       pattern kit  v1.0.0  behind
    next: tuteur upgrade -C ~/src/app kit@v1.1.0
  site      pattern kit  v1.1.0  current

tool v0.2.0  ~/src/tool
  release: unknown (signature: no signers file: no --signers, and no .forgejo/allowed_signers on the release branch; mirrors: origin: git ls-remote failed)
  CONSUMER       VIA                             PIN     STATE
  .workstation   flake input tool                v0.2.0  current
  host mac       activated .workstation [..]  v0.1.0  behind, as of [..]
    next on mac: sudo darwin-rebuild switch --flake ~/.workstation
  host testhost  activated .workstation [..]  v0.1.0  behind
    next on testhost: home-manager switch --flake ~/.workstation

2 providers: 0 converged, 3 pins behind
host mac: pot 0.6.0, on, runs under bubblewrap, pot doctor marks a row, as of [..]
host testhost: pot 0.7.0, on, runs under bubblewrap
? host old-mac: report not verified: grove/allowed_signers has no key for old-mac, as of [..]

```

site pins kit through a mirror URL, which `aliases.kit` in grove.toml names. site's other pattern, `lib`, comes
from a repository grove has no checkout of, so it is not in the view. kit's `v1.2.0` is not signed, so v1.1.0 is
kit's latest release.

One provider:

```console
$ grove rollout kit
kit v1.1.0  ~/src/kit
  release: pass (signed by fixture@person, on main, on every remote)
  CONSUMER  VIA          PIN     STATE
  app       pattern kit  v1.0.0  behind
    next: tuteur upgrade -C ~/src/app kit@v1.1.0
  site      pattern kit  v1.1.0  current

1 provider: 0 converged, 1 pin behind
host mac: pot 0.6.0, on, runs under bubblewrap, pot doctor marks a row, as of [..]
host testhost: pot 0.7.0, on, runs under bubblewrap
? host old-mac: report not verified: grove/allowed_signers has no key for old-mac, as of [..]

$ grove rollout alpha
? 1
grove: alpha has no signed release tag (vMAJOR.MINOR.PATCH)
  try: git -C ~/src/alpha tag -l 'v*'

```

## JSON

Each pin row is a fact (`source`, `observed_at`). A host row's `observed_at` is when its report was made.

```console
$ grove rollout kit --json
{
  "schema": "grove/1",
  "command": "rollout",
  "providers": [
    {
      "name": "kit",
      "path": "[HOME]/src/kit",
      "latest": {
        "tag": "v1.1.0",
        "commit": "7e488c6aaf379510bd46e9bebcb55c693a8b5db8"
      },
      "release": {
        "value": {
          "tag": "v1.1.0",
          "result": "pass",
          "signature": {
            "status": "pass",
            "principal": "fixture@person",
            "class": "person"
          },
          "branch": {
            "status": "pass",
            "name": "main"
          },
          "mirrors": {
            "status": "pass",
            "remotes": [
              {
                "name": "origin",
                "status": "pass"
              }
            ]
          }
        },
        "source": "tuteur release verify",
        "observed_at": "[..]"
      },
      "consumers": [
        {
          "consumer": "app",
          "kind": "repo",
          "path": "[HOME]/src/app",
          "via": "pattern kit",
          "pin": {
            "tag": "v1.0.0",
            "commit": "318e955996763dc775269ea3e3a3ffec859739ca"
          },
          "state": "behind",
          "next": "tuteur upgrade -C [HOME]/src/app kit@v1.1.0",
          "where": "testhost",
          "source": "tuteur",
          "observed_at": "[..]"
        },
        {
          "consumer": "site",
          "kind": "repo",
          "path": "[HOME]/src/site",
          "via": "pattern kit",
          "pin": {
            "tag": "v1.1.0",
            "commit": "7e488c6aaf379510bd46e9bebcb55c693a8b5db8"
          },
          "state": "current",
          "source": "tuteur",
          "observed_at": "[..]"
        }
      ]
    }
  ],
  "hosts": [
    {
      "host": "mac",
      "pot": {
        "version": "0.6.0",
        "root": {
          "name": "home-manager",
          "manifest": "/nix/store/0000000000000000000000000000000-pot-root-home-manager.json"
        },
        "active": true,
        "ok": false,
        "runs_under": "bubblewrap",
        "backends": [
          {
            "name": "seatbelt",
            "works": true,
            "selected": true
          }
        ],
        "marks": [
          {
            "check": "bindings/credential/api.example",
            "text": "credential api.example: file /Users/u/token (present, 0644: others can read it; chmod 600 it)",
            "fix": "chmod 600 /Users/u/token"
          }
        ],
        "source": "pot doctor --json",
        "observed_at": "2026-11-01T12:00:00Z"
      },
      "source": "report",
      "observed_at": "2026-11-01T12:00:00Z"
    },
    {
      "host": "old-mac",
      "unknown": "report not verified: grove/allowed_signers has no key for old-mac",
      "source": "report",
      "observed_at": "2026-11-01T12:00:00Z"
    },
    {
      "host": "testhost",
      "pot": {
        "version": "0.7.0",
        "root": {
          "name": "home-manager",
          "manifest": "/nix/store/0c5x1d8l8qd2v6b0v7r8m4kq9l3n2y1a-pot-root-home-manager.json"
        },
        "active": true,
        "ok": true,
        "runs_under": "bubblewrap",
        "backends": [
          {
            "name": "bubblewrap",
            "works": true,
            "selected": true
          },
          {
            "name": "container",
            "works": false,
            "selected": false
          }
        ],
        "source": "pot doctor --json",
        "observed_at": "[..]"
      },
      "source": "[HOME]/.config/grove/activated/.workstation",
      "observed_at": "[..]"
    }
  ],
  "summary": {
    "providers": 1,
    "converged": 0,
    "behind": 1,
    "off_release": 0
  },
  "sources": {
    "tuteur": {
      "state": "ok"
    },
    "release": {
      "state": "ok"
    }
  }
}

```
