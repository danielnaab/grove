---
status: draft
sources:
  - "A dashboard tab instead of a watcher per session (Daniel, 2026-12-10, potting-shed session record)"
  - "Read your writes and marked acted items (docs/concepts/inbox.md §18), agreed by Daniel 2026-12-08"
  - "Rex modules from the tools: a roadmap addition (2026-12-06), potting-shed notebook,
    records/sessions/2026-12/2026-12-06-axel-and-rex-agents/rex-modules.md: grove's module is the hub (Dashboard,
    Inbox…), and its ground rules"
  - "Rex Lua reference, https://www.superlogical.com/rex/docs/reference/lua.md (rex.action, rex.exec, rex.ui.pick,
    Where Lua Runs), read 2026-12-06; Rex 1.0.1 on platform-vm"
  - "The workstation's Rex config (~/.workstation config/rex/init.lua): the axel launcher's floating layer, the
    guarded require, and the constraints it records for Rex 1.0"
  - "The workstation's flake.nix (~/.workstation), grove input: installed on all Macs, and on Linux where the
    context sets grove = true"
  - rex/grove.lua and rex/test_grove.lua in this repository
  - "An old Rex server on a Mac (2026-12-07): Rex for Mac 1.0.0 (build 2275) still running server 0.0.1793131181
    (API revision 7), whose Lua has no rex.ui; prompts came with Rex for Mac 0.1.0-preview.32 (build 2042, 18 Nov
    2026); Rex 1.0.1's server reports API revision 31"
  - "The saved inbox for the picker (2026-12-07): `grove inbox --json` took 7-8 s on platform-vm, so ⌃⌘G waited that
    long; Daniel asked for the picker to open on `grove inbox --cached` and read in full in the background"
  - "grove watch and its start helper, decided by Daniel 2026-12-08: the inbox as program status (OSC 7501) from
    grove itself, one watcher per Rex session on platform-vm, opened by the workstation's config through this module"
  - "Rex's API on the live server (`rex api describe session.new_split`, `session.list_blocks`), and `rex.session`,
    `rex.call(\"session.list\", {})` and events in `rex do` scripts only, checked by grove #36's review and the lead
    on platform-vm, 2026-12-08"
---

# Use grove from Rex

