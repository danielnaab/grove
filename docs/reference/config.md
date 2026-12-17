---
status: draft
sources:
  - grove design record, "Config" (quoted in the G0 brief, 2026-11-21)
  - grove inbox note (docs/concepts/inbox.md), Decisions 3 and 5 (Daniel, 2026-12-01): release.prepare, release.plans
  - "G2.1 UX pass, slice 3: color by role, [theme], NO_COLOR (Daniel, 2026-12-01; docs/concepts/inbox.md §15)"
  - "Gruvbox values: the palette header of ~/.workstation/modules/shell-enhancements.nix"
  - "sources.timeout: a tuteur status hung for minutes on platform-vm (2026-12-07, git remote-https to github);
    Daniel asked for a per-call timeout that kills the process group"
  - "watch.interval: grove watch's full reads every 5 minutes, configurable (Daniel, 2026-12-08)"
  - "inbox.upgrade_branches: Daniel, 2026-12-17: grove is public, so its code names only the upgrade branch a public family tool documents (tuteur's patterns/upgrade); other upgrade bots' branches are config, and fold no pins (tiers note §2.4)"
  - "hosts.HOST.runners: grove reserved-steps note (docs/concepts/reserved-steps.md) §2.4, Decision 6 (Daniel, 2026-12-09)"
---

# grove.toml

Location: `~/.workstation/grove/grove.toml`, read with `git -C ~/.workstation show HEAD:grove/grove.toml`, never
from the working tree. Unknown keys are errors.

