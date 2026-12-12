-- grove's Rex module: the inbox as a native picker, and the dashboard, here and rollout in floating layers.
--
--   local ok, grove = pcall(require, "grove")
--   if ok then grove.setup() end
--   rex.bind("cmd+shift+g", "grove_inbox")   -- the config owns keys; this module binds none
--
-- Guide: docs/guides/rex.md in grove's repository. Five actions, in the palette under "grove":
--
--   grove_inbox      "grove: Inbox…"   prints grove's saved inbox (`grove inbox --cached --json`, no source read),
--                                      starts a full read in the background that saves the next one, shows the
--                                      items in rex.ui.pick (grove's order: what needs you, then housekeeping; the
--                                      title says how old the list is), and opens the chosen one in a floating
--                                      layer: `grove do ID --rev REV`, or `grove show ID` when it cannot run here.
--                                      A stale list cannot run a changed item: `grove do` reads it again and refuses
--                                      one that ended or whose rev changed.
--   grove_dashboard  "grove: Dashboard" bare `grove` (the dashboard) in a floating layer.
--   grove_here       "grove: Here"      `grove here` (what the session's host owes) in a floating layer, until Enter.
--   grove_rollout    "grove: Rollout"   `grove rollout` (each release against its consumers) in a floating layer,
--                                      until Enter.
--   grove_watch      "grove: Watch"     opens `grove watch` in a small pane of the session (M.start_watcher), or
--                                      focuses the one already there.
--
-- And two functions for a `rex do` script (events run only there, not in the config), which bind nothing:
--
--   grove.start_watcher(session, opts)   one `grove watch` per session, in a small unfocused split: the inbox as the
--                                      session's program status (OSC 7501), `blocked` while something needs you.
--                                      Idempotent: it opens none when the session has one.
--   grove.start_watchers(opts)         start_watcher for each session the server has now.
--
-- Ground rules (the Rex modules design, 2026-12-06): an action opens a block on the session's host instead of acting
-- in the background, and authority stays in that terminal: `grove do` asks for its class's confirmation there, never
-- in a rex.ui prompt. This module reads only grove/1 JSON.
--
-- Where things run: a layer's command runs on the server that owns the session, so `grove do` lands on the right
-- host without ssh. The picker's data comes from opts.exec, which by default runs grove on the machine running this
-- file (Rex for Mac runs actions from the Mac's own config; Rex for iOS on the session's server). Pass your own
-- opts.exec to read the inbox on the session's host over ssh (the guide has a sketch).
--
-- Lua 5.1, as Rex 1.0 runs it. Everything above M.setup is pure (no `rex`), so rex/test_grove.lua tests it with a
-- plain interpreter.

local M = { VERSION = 1 }

-- Seconds reading the inbox may take (an action has 30 s outside its prompts). The saved inbox prints in
-- milliseconds; a full read, when nothing is saved yet, takes a few seconds.
M.INBOX_TIMEOUT = 20
-- The layer's place in its window: x, y, width, height as fractions, as the `axel` launcher uses.
M.BOUNDS = { 0.15, 0.10, 0.70, 0.80 }
-- pick takes at most 2,000 items.
M.MAX_ITEMS = 2000
-- The picker row shown when nothing needs you; choosing it does nothing.
M.NOTHING_ID = "grove:nothing"

-- Runs `sh -c HOST_SH sh TOOL ARGS...`: PATH from the Home Manager profiles (a Rex server's PATH is bare), then TOOL
-- ARGS. Exit 127 with a sentence on stderr when TOOL is not installed.
M.HOST_SH = [[
u=${USER:-$(id -un)}
PATH=/etc/profiles/per-user/$u/bin:$HOME/.nix-profile/bin:$HOME/.local/bin:/run/current-system/sw/bin:/nix/var/nix/profiles/default/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin
export PATH
t=$1
command -v "$t" >/dev/null 2>&1 || {
  echo "$t is not installed on $(uname -n) (/etc/profiles/per-user/$u/bin, ~/.nix-profile/bin)" >&2; exit 127; }
exec "$@"
]]

-- A layer's command: `sh -c LAYER_SH grove WHEN ARGS...` runs `grove ARGS` on the session's host, with the Home
-- Manager profiles in front of the block's PATH. WHEN is `always` (wait for Enter after grove exits, so the result
-- stays on screen) or `failure` (wait only when grove failed). Where grove is not installed it says so and waits.
M.LAYER_SH = [[
u=${USER:-$(id -un)}
PATH=/etc/profiles/per-user/$u/bin:$HOME/.nix-profile/bin:$PATH
export PATH
cd "$HOME" || exit 1
when=$1
shift
if ! command -v grove >/dev/null 2>&1; then
  echo "grove is not installed on $(uname -n) (/etc/profiles/per-user/$u/bin, ~/.nix-profile/bin)"
  printf 'Press Enter to close. '
  read -r _
  exit 127
fi
grove "$@"
rc=$?
if [ "$when" = always ] || [ "$rc" -ne 0 ]; then
  case $rc in
    0) what="done" ;;
    3) what="partial: some sources or items failed" ;;
    10) what="not run: a person has to decide" ;;
    *) what="failed" ;;
  esac
  printf '\ngrove%s: exit %s (%s). Press Enter to close. ' "${1:+ $1}" "$rc" "$what"
  read -r _