grove ships a module for [Rex](https://www.superlogical.com/rex), Superlogical's terminal, in
[`rex/grove.lua`](../../rex/grove.lua). The package installs it as `share/rex/grove.lua`. It adds five actions to
Rex's command palette, under **grove**, and functions a `rex do` script can call to keep a watcher in every session:

| action | title | what it does |
|---|---|---|
| `grove_inbox` | grove: Inbox… | Shows grove's saved inbox (`grove inbox --cached --json`) in a native picker at once, and starts a full read in the background that saves the next one. The chosen item opens in a floating pane running `grove do ID --rev REV`, or `grove show ID` when it cannot run here |
| `grove_dashboard` | grove: Dashboard | Opens the dashboard (bare `grove`) in a floating pane |
| `grove_here` | grove: Here | Opens [`grove here`](../reference/cli/here.md) (what the session's host owes: pull, bump, switch, with the commands) in a floating pane that stays until you press Enter |
| `grove_rollout` | grove: Rollout | Opens [`grove rollout`](../reference/cli/rollout.md) (each provider's latest release against its consumers and hosts) in a floating pane that stays until you press Enter |
| `grove_watch` | grove: Watch | Opens [`grove watch`](../reference/cli/watch.md) in a small pane of the session, or focuses the one already there (see [A watcher per session](#a-watcher-per-session)) |

The module follows the ground rules of the Rex modules design (sources above):

- **An action opens a block; it never acts in the background.** Inbox, Dashboard, Here and Rollout open a floating
  pane on the session's host, and Watch a small pane of the session, so you see what runs. The one thing that runs
  in the background is a read: `grove inbox --no-wait --json`, which writes nothing but grove's own state (its saved
  inbox and forge cache).
- **Confirmation stays in the terminal.** The picker only chooses an item. `grove do` then shows host, class and
  steps in the pane and asks there, as at any terminal: `read` and `local` run at once, `push`, `sign`, `merge` and
  `host` only on a typed `y`. No Rex button ever answers for `grove do`. Opening the pane with `--rev` means an item
  that changed after you picked it is shown with both revs and not run (as the dashboard's Enter does).
- **grove/1 JSON only.** The module reads `grove inbox --cached --json` and nothing else of grove's.
- **The module binds no keys and writes no files.** Your config loads it and binds its keys.

## The picker

Items keep grove's order: what needs you first, in the order `grove inbox` lists it (an item with no tier, or one
the module does not know, counts as needing you), then the [tiers](../concepts/tiers.md) that do not: items for
agents, another host's items, and housekeeping. Hidden
items are left out, and so are items folded into a cleanup item (`folded_into`): the `git.worktrees` item lists
their worktrees, as the dashboard does. Each row shows the item's title, its short id at the end, and a second line:

```text
plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01                       a16105
sign · Sign plan

kit: 1 unreleased commit since v1.1.0                                          105d60
for agents · push · Prepare release

mac: switch .workstation, activated 3fe9a6f, HEAD 0eb634a                     be41cc
host · Switch · on mac · show only: it runs on mac; grove shows it and never runs it here

beta: main 2 ahead of origin/main                                             9ce3e6
housekeeping · push · Push
```

The second line is `[done N ago · confirming ·] [for agents · | housekeeping ·] CLASS · VERB [· on HOST] [· show
only: WHY]`; another host's item says `on HOST`.
**done N ago · confirming** marks an item grove ran a step on after the saved read (`grove/1`'s `acted`): the row
may show the state before that step until the next full read. `grove do` updates the saved inbox for what it
touched, so you see this only when that could not happen (a full read was running) or for what it did not touch. **show only** marks an item that
opens `grove show` instead of `grove do`: another host's item, a `manual` step, a step that would change a
production repository, or an item with nothing to run (`runs_here` false, class `manual` or `none`, or no `next`).
`grove do` would refuse those; `grove show` says why, in full.

### A saved list, read again in the background

A full `grove inbox` reads git, pot, tuteur and the forges for every repository, which takes seconds on a large
estate (7-8 s on platform-vm in December 2026). So the picker opens on the inbox the last full read saved (`grove
inbox --cached`, [the saved inbox](../reference/cli/inbox.md#the-saved-inbox)), which prints in milliseconds, and the
title says how old it is: `grove inbox · platform-vm · 18 need you · saved 2m ago`. Snoozes and dismissals since that
read are already applied. In the same command, a full `grove inbox --no-wait --json` starts in the background
(detached, its output discarded), so the next ⌃⌘G shows a list as fresh as that read. One full read runs at a time
(grove's `inbox.lock`): when one is already running, `--no-wait` ends at once instead of starting another. When
nothing is saved yet, `--cached` reads in full first, and no second read starts. A grove before `--cached` (0.7.4 and older) is read in full, as before.

**A stale list is safe.** Picking an item opens `grove do ID --rev REV`, and `grove do` derives the inbox again before
it runs anything. An item that has ended since the list was saved is not found, and one whose facts changed is shown
with both revs and not run. So a stale list can offer an item that `grove do` then refuses, never run something you
did not see. Items that appeared since are missing until the next read; open the picker again a few seconds later.

When nothing needs you, the first row says **Nothing needs you**, counting the items of the other tiers listed
below it (`1 for agents · 4 elsewhere · 6 housekeeping items below`); choosing it does nothing. When `grove inbox` exits 3 (partial: a source could not be read, so items may be missing), the picker
still opens, and its title ends with `unread:` and the sources that failed. When `grove inbox` fails, the action
fails with grove's last line of stderr, which Rex shows.

## The floating pane

The pane runs on the server that owns the session, so on a session that lives on another host, `grove do` runs
there, without ssh. Its command is a small `/bin/sh` script that puts the Home Manager profiles
(`/etc/profiles/per-user/$USER/bin`, `~/.nix-profile/bin`) in front of the block's `PATH`, and runs grove in your
home directory.

- After `grove do`, `grove show`, `grove here` or `grove rollout`, it prints the exit status and what it means (`0`
  done, `10` not run: a person has to decide, `3` partial: some sources or items failed, otherwise failed) and waits
  for Enter, so the result stays until you have read it.
- The dashboard pane closes when you quit the dashboard, and waits for Enter only when grove failed.
- Where grove is not installed, the pane says so and waits for Enter.

## A dashboard tab

The [dashboard](../reference/cli/dashboard.md) writes the inbox as its pane's **program status** (OSC 7501,
`id=grove-dashboard`): `blocked` while something in the needs-you tier is visible, `idle` when nothing is. Rex shows
a pane's status in the session picker and on the headers of tabs that are not focused, so a dashboard left open in a
tab of its own marks that tab, and its session in the picker, when something needs you; the actions are one key
away in the same tab. It is the simplest way to be told: one tab, no service. Open it once in the session you work
from (the floating **grove: Dashboard** pane closes when you leave it, and its status with it):

```sh
rex window new grove -- grove
```

Daniel uses this rather than the watchers below (2026-12-10): with one host's inbox, a watcher in every session
showed the same thing in each, and the dashboard shows it with the actions.

## A watcher per session

[`grove watch`](../reference/cli/watch.md) keeps the inbox in the terminal's **program status** (OSC 7501, the
record pot writes too): `blocked` while something in the needs-you tier is visible, `idle` when nothing is
(housekeeping, another host's items or items for agents alone are `idle`). Rex shows a pane's status today in the session picker and on the headers of tabs
that are not focused, and gives it to Lua event handlers; so a watcher in a small pane of each session marks the
sessions where something needs you. (Push notifications to the phone are not part of Rex yet.) It reads in full
every 5 minutes (`[watch] interval`, counted from the last saved read, whoever made it, so several watchers read
about once an interval between them) and looks at the saved inbox every 30 seconds, so a read the picker starts
shows up too. When it ends, it clears its record. A partial read keeps the last complete read's state only while
that read is young, and a failed one is `error`: [what it reports](../reference/cli/watch.md#what-it-reports).

`grove.start_watcher(session, opts)` opens one in a small split below the session's focused block, unfocused, and
does nothing when the session already has one. `session` is a session id, an action's `ctx`, a `session_created`
event, or an entry of the server's session list.

**When a session is created.** Rex runs event handlers (`rex.on`) only in scripts run with `rex do`, not in the
config file: there `rex.on` is a warning when it loads and an error when it runs. So the watchers come from a small
`rex do` script that keeps running, which the workstation can run as a user service on the server's host (platform-
vm). It starts a watcher in every session there is when it starts, then one in each new session:

```lua
-- grove-watchers.lua: one grove watcher per Rex session (grove's docs/guides/rex.md, "A watcher per session").
-- Run as `rex do grove-watchers.lua`, kept running by a user service.
do
  local home, user = os.getenv("HOME") or "", os.getenv("USER") or ""
  package.path = "/etc/profiles/per-user/" .. user .. "/share/rex/?.lua;"
    .. home .. "/.nix-profile/share/rex/?.lua;" .. package.path
end
local grove = require("grove")

local function report(session_id, err) print("grove watch in " .. tostring(session_id) .. ": " .. tostring(err)) end

-- Attaches to every session first (`session.attach_all`): a `rex do` script's stream is attached only to its own
-- session, and new_split in another is refused (409) until then. Then the sessions there are now (`session.list`).
grove.start_watchers({ on_error = report })

rex.on("session_created", function(ctx, ev)
  local ok, err = pcall(grove.start_watcher, ev.session.session_id)
  if not ok then report(ev.session.session_id, err) end
end)
```

And by hand: **grove: Watch** in the palette opens one in the current session (focused), or focuses the one there.

The watcher runs on the server that owns the session, so on platform-vm it reads platform-vm's inbox. `grove watch`
refuses inside a pot run; the pane runs as you, on the host. A watcher keeps running the grove it started with:
after an upgrade, close its pane (the script, or the palette action, opens a new one).

**One per session, two ways.**

1. The module lists the session's blocks (`rex.session.list_blocks`, whose blocks carry `block_id` and `label`) and
   looks for one labelled `grove watch` (`grove.WATCH_LABEL`). A watcher's block closes when `grove watch` ends, so
   a listed one is running, or showing an error and waiting for Enter. If it finds one, it returns
   `{ block = ID, started = false }` and opens nothing.
2. The pane runs `grove watch --session SESSION_ID`, which holds a lock per session id in grove's state directory
   (`watch-ID.lock`, a `flock` the kernel releases when the process ends). A second watcher for the same session
   says so and exits 0, and its pane closes. This covers a failed `list_blocks`, and two scripts (or a script and
   the palette) starting one at the same moment. `new_split` also gets the idempotency key
   `grove-watch:SESSION_ID`, so a quick retry of the same call opens nothing more.

`opts`:

| field | default | what it does |
|---|---|---|
| `focus` | `false` | focus the new pane |
| `ratio` | `0.85` (`grove.WATCH_RATIO`) | the share the session's blocks keep (`new_split`'s `ratio`); the watcher gets the rest |
| `direction` | `"vertical"` | `"vertical"` puts the watcher below, `"horizontal"` beside |
| `anchor_id` | the focused block | the block or split to split |
| `interval` | `watch.interval` | seconds between full reads (`grove watch --interval`) |
| `idempotency_key` | `"grove-watch:" .. SESSION_ID` | `new_split`'s; `false` sends none (the palette action, so that asking again after closing the pane opens one) |

The pane's command is a `/bin/sh` wrapper like the floating panes': it finds grove in the Home Manager profiles,
and waits for Enter only when `grove watch` fails (a second watcher exits 0, so its pane closes at once). A grove
older than `grove watch` (0.8.0 and before), or none, exits 0 at once and quietly, so no error pane is left to be
taken for a watcher. Close the pane, or press Ctrl-C in it, to stop the watcher; `start_watcher` opens a new one the
next time it is called.

## Install

1. **Install grove's package** on every machine whose Rex runs actions: the machine with the session's server, and
   the Mac or Windows machine whose app you use, because Rex for Mac runs actions from the Mac's own config. With
   grove in `home.packages`, the module is at `~/.nix-profile/share/rex/grove.lua` (standalone Home Manager) or
   `/etc/profiles/per-user/$USER/share/rex/grove.lua` (the nix-darwin or NixOS module).

2. **Let Rex's `require` find it.** Either put the profiles' `share/rex` on `package.path` in `init.lua` (step 3),
   or link the file into the Rex config directory with Home Manager, when `~/.config/rex` is a directory Home
   Manager manages:

   ```nix
   # home.nix; `grove` is this flake's package (inputs.grove.packages.${system}.default)
   xdg.configFile."rex/grove.lua".source = "${grove}/share/rex/grove.lua";
   ```

   When `~/.config/rex` is itself one out-of-store link to a checkout (as on Daniel's workstation), Home Manager
   cannot add a file inside it; use `package.path` instead.

3. **Load it from `~/.config/rex/init.lua`**, guarded, so a machine without grove still loads its config, and a
   broken module still reports its error:

   ```lua
   -- grove's Rex module (grove's docs/guides/rex.md), from the Home Manager profiles.
   do
     local home, user = os.getenv("HOME") or "", os.getenv("USER") or ""
     package.path = "/etc/profiles/per-user/" .. user .. "/share/rex/?.lua;"
       .. home .. "/.nix-profile/share/rex/?.lua;" .. package.path
   end
   local grove_ok, grove = pcall(require, "grove")
   if grove_ok then
     grove.setup()
     rex.bind("cmd+shift+g", "grove_inbox")
   elseif not tostring(grove):find("module '?grove'? not found") then
     error(grove, 0)
   end
   ```

   `cmd+shift+g` is only a suggestion; the config owns its keys. Bind `grove_dashboard`, `grove_here` or
   `grove_rollout` the same way if you want one on a key. Then `rex config reload`.

## Where the inbox is read: `opts.exec`

The pane always runs on the session's host, but the picker's data is read wherever the action runs: Rex for Mac
runs actions from the Mac's own config, and `rex.exec` runs on the Mac; Rex for iOS runs them on the session's
server. By default the module runs `grove inbox --cached --json` (and starts its background read) on the machine
running the action, through a `/bin/sh -c`
wrapper that sets `PATH` from the Home Manager profiles (a Rex server's `PATH` is bare). On a Mac showing a session
on another host, that is the Mac's inbox, not the host's: grove is installed on the Macs, so the picker opens, but
the pane runs `grove do` on the session's host. There a Mac's item is another host's or not found, and runs
nothing; an item whose id is the same on every host (a plan, a release, a pull request) runs there only if its `rev`
matches what you picked, after the usual confirmation.

To read the session's host instead, pass `exec` to `setup`:

```lua
grove.setup { exec = function(ctx, argv, timeout) ... end }
```

`exec` gets the action's `ctx`, `argv` (`grove.inbox_argv()`: `{ "sh", "-c", grove.INBOX_SH, "sh" }`, a tool and its
arguments, to run with the Home Manager profiles on `PATH`) and a timeout in seconds (20: an action may spend 30 s
outside its prompts; the saved inbox prints at once, and a full read, when nothing is saved, takes a few).
`INBOX_SH` prints `grove inbox --cached --json`, then starts the background read detached, with every stream on
`/dev/null`, so neither `exec` nor ssh waits for it, and the end of the action does not stop it. `exec` returns what
`rex.exec` returns: a result with
`ok`, `code`, `stdout`, `stderr` and `timed_out`, or `nil` and a message. The module treats exit 10 (items need
you), 11 (only items for agents), 0 (none) and 3 (partial) as success. A sketch that reads it over ssh when the session's server is another host:

```lua
-- Sessions on these servers read the inbox over ssh (a key or agent must work without a prompt).
local grove_hosts = { ["rex-platform-vm"] = "platform-vm-ts" }

grove.setup {
  exec = function(ctx, argv, timeout)
    local server = type(ctx.server) == "table" and (ctx.server.label or ctx.server.address) or ctx.server
    local alias = server and grove_hosts[(tostring(server):match("^[%w-]+"))]
    if alias == nil then
      return grove.default_exec(ctx, argv, timeout)
    end
    local words = {}
    for i, a in ipairs(grove.host_argv(argv)) do words[i] = grove.shq(a) end
    return rex.exec({ "/usr/bin/ssh", "-n", "-oBatchMode=yes", "-oConnectTimeout=5", alias,
      table.concat(words, " ") }, { timeout = timeout })
  end,
}
```

`grove.host_argv(argv)` is the same `/bin/sh -c` wrapper the default uses, so the remote side finds grove in its
profiles; `grove.shq` quotes a word for the remote shell. The workstation's `open_tool.session_host` in its
`init.lua` matches `ctx.server` to a host the same way.

## The module's API

`require("grove")` returns a table:

| name | what it is |
|---|---|
| `setup(opts)` | registers `grove_inbox`, `grove_dashboard`, `grove_here`, `grove_rollout` and `grove_watch`. `opts.exec` as above. Returns the module |
| `start_watcher(session, opts)` | one `grove watch` per session, in a small split: [A watcher per session](#a-watcher-per-session). Returns `{ block, started }` |
| `start_watchers(opts)` | attaches to every session (`rex.call("session.attach_all", { event_scope = "all" })`), then `start_watcher` for each session the server has (`rex.call("session.list", {})`); returns how many it started. `opts.on_error(session_id, message)` hears the ones that failed |
| `default_exec(ctx, argv, timeout)` | `rex.exec` of `host_argv(argv)` on this machine |
| `host_argv(argv)`, `shq(s)` | the `PATH`-setting `/bin/sh -c` wrapper, and POSIX quoting, for your own `exec` |
| `read_inbox(ctx, exec)` | the decoded `grove inbox --cached --json` document; raises a sentence otherwise |
| `inbox_argv()`, `INBOX_SH` | what `read_inbox` gives `exec`: the saved inbox, then a full read in the background |
| `parse_inbox`, `pick_items`, `pick_title`, `age`, `parse_time`, `verb`, `grove_args`, `subtitle`, `layer_spec`, `no_prompts`, `session_of`, `find_watcher`, `watch_args`, `watcher_spec` | the pure parts, without `rex`; tested in `rex/test_grove.lua` (`start_watcher`, `start_watchers` and the actions too, against a stub `rex` with the server's shapes) |
| `WATCH_LABEL`, `WATCH_RATIO`, `WATCH_SH` | `"grove watch"`, the watcher block's label; `0.85`, the split's ratio; the watcher pane's `/bin/sh` script |
| `INBOX_TIMEOUT`, `BOUNDS`, `VERSION` | 20 s; the pane's `{ x, y, width, height }` as fractions of the window; the module's version |

The module is Lua 5.1, as Rex 1.0 runs it. `nix flake check` runs its tests (`checks.rex-lua`) with a plain Lua
5.1 against [`rex/testdata/inbox.json`](../../rex/testdata/inbox.json), the estate's `grove inbox --json` (the
fixture world in [tests/fixtures/](../../tests/fixtures/README.md), its home directory written as
`/home/fixture`). Regenerate it from the estate when the inbox's JSON grows.

## Troubleshooting

- **`grove: this Rex server has no prompts (rex.ui)`** (or, before this check, `attempt to index a non-table
  object(nil) with key 'pick'`). The picker needs a Rex server from 18 Nov 2026 or later (Rex for Mac
  0.1.0-preview.32 or later). Check with `rex server status`: its API revision is 31 on the 1.0.1 server, 7 on the
  old one. Rex for Mac can keep running an older server than the one it includes: in Settings → Server, check the
  Server Version, choose the included server (Stable channel) and restart it.

## Open questions

- **The watcher's script, not yet run live.** The `new_split` and `list_blocks` shapes, `rex.call("session.list",
  {})` and events in `rex do` scripts are checked against the live server; the `rex do` script above as a whole, the
  name of `session.focus_block`'s arguments (`session_id`, `block_id`) and whether `list_blocks` takes `session_id`
  are not yet. Where `list_blocks` fails, the per-session lock keeps it one watcher per session.

- **Loading from outside `~/.config/rex`.** Extending `package.path` worked in a script run with `rex do` on Rex
  1.0.1 (that is how this module was smoke-tested), but it is not yet confirmed in the config file that Rex for Mac
  loads, where the app may restrict paths. If it is not allowed there, the file has to sit in the config directory.
- **Whether nix-darwin's per-user profile links `share/rex`.** Standalone Home Manager's profile links every
  `share/` directory (`~/.nix-profile/share/rex` holds Rex's own `ssh_config.d`, and grove's file joins it); the
  nix-darwin path above is assumed, not checked.
- **A notice for "nothing needs you".** Rex's Lua reference documents `rex.ui.pick` and `rex.ui.input` but no
  notification, so the picker's own first row says it.
