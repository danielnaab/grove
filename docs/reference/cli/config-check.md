---
status: draft
sources:
  - grove design record, "Config" (quoted in the G0 brief, 2026-11-21)
---

# grove config check

`grove config check [--file PATH] [--json]` validates grove.toml and shows each value with the file and line
that set it. By default it checks what grove uses: `grove/grove.toml` at `HEAD` of `~/.workstation`. It also
says when the working tree differs from HEAD, because grove ignores uncommitted edits. See the
[grove.toml reference](../config.md).

```console
$ grove config check
ok: ~/.workstation/grove/grove.toml at HEAD (448ebef)
  version                    1                             grove.toml:1
  discover.scan              ~/src/*, ~/src/worktrees/*/*  grove.toml:4
  discover.ignore            ~/src/scratch                 grove.toml:5
  tags.tools                 alpha, beta                   grove.toml:8
  tags.infra                 gamma                         grove.toml:9
  hosts.testhost.production  gamma                         grove.toml:12

this host is testhost: gamma is production here (observed only)
note: grove.toml in the working tree differs from HEAD, and grove reads HEAD
  fix: git -C ~/.workstation commit grove/grove.toml

```

## Drafts

`--file` checks a file as written, for example a draft before you commit it:

```console
$ grove config check --file draft.toml
ok: draft.toml (a draft: grove reads ~/.workstation/grove/grove.toml at HEAD)
  version        1                   draft.toml:1
  discover.scan  ~/src/*             draft.toml:4
  tags.tools     alpha, beta, delta  draft.toml:7

```

`[release]` names the command that prepares a release and where landing plans live (see
[the config reference](../config.md)):

```console
$ grove config check --file release.toml
ok: release.toml (a draft: grove reads ~/.workstation/grove/grove.toml at HEAD)
  version          1                                                      release.toml:1
  release.prepare  pot, dispatch, release-prepare, --, {repo}, {version}  release.toml:4
  release.plans    ~/records/landing                                      release.toml:5

```

`[theme]` paints the dashboard's roles (see [the config reference](../config.md#theme)):

```console
$ grove config check --file theme.toml
ok: theme.toml (a draft: grove reads ~/.workstation/grove/grove.toml at HEAD)
  version           1                theme.toml:1
  theme.failure     bright-red bold  theme.toml:4
  theme.selection   on #3c3836       theme.toml:5
  theme.class.push  #fabd2f          theme.toml:6
  theme.class.sign  #fe8019 bold     theme.toml:7

```

`[inbox] upgrade_branches` names the branches of other upgrade bots, whose pull requests are for agents as
tuteur's `patterns/upgrade` is (built in; see [the config reference](../config.md#upgrade-bots)):

```console
$ grove config check --file inbox.toml
ok: inbox.toml (a draft: grove reads ~/.workstation/grove/grove.toml at HEAD)
  version                 1                                 inbox.toml:1
  inbox.upgrade_branches  example-kit/upgrade, deps/weekly  inbox.toml:4

```

## Problems

Unknown keys are errors, with their line:

```console
$ grove config check --file typo.toml
? 1
grove: typo.toml:4: unknown key discover.scna (did you mean discover.scan?)
  fix: $EDITOR typo.toml

```

A placeholder in `release.prepare` that grove does not fill is a problem too:

```console
$ grove config check --file release-typo.toml
? 1
grove: release-typo.toml has 2 problems
  release-typo.toml:4: release.prepare: unknown placeholder {repository} (grove fills {repo}, {path} and {version})
  release-typo.toml:5: unknown key release.plan (did you mean release.plans?)
  fix: $EDITOR release-typo.toml

```

So are a theme key that is not a role and a word that is not a color or a modifier:

```console
$ grove config check --file theme-typo.toml
? 1
grove: theme-typo.toml has 3 problems
  theme-typo.toml:4: unknown key theme.failur (did you mean theme.failure?)
  theme-typo.toml:5: theme.warning: unknown word "orange" (a color is default, black, red, green, yellow, blue, magenta, cyan, white, bright-NAME or #rrggbb; modifiers are bold, dim, italic, underline and reverse)
  theme-typo.toml:6: unknown key theme.class.deploy
  fix: $EDITOR theme-typo.toml

```

An upgrade branch must be a branch name as git writes it, not tuteur's (built in) and not an agent's:

```console
$ grove config check --file inbox-typo.toml
? 1
grove: inbox-typo.toml has 5 problems
  inbox-typo.toml:4: inbox.upgrade_branches: "example kit/upgrade" is not a branch name (write it as git does, such as "example-kit/upgrade")
  inbox-typo.toml:4: inbox.upgrade_branches: "patterns/upgrade" is tuteur's, built in: leave it out
  inbox-typo.toml:4: inbox.upgrade_branches: "agent/upgrade" is an agent's branch (agent/*), not an upgrade bot's
  inbox-typo.toml:4: inbox.upgrade_branches: "deps..weekly" is not a branch name (write it as git does, such as "example-kit/upgrade")
  inbox-typo.toml:5: unknown key inbox.upgrade_branch (did you mean inbox.upgrade_branches?)
  fix: $EDITOR inbox-typo.toml

```

Anything that looks like a secret is rejected before anything else, even inside an unknown key. The value is
never printed:

```console
$ grove config check --file secret.toml
? 1
grove: secret.toml looks like it contains secrets (values not shown)
  secret.toml:8: tags.mirror[0]: a URL with a password
  secret.toml:11: hosts.testhost.api_token: the key name contains "token"
  fix: $EDITOR secret.toml, then rotate any secret that was ever committed

```

## JSON

```console
$ grove config check --json
{
  "schema": "grove/1",
  "command": "config check",
  "ok": true,
  "file": "[HOME]/.workstation/grove/grove.toml",
  "commit": "448ebefd4de262403f65614ad4a3279e1cb25c3d",
  "working_tree_differs": true,
  "host": "testhost",
  "values": [
    {
      "key": "version",
      "value": 1,
      "line": 1
    },
    {
      "key": "discover.scan",
      "value": [
        "~/src/*",
        "~/src/worktrees/*/*"
      ],
      "line": 4
    },
    {
      "key": "discover.ignore",
      "value": [
        "~/src/scratch"
      ],
      "line": 5
    },
    {
      "key": "tags.tools",
      "value": [
        "alpha",
        "beta"
      ],
      "line": 8
    },
    {
      "key": "tags.infra",
      "value": [
        "gamma"
      ],
      "line": 9
    },
    {
      "key": "hosts.testhost.production",
      "value": [
        "gamma"
      ],
      "line": 12
    }
  ],
  "problems": []
}

```

A grove.toml that is not committed, and the defaults that apply without one, are covered by the integration
tests.