fi
exit "$rc"
]]

-- Run through HOST_SH as `sh -c INBOX_SH sh`: print grove's saved inbox (`--cached` reads no source, or reads in full
-- when nothing is saved), then, when what it printed was the saved one, start a full read that saves the next. That
-- read is `--no-wait`: when another full read is running, it prints the saved inbox and ends at once, so pressing the
-- key again never stacks reads. It is detached (its own session where setsid exists, else nohup) with every stream on /dev/null, so neither the
-- exec, nor ssh, nor the end of the action waits for it or stops it. Exit: grove's, for the printed inbox; 127 with a
-- sentence on stderr when grove is not installed. A grove without --cached reads in full, in the foreground.
M.INBOX_SH = [[
command -v grove >/dev/null 2>&1 || {
  echo "grove is not installed on $(uname -n) (/etc/profiles/per-user/${USER:-$(id -un)}/bin, ~/.nix-profile/bin)" >&2
  exit 127; }
# A grove before --cached (0.7.4 and older) reads in full, as it always did.
grove inbox --help 2>/dev/null | grep -q -e --cached || exec grove inbox --json
out=$(grove inbox --cached --json)
rc=$?
printf '%s\n' "$out"
case $out in
*'"cached": true'*)
  if command -v setsid >/dev/null 2>&1; then
    setsid grove inbox --no-wait --json </dev/null >/dev/null 2>&1 &
  else
    nohup grove inbox --no-wait --json </dev/null >/dev/null 2>&1 &
  fi
  ;;
esac
exit "$rc"
]]

-- The argv grove_inbox gives exec: INBOX_SH by `sh` (exec puts it behind HOST_SH, which sets PATH).
function M.inbox_argv()
  return { "sh", "-c", M.INBOX_SH, "sh" }
end

-- Quote one word for a POSIX shell, for an exec that goes through ssh.
function M.shq(s)
  return "'" .. (tostring(s):gsub("'", [['\'']])) .. "'"
end

-- The last non-empty line of s, or nil.
function M.last_line(s)
  local last
  for line in (s or ""):gmatch("[^\n]+") do
    if line:match("%S") then last = line end
  end
  return last
end