| key | type | meaning |
|---|---|---|
| `version` | integer, required | must be `1` |
| `discover.scan` | list of globs | directories that may be checkouts. `~` means your home. Default: `["~/src/*", "~/src/worktrees/*/*"]` |
| `discover.ignore` | list of globs | matches are never shown |
| `tags.NAME` | list of addresses | defines the group `@NAME`. It may not be named `dirty`, `unpushed` or `behind` |
| `hosts.HOST.production` | list of addresses | on host HOST, these repositories are observed only and never fetched. HOST is the machine's hostname (`GROVE_HOST` overrides it) |
| `hosts.HOST.after.ADDRESS` | string (a command) | ADDRESS configures HOST, and the command activates it there. `grove here` and `grove rollout` print it when HOST is behind |
| `hosts.HOST.runners.NAME.status` | string (a file's path, absolute or `~/…`) | a pot runner on HOST (NAME is its user, `[a-z0-9][a-z0-9-]*`) publishes its status there, as `pot-runner-status/1` (homelab's contract): see [Runners](#runners) |
| `aliases.ADDRESS` | list of URLs | other URLs that name the repository at ADDRESS (a mirror), so pins of them match it in `grove rollout` |
| `release.prepare` | list of strings (an argv) | what prepares a release of a repository with unreleased commits: the `next` of its `release.unreleased` item, class `push`, run in its checkout. grove fills `{repo}` (its identity, `host/owner/name`), `{path}` (its checkout) and `{version}` (`X.Y.Z`, see [inbox](cli/inbox.md)). Without it, that item's step is manual |
| `release.plans` | string (a directory, `~` allowed) | where landing plans (`landing-plan/1`) live, inside a git checkout; grove reads them from that checkout's `HEAD` tree, and their `.sig` and `.outcome.json` beside them. A prepared release's Write plan writes its plan to `DIR/YYYY-MM` |
| `forges.NAME.kind` | `"forgejo"` or `"github"`, required | the API grove reads the forge with ([forge](../concepts/forge.md)) |
| `forges.NAME.url` | string, required | the forge's web URL, `https://HOST[:PORT]` (`http://` only for a loopback address). Its host names the forge in ids (`git.example.org/daniel/notes`). Forgejo's API is `URL/api/v1`; GitHub's is `https://api.github.com` for `github.com`, else `URL/api/v3` |
| `forges.NAME.hosts` | list of host names | other hosts the forge's remotes use (`platform-vm` for SSH on the LAN). A remote on one of them is rewritten to `url`, in `grove ls`, `grove open` and the inbox's ids |
| `forges.NAME.owners` | list of owners, required | only repositories of these owners are read; no wildcard. Review requests in other owners' repositories are dropped |
| `forges.NAME.skip` | list of addresses | repositories never read: `@tag`, a name, or `owner/name` |
| `theme.ROLE`, `theme.class.CLASS` | string (a paint) | the dashboard's colors, by role: see [Theme](#theme) |
| `forges.NAME.credential` | list of strings (an argv) | the command that prints a **read** credential, run without a shell (`~` expanded), stdin closed, 10 seconds, once per refresh: `["gh", "auth", "token"]`, `["cat", "~/.config/grove-forge/forgejo"]`. Its first line is held in memory and sent only in the `Authorization` header to the forge's API over HTTPS; it is never printed, logged or cached. Without it, or when the program is not installed, forge facts are unknown and the exit code stays 0. The key is not `token_command`: the secret scan rejects any key whose name contains `token` |
| `sources.timeout` | integer, 1 to 600 | seconds one run of a tool grove reads may take: `tuteur status` (or `graft status`), `tuteur release verify` and `release check`, `pot runs`, `pot doctor`. Default `20`. Past it, grove kills the run with everything it started (its process group: a `git remote-https` waiting on the network too), and the source is `failed` with `TOOL did not finish in Ns`, so the command exits 3 (partial). git, the forge client (its own timeouts) and the steps `grove do` runs are not bound by it |
| `inbox.upgrade_branches` | list of branch names | other upgrade bots' head branches, beside tuteur's `patterns/upgrade` (built in): an open pull request from one is an upgrade, for agents, and folds no pins. See [Upgrade bots](#upgrade-bots) |
| `watch.interval` | integer, 5 to 86400 | seconds between [`grove watch`](cli/watch.md)'s full reads. Default `300`. Between them it looks at the saved inbox about every 30 seconds; `grove watch --interval` overrides it |

A forge grove reads, as committed (the credential is a command, never a value):

```toml
[forges.forgejo]
kind = "forgejo"
url = "https://git.example.org"
hosts = ["platform-vm"]
owners = ["daniel"]
credential = ["cat", "~/.config/grove-forge/forgejo"]

[forges.github]
kind = "github"
url = "https://github.com"
owners = ["danielnaab"]
credential = ["gh", "auth", "token"]
```

## Runners

A pot runner keeps its runs and grants in its own home, which nobody else can read; its host publishes a status file
instead (homelab's `pot-runner-status/1`, written every 5 minutes by a root service). grove reads the runners under
`hosts.HOST` for the host it runs on, and no others:

```toml
[hosts.platform-vm.runners.pot-runner]
status = "/var/lib/pot-runner-status/status.json"
```

Each repository whose runner stopped for a grant is a `runner.stopped` item (see [runner.md](cli/runner.md)). Its URL
is matched to your checkout by its canonical identity, so the host the runner's jobs check out from must be one of a
forge's `hosts`, with its port when the URL has one (`"192.168.1.51:9001"` for `http://192.168.1.51:9001/…`).

grove trusts only a status that root alone could have written: a regular file (not a symlink), **owned by root**,
that neither its group nor others may write. That holds for a `~/…` path too: a file in your home must still be
root-owned and mode `0644` or stricter. A status file that is missing, untrusted, unparsable, more than an hour old,
or more than 5 minutes ahead of this host's clock makes the inbox's `runner` source unknown (exit 3), with the reason.

## Theme

The dashboard colors a few roles, sparingly; everything else is the terminal's own text color. By default each role
is one of the terminal's **16 ANSI colors**, so grove looks like the rest of the terminal under whatever theme it
has (Gruvbox, Solarized, a light theme). `[theme]` changes any role:

| role | default | what it paints |
|---|---|---|
| `failure` | `red` | red CI (`CI failure`, the ✗ mark before a pull request's or branch's title), ✗ in the history, a failed action in the history pane, a refresh that failed |
| `warning` | `yellow` | `CI pending` (the • mark), a source grove could not read (`? pins: …`), `not run: …` |
| `ok` | `green` | green CI (`CI success`, the ✓ mark), ✓ in the history |
| `dim` | `dim` | a pull request without CI (the · mark), housekeeping lines, hidden items, the ages in the title, hints, the key bar's words |
| `accent` | `cyan bold` | `grove` in the title, the group headings, the key bar's keys |
| `selection` | `reverse` | the selected row (the `▸` marker is there too). Reversed, the row is one solid bar: its colored parts (CI mark, marker, class tag) drop their colors there. With a background (`on COLOR`) they keep them |
| `class.read`, `class.local` | `blue` | the class tag at the right edge of a row, the class in the detail pane and the menu |
| `class.push`, `class.host` | `yellow` | the same, and the border of their confirm dialog |
| `class.sign` | `magenta` | the same |
| `class.merge` | `magenta bold` | the same |
| `class.manual` | `cyan` | the same: a step for you to do by hand |

A **paint** is a few words, in any order:

- a foreground color: `default` (the terminal's), `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`,
  `white`, `bright-NAME` (`bright-red`, …), or `#rrggbb` (an exact color, sent as truecolor: the terminal must
  support it, as iTerm2, kitty, WezTerm and tmux with `Tc` do);
- `on COLOR`: a background color;
- modifiers: `bold`, `dim`, `italic`, `underline`, `reverse`;
- or `plain` alone: no style at all.

A key that is not a role or a class and a word that is not a color or a modifier are errors, with their line, in
`grove config check` and in every command (like any other key). The theme is read with the rest of grove.toml, so
a committed change shows on the dashboard's next refresh.

```toml
[theme]
failure = "bright-red bold"
selection = "on #3c3836"
class.sign = "magenta bold"
```

**Exact colors.** The ANSI defaults already follow the terminal's palette. For the same colors under any terminal
theme, give hex values; these are Gruvbox Dark's, as `~/.workstation` sets them for iTerm2, fzf and starship
(`#3c3836` is Gruvbox's `bg1`, which that file's header does not list):

```toml
[theme]
failure = "#fb4934 bold"
warning = "#fabd2f"
ok = "#b8bb26"
dim = "dim"
accent = "#8ec07c bold"
selection = "#ebdbb2 on #3c3836"
class.read = "#83a598"
class.local = "#83a598"
class.push = "#fabd2f"
class.host = "#d3869b"
class.sign = "#fe8019"
class.merge = "#fe8019 bold"
class.manual = "#8ec07c"
```

**No color.** With `NO_COLOR` set to anything but the empty string ([no-color.org](https://no-color.org)), or
`TERM=dumb`, the dashboard draws no color at all and ignores `[theme]`: headings are bold, hints dim, the selected
row reversed and marked `▸`, and the text is exactly the same. The CLI's output (`grove inbox`, `grove show`, …) has
no color.

Beside grove.toml, `grove/allowed_signers` (an `ssh-keygen` allowed signers file, read from `HEAD`) lists the
keys that sign host reports, one principal per host name, namespace `grove-report`
([setup](../guides/setup.md#host-reports)).

## Upgrade bots

An upgrade bot's pull request is an inbox item for agents whoever opened it ([tiers note](../concepts/tiers.md)
§2.4). grove knows one bot's branch by itself, tuteur's `patterns/upgrade`, which tuteur's upgrade workflow
documents; under it, the repository's behind, tagged pattern and tuteur pins fold. Name any other bot's branches
in `[inbox]`:

```toml
[inbox]
upgrade_branches = ["example-kit/upgrade", "deps/weekly"]
```

A pull request whose head is exactly one of them is an upgrade too (`pull.upgrade`, `grove forge` notes
`upgrade`), in the agents tier, with its merge yours as an upgrade bot's; it folds no pins, which are tuteur's to
move. The list adds to the built-in branch, and does not replace it. Each value must be a branch name as git
writes it (no spaces, `~`, `^`, `:`, `?`, `*`, `[`, `\`, `..`, `@{`, …); `patterns/upgrade` (built in) and an
agent's branch (`agent/*`) are errors. Without the key, only tuteur's branch is an upgrade.

## Secrets

`grove config check`, and every command that loads the config, refuses a grove.toml that looks like it contains
a secret. It reports the file, line, key and rule, and never the value. Rules:

- a key whose name contains `token`, `secret`, `password`, `passwd`, `api_key`, `apikey` or `private_key`
- a URL with a password (`https://user:pass@host/...`)
- a PEM header (`-----BEGIN`) or a known credential prefix
- a long random-looking string that is not a path or glob

## Environment

| variable | effect |
|---|---|
| `GROVE_HOST` | the host name used for `hosts.HOST` (default: the machine's hostname) |
| `XDG_STATE_HOME` | state goes in `$XDG_STATE_HOME/grove` (default `~/.local/state/grove`); other hosts' reports in its `hosts/`, the forge cache in its `forge/` (`0700`, files `0600`) |
| `POT_POLICY` | set inside a pot run: grove runs no credential command and reads no forge cache (forge facts are unknown), and `grove do` refuses |
| `XDG_CONFIG_HOME` | this host's activated commits are read from `$XDG_CONFIG_HOME/grove/activated/` (default `~/.config`) |
| `BROWSER` | used by `grove open` before `xdg-open` or `open` |
| `NO_COLOR` | any non-empty value: no color, even on a terminal; the dashboard ignores `[theme]` ([Theme](#theme)) |
| `TERM` | `dumb`: no color, as `NO_COLOR` |