-- argv that runs ARGV (a tool and its arguments) through HOST_SH.
function M.host_argv(argv)
  local cmd = { "/bin/sh", "-c", M.HOST_SH, "sh" }
  for _, a in ipairs(argv) do cmd[#cmd + 1] = a end
  return cmd
end

-- The inbox document from an exec result (ok, code, stdout, stderr, timed_out), decoded with `decode` (rex.json.decode:
-- a value, or nil and a message). Returns the document, or nil and a sentence for the person.
-- Exit 10 (items need you), 11 (none do, and an agent has work) and 0 (neither) are all success, and so is 3
-- (partial: a source could not be read, the list may be missing items, but what it lists is valid; pick_title names
-- the sources).
function M.parse_inbox(r, decode)
  if r.timed_out then
    return nil, "grove inbox timed out"
  end
  if r.code ~= 0 and r.code ~= 3 and r.code ~= 10 and r.code ~= 11 then
    return nil, "grove inbox: " .. (M.last_line(r.stderr) or ("exited with status " .. tostring(r.code)))
  end
  local doc, err = decode(r.stdout or "")
  if type(doc) ~= "table" then
    return nil, "grove inbox printed no JSON: " .. tostring(err)
  end
  if doc.schema ~= "grove/1" or doc.command ~= "inbox" then
    return nil, "grove inbox printed " .. tostring(doc.schema) .. " " .. tostring(doc.command) .. ", not grove/1 inbox"
  end
  if type(doc.items) ~= "table" then
    doc.items = {}
  end
  return doc
end

-- What choosing an item opens: "do" when grove may run it here, "show" when it may not (another host's, a step for
-- a person, production, or nothing to run). `grove do` would refuse those anyway; `show` says why, in full.
function M.verb(item)
  if item.runs_here == false then return "show" end
  if item.class == "manual" or item.class == "none" then return "show" end
  if type(item.next) ~= "table" or #item.next == 0 then return "show" end
  return "do"
end

-- grove's arguments for the chosen item. `do` carries the rev the person saw: if the item changed since, grove shows
-- both revs and runs nothing (as the dashboard's Enter does).
function M.grove_args(item)
  if M.verb(item) == "do" then
    local args = { "do", item.id }
    if type(item.rev) == "string" and item.rev ~= "" then
      args[#args + 1] = "--rev"
      args[#args + 1] = item.rev
    end
    return args
  end
  return { "show", item.id }
end

-- The picker's second line: [done N ago · confirming ·] [for agents · | housekeeping ·] class · verb [· on HOST]
-- [· show only: WHY]. Another host's item (tier `elsewhere`) says `on HOST`.
-- "done N ago · confirming" (at `now`, seconds since the epoch) marks an item grove ran a step on after the saved
-- read (grove/1's `acted`): what the row shows may be the state before that step, until the next full read.
function M.subtitle(item, host, now)
  local parts = {}
  if type(item.acted) == "table" then
    local ago = M.age(item.acted.at, now)
    parts[#parts + 1] = (ago and ("done " .. ago) or "done") .. " · confirming"
  end
  if item.tier == "agents" then
    parts[#parts + 1] = "for agents"
  elseif item.tier == "housekeeping" then
    parts[#parts + 1] = "housekeeping"
  end
  parts[#parts + 1] = tostring(item.class or "?")
  if type(item.verb) == "string" and item.verb ~= "" then parts[#parts + 1] = item.verb end
  if type(item.where) == "string" and item.where ~= "" and item.where ~= host then
    parts[#parts + 1] = "on " .. item.where
  end
  if M.verb(item) == "show" then
    local why = type(item.why_not) == "string" and item.why_not or nil
    parts[#parts + 1] = why and ("show only: " .. why) or "show only"
  end
  return table.concat(parts, " · ")
end

-- The picker's items, and a table from each pick id to its grove item. What needs you comes first (tier `needs_you`;
-- an item with no tier, or one this module does not know, counts as needing you), then the items for agents, another
-- host's items, and housekeeping (grove's tiers, docs/concepts/tiers.md), each in the order grove printed it. Hidden items are left out, and so are items folded
-- into a cleanup item (`folded_into`: its steps name each old worktree), as the dashboard does. When nothing needs you,
-- the first row says so (id M.NOTHING_ID, no grove item).
function M.pick_items(doc, now)
  local host = doc.host
  local needs = {}
  local folded = { agents = {}, elsewhere = {}, housekeeping = {} }
  for _, item in ipairs(doc.items or {}) do
    if type(item) == "table" and type(item.id) == "string" and not item.hidden and not item.folded_into then
      local tier = folded[item.tier]
      if tier then tier[#tier + 1] = item else needs[#needs + 1] = item end
    end
  end
  local rows, by_id = {}, {}
  if #needs == 0 then
    local counts = {}
    local a, e, h = #folded.agents, #folded.elsewhere, #folded.housekeeping
    if a > 0 then counts[#counts + 1] = a .. " for agents" end
    if e > 0 then counts[#counts + 1] = e .. " elsewhere" end
    if h > 0 then counts[#counts + 1] = h .. " housekeeping item" .. (h == 1 and "" or "s") end
    rows[1] = {
      id = M.NOTHING_ID,
      title = "Nothing needs you",
      subtitle = #counts == 0 and ("grove inbox on " .. tostring(host or "this host") .. " is empty")
        or (table.concat(counts, " · ") .. " below"),
    }
  end
  local function add(item)
    if #rows >= M.MAX_ITEMS or by_id[item.id] then return end
    rows[#rows + 1] = {
      id = item.id,
      title = tostring(item.title or item.id),
      subtitle = M.subtitle(item, host, now),
      detail = type(item.short) == "string" and item.short or nil,
    }
    by_id[item.id] = item
  end
  for _, list in ipairs({ needs, folded.agents, folded.elsewhere, folded.housekeeping }) do
    for _, item in ipairs(list) do add(item) end
  end
  return rows, by_id
end

-- Seconds since the Unix epoch of a time as grove writes it (`2026-12-07T10:00:00Z`, UTC), or nil.
function M.parse_time(s)
  if type(s) ~= "string" then return nil end
  local y, mo, d, h, mi, se = s:match("^(%d%d%d%d)%-(%d%d)%-(%d%d)T(%d%d):(%d%d):(%d%d)Z$")
  if y == nil then return nil end
  y, mo, d = tonumber(y), tonumber(mo), tonumber(d)
  -- Days from 1970-01-01 to the date (Howard Hinnant's days_from_civil), without os.time's local time zone.
  if mo <= 2 then y = y - 1 end
  local era = math.floor(y / 400)
  local yoe = y - era * 400
  local mp = (mo + 9) % 12
  local doy = math.floor((153 * mp + 2) / 5) + d - 1
  local doe = yoe * 365 + math.floor(yoe / 4) - math.floor(yoe / 100) + doy
  local days = era * 146097 + doe - 719468
  return days * 86400 + tonumber(h) * 3600 + tonumber(mi) * 60 + tonumber(se)
end

-- How long ago `observed_at` was at `now` (seconds since the epoch), as grove says it: `12s ago`, `5m ago`, `3h ago`,
-- `2d ago`; nil when observed_at is not a time.
function M.age(observed_at, now)
  local t = M.parse_time(observed_at)
  if t == nil or type(now) ~= "number" then return nil end
  local secs = math.max(0, math.floor(now - t))
  if secs < 60 then return secs .. "s ago" end
  if secs < 3600 then return math.floor(secs / 60) .. "m ago" end
  if secs < 86400 then return math.floor(secs / 3600) .. "h ago" end
  return math.floor(secs / 86400) .. "d ago"
end

-- The picker's title: grove's host, its own count of what needs you, how old a saved inbox is (`saved 5m ago`, at
-- `now`, seconds since the epoch), and the sources it could not read (exit 3).
function M.pick_title(doc, now)
  local s = type(doc.summary) == "table" and doc.summary or {}
  local title = "grove inbox"
  if type(doc.host) == "string" then title = title .. " · " .. doc.host end
  if type(s.needs_you) == "number" then
    title = title .. " · " .. s.needs_you .. " need" .. (s.needs_you == 1 and "s" or "") .. " you"
  end
  if doc.cached == true then
    local age = M.age(doc.observed_at, now)
    if age ~= nil then title = title .. " · saved " .. age end
  end
  local failed = {}
  for name, src in pairs(type(doc.sources) == "table" and doc.sources or {}) do
    if type(src) == "table" and src.state == "failed" then failed[#failed + 1] = tostring(name) end
  end
  if #failed > 0 then
    table.sort(failed)
    title = title .. " · unread: " .. table.concat(failed, ", ")
  end
  return title
end

-- Why the picker cannot open, given `rex.ui`: a sentence when this Rex server has no prompts (servers before
-- 18 Nov 2026, API revision 7 and older), nil when it has rex.ui.pick.
function M.no_prompts(ui)
  if type(ui) == "table" and ui.pick ~= nil then return nil end
  return "grove: this Rex server has no prompts (rex.ui); update the Rex server (Rex for Mac: Settings → Server)"
end

-- The argument to rex.session.new_layer: one terminal block in a floating layer, running `grove ARGS` on the session's
-- host (LAYER_SH), focused, closed when grove (and the wait after it) ends.
function M.layer_spec(session_id, label, args, when)
  local command = { "/bin/sh", "-c", M.LAYER_SH, "grove", when or "always" }
  for _, a in ipairs(args) do command[#command + 1] = a end
  return {
    session_id = session_id,
    bounds = { M.BOUNDS[1], M.BOUNDS[2], M.BOUNDS[3], M.BOUNDS[4] },
    focus = true,
    layout = { block = {
      flavor = "com.superlogical.terminal.shell",
      label = label,
      options = {
        command = command,
        exit = { on_completion = true },
      },
    } },
  }
end

-- The watcher: `grove watch --session ID` in a small split of the session, labelled WATCH_LABEL.
M.WATCH_LABEL = "grove watch"
-- The share of the split the session's own blocks keep (new_split's `ratio`: the before side's); the watcher gets the
-- rest, below them.
M.WATCH_RATIO = 0.85

-- The watcher block's command: `sh -c WATCH_SH grove watch --session ID ...`. As LAYER_SH with `failure`, but a grove
-- without `grove watch` (0.8.0 and older) exits 0 at once, quietly: its block closes instead of waiting for Enter on
-- an error, where M.find_watcher would take it for a watcher.
M.WATCH_SH = [[
u=${USER:-$(id -un)}
PATH=/etc/profiles/per-user/$u/bin:$HOME/.nix-profile/bin:$PATH
export PATH
cd "$HOME" || exit 1
command -v grove >/dev/null 2>&1 || exit 0
grove watch --help >/dev/null 2>&1 || exit 0
grove "$@"
rc=$?
if [ "$rc" -ne 0 ]; then
  printf '\ngrove watch: exit %s (failed). Press Enter to close. ' "$rc"
  read -r _
fi
exit "$rc"
]]

-- The session id in what start_watcher is given: a session id, an action's ctx (ctx.session_id), an event
-- (session_created's ev.session.session_id) or a session (session_id); nil otherwise.
function M.session_of(target)
  if type(target) == "string" and target ~= "" then return target end
  if type(target) == "table" then
    local id = target.session_id
    if id == nil and type(target.session) == "table" then id = target.session.session_id end
    if type(id) == "string" and id ~= "" then return id end
  end
  return nil
end

-- The watcher's block in a rex.session.list_blocks result (`{ blocks = { {block_id, label, ...}, ... } }`), or nil:
-- the block labelled WATCH_LABEL. A watcher's block closes when grove watch ends, so one that is listed is running
-- (or showing its error, waiting for Enter).
function M.find_watcher(listing)
  if type(listing) ~= "table" or type(listing.blocks) ~= "table" then return nil end
  for _, block in ipairs(listing.blocks) do
    if type(block) == "table" and block.label == M.WATCH_LABEL then return block end
  end
  return nil
end

-- grove's arguments for the watcher of a session: `watch --session ID [--interval SECONDS]`.
function M.watch_args(session_id, opts)
  local args = { "watch", "--session", session_id }
  if opts ~= nil and opts.interval ~= nil then
    args[#args + 1] = "--interval"
    args[#args + 1] = tostring(opts.interval)
  end
  return args
end

-- The argument to rex.session.new_split: a terminal block labelled WATCH_LABEL running `grove watch --session ID`
-- (WATCH_SH; a second watcher of the session exits 0, and its block closes), unfocused unless opts.focus, below the
-- focused block (or opts.anchor_id) with the share opts.ratio (M.WATCH_RATIO) left above it. opts.direction
-- ("vertical") puts it below, "horizontal" beside. The idempotency key makes a quick retry of the same call create
-- nothing; opts.idempotency_key = false leaves it out (a person asking again, after closing the watcher).
function M.watcher_spec(session_id, opts)
  opts = opts or {}
  local command = { "/bin/sh", "-c", M.WATCH_SH, "grove" }
  for _, a in ipairs(M.watch_args(session_id, opts)) do command[#command + 1] = a end
  local spec = {
    session_id = session_id,
    direction = opts.direction or "vertical",
    side = "after",
    ratio = opts.ratio or M.WATCH_RATIO,
    focus = opts.focus == true,
    layout = { block = {
      flavor = "com.superlogical.terminal.shell",
      label = M.WATCH_LABEL,
      options = {
        command = command,
        exit = { on_completion = true },
      },
    } },
  }
  if opts.anchor_id ~= nil then spec.anchor_id = opts.anchor_id end
  if opts.idempotency_key ~= false then
    spec.idempotency_key = opts.idempotency_key or ("grove-watch:" .. session_id)
  end
  return spec
end

-- Below here, everything uses `rex`.

-- The default exec: ARGV through HOST_SH on the machine running this file, with rex.exec.
function M.default_exec(_, argv, timeout)
  return rex.exec(M.host_argv(argv), { timeout = timeout })
end

local function open_layer(ctx, label, args, when)
  if ctx == nil or ctx.session_id == nil then
    error("grove: no session to open a layer in", 0)
  end
  local layer, err = rex.session.new_layer(M.layer_spec(ctx.session_id, label, args, when))
  if layer == nil then
    error("grove: the pane could not open (" .. tostring(err) .. ")", 0)
  end
  return layer
end

-- Start `grove watch` in a small split of a session, unless the session has one. target: a session id, an action's
-- ctx, a session_created event, or a session (M.session_of). opts: focus (default false), ratio (M.WATCH_RATIO),
-- direction ("vertical"), anchor_id (default: the focused block), interval (seconds; default watch.interval in
-- grove.toml), idempotency_key (M.watcher_spec). Returns { block = ID, started = true|false }; raises a sentence when
-- it cannot.
--
-- An existing watcher is found in rex.session.list_blocks (M.find_watcher). When that call fails, it opens one
-- anyway: `grove watch --session ID` holds a lock per session on the host, so a second one says so and exits 0, and
-- its block closes.
function M.start_watcher(target, opts)
  opts = opts or {}
  local session_id = M.session_of(target)
  if session_id == nil then
    error("grove: no session to start a watcher in", 0)
  end
  local listing = rex.session.list_blocks({ session_id = session_id })
  local found = M.find_watcher(listing)
  if found ~= nil then
    return { block = found.block_id, started = false }
  end
  local r, err = rex.session.new_split(M.watcher_spec(session_id, opts))
  if r == nil then
    error("grove: could not open grove watch (" .. tostring(err) .. ")", 0)
  end
  return { block = type(r.block_ids) == "table" and r.block_ids[1] or nil, started = true }
end

-- start_watcher for every session the Rex server has now (`session.list`), for a `rex do` script to call when it
-- starts, before it waits for session_created. A `rex do` script's stream is attached only to its own session, and
-- the server refuses new_split in any other with 409 "stream is not attached to session" (platform-vm, 2026-12-08),
-- so this first attaches to all of them (`session.attach_all`, event_scope "all", which also delivers
-- session_created to the script's handlers). Returns the number started; a session that fails is skipped, and its
-- sentence passed to opts.on_error(session_id, message) when given.
function M.start_watchers(opts)
  opts = opts or {}
  local attached, why = rex.call("session.attach_all", { event_scope = "all" })
  if attached == nil then
    error("grove: could not attach to every session (" .. tostring(why) .. ")", 0)
  end
  local r, err = rex.call("session.list", {})
  if r == nil then
    error("grove: could not list the sessions (" .. tostring(err) .. ")", 0)
  end
  local started = 0
  for _, session in ipairs(type(r.sessions) == "table" and r.sessions or {}) do
    local ok, res = pcall(M.start_watcher, session, opts)
    if ok and res.started then
      started = started + 1
    elseif not ok and opts.on_error ~= nil then
      opts.on_error(M.session_of(session), res)
    end
  end
  return started
end

-- Read the saved inbox with `exec` (M.inbox_argv, which also starts a full read in the background) and return the
-- decoded document; raise a sentence for the person otherwise.
function M.read_inbox(ctx, exec)
  local r, err = (exec or M.default_exec)(ctx, M.inbox_argv(), M.INBOX_TIMEOUT)
  if r == nil then
    error("grove: " .. tostring(err), 0)
  end
  local doc, why = M.parse_inbox(r, rex.json.decode)
  if doc == nil then
    error(why, 0)
  end
  return doc
end

-- Register the actions. opts.exec(ctx, argv, timeout) runs argv (a tool and its arguments: M.inbox_argv(), `sh -c
-- INBOX_SH sh`) on the session's host with the Home Manager profiles on PATH, and returns a result shaped like
-- rex.exec's (ok, code, stdout, stderr, timed_out), or nil and a message; default M.default_exec.
function M.setup(opts)
  opts = opts or {}
  local exec = opts.exec or M.default_exec

  rex.action {
    name = "grove_inbox",
    title = "grove: Inbox…",
    description = "Pick an item from grove's inbox and open it in a floating pane: grove do, or grove show when it cannot run here",
    category = "grove",
    keywords = "grove inbox needs you items do show git push release plan host",
    run = function(ctx)
      local missing = M.no_prompts(rex.ui)
      if missing ~= nil then
        error(missing, 0)
      end
      local doc = M.read_inbox(ctx, exec)
      local now = os.time()
      local rows, by_id = M.pick_items(doc, now)
      local id, why = rex.ui.pick { title = M.pick_title(doc, now), placeholder = "Filter items", items = rows }
      if id == nil then
        if why ~= nil and why ~= "cancelled" and why ~= "timeout" then
          error("grove: the picker could not open (" .. tostring(why) .. ")", 0)
        end
        return nil
      end
      local item = by_id[id]
      if item == nil then
        return nil -- "Nothing needs you"
      end
      local args = M.grove_args(item)
      local layer = open_layer(ctx, "grove " .. args[1] .. " " .. tostring(item.short or item.id), args, "always")
      return { item = item.id, command = args, layer = layer }
    end,
  }

  rex.action {
    name = "grove_dashboard",
    title = "grove: Dashboard",
    description = "Open grove's dashboard in a floating pane on the session's host",
    category = "grove",
    keywords = "grove dashboard inbox tui",
    run = function(ctx)
      return { layer = open_layer(ctx, "grove", {}, "failure") }
    end,
  }

  -- Two views that change nothing, in a layer that stays on screen until Enter.
  rex.action {
    name = "grove_here",
    title = "grove: Here",
    description = "Open grove here (what this host owes: pull, bump, switch) in a floating pane on the session's host",
    category = "grove",
    keywords = "grove here host owes pull bump switch activated home-manager",
    run = function(ctx)
      return { layer = open_layer(ctx, "grove here", { "here" }, "always") }
    end,
  }

  rex.action {
    name = "grove_rollout",
    title = "grove: Rollout",
    description = "Open grove rollout (each provider's latest release against its consumers and hosts) in a floating pane",
    category = "grove",
    keywords = "grove rollout release provider consumers pins hosts convergence",
    run = function(ctx)
      return { layer = open_layer(ctx, "grove rollout", { "rollout" }, "always") }
    end,
  }

  rex.action {
    name = "grove_watch",
    title = "grove: Watch",
    description = "Open grove watch (the inbox as this session's status) in a small pane, or focus the one already open",
    category = "grove",
    keywords = "grove watch status blocked needs you background",
    run = function(ctx)
      -- No idempotency key: a person asking again, after closing the watcher, gets a new one.
      local r = M.start_watcher(ctx, { focus = true, idempotency_key = false })
      if not r.started and r.block ~= nil then
        -- Best effort: an error leaves the watcher where it is.
        rex.session.focus_block({ session_id = M.session_of(ctx), block_id = r.block })
      end
      return r
    end,
  }

  return M
end

return M
