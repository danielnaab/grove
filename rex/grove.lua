-- grove's Rex module: the inbox as a native picker, and the dashboard in a floating layer.
--
--   local ok, grove = pcall(require, "grove")
--   if ok then grove.setup() end
--   rex.bind("cmd+shift+g", "grove_inbox")   -- the config owns keys; this module binds none
--
-- Guide: docs/guides/rex.md in grove's repository. Two actions, in the palette under "grove":
--
--   grove_inbox      "grove: Inbox…"   runs `grove inbox --json`, shows its items in rex.ui.pick (grove's order:
--                                      what needs you, then housekeeping), and opens the chosen one in a floating
--                                      layer: `grove do ID --rev REV`, or `grove show ID` when it cannot run here.
--   grove_dashboard  "grove: Dashboard" bare `grove` (the dashboard) in a floating layer.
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

-- Seconds `grove inbox --json` may take (an action has 30 s outside its prompts; the inbox takes a few).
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
    3) what="partial: some items failed" ;;
    10) what="not run: a person has to decide" ;;
    *) what="failed" ;;
  esac
  printf '\ngrove%s: exit %s (%s). Press Enter to close. ' "${1:+ $1}" "$rc" "$what"
  read -r _
fi
exit "$rc"
]]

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
-- Exit 10 (items need you) and 0 (none do) are both success, and so is 3 (partial: a source could not be read, the
-- list may be missing items, but what it lists is valid; pick_title names the sources).
function M.parse_inbox(r, decode)
  if r.timed_out then
    return nil, "grove inbox timed out"
  end
  if r.code ~= 0 and r.code ~= 3 and r.code ~= 10 then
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

-- The picker's second line: [housekeeping ·] class · verb [· on HOST] [· show only: WHY]
function M.subtitle(item, host)
  local parts = {}
  if item.tier == "housekeeping" then parts[#parts + 1] = "housekeeping" end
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

-- The picker's items, and a table from each pick id to its grove item. grove's order is kept: what needs you
-- first, then housekeeping, each in the order grove printed it. Hidden items are left out, and so are items folded
-- into a cleanup item (`folded_into`: its steps name each old worktree), as the dashboard does. When nothing needs you,
-- the first row says so (id M.NOTHING_ID, no grove item).
function M.pick_items(doc)
  local host = doc.host
  local needs, rest = {}, {}
  for _, item in ipairs(doc.items or {}) do
    if type(item) == "table" and type(item.id) == "string" and not item.hidden and not item.folded_into then
      if item.tier == "housekeeping" then rest[#rest + 1] = item else needs[#needs + 1] = item end
    end
  end
  local rows, by_id = {}, {}
  if #needs == 0 then
    local n = #rest
    rows[1] = {
      id = M.NOTHING_ID,
      title = "Nothing needs you",
      subtitle = n == 0 and ("grove inbox on " .. tostring(host or "this host") .. " is empty")
        or (n .. " housekeeping item" .. (n == 1 and "" or "s") .. " below"),
    }
  end
  local function add(item)
    if #rows >= M.MAX_ITEMS or by_id[item.id] then return end
    rows[#rows + 1] = {
      id = item.id,
      title = tostring(item.title or item.id),
      subtitle = M.subtitle(item, host),
      detail = type(item.short) == "string" and item.short or nil,
    }
    by_id[item.id] = item
  end
  for _, item in ipairs(needs) do add(item) end
  for _, item in ipairs(rest) do add(item) end
  return rows, by_id
end

-- The picker's title: grove's host, its own count of what needs you, and the sources it could not read (exit 3).
function M.pick_title(doc)
  local s = type(doc.summary) == "table" and doc.summary or {}
  local title = "grove inbox"
  if type(doc.host) == "string" then title = title .. " · " .. doc.host end
  if type(s.needs_you) == "number" then
    title = title .. " · " .. s.needs_you .. " need" .. (s.needs_you == 1 and "s" or "") .. " you"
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

-- Below here, everything uses `rex`.

-- The default exec: ARGV through HOST_SH on the machine running this file, with rex.exec.
function M.default_exec(_, argv, timeout)
  return rex.exec(M.host_argv(argv), { timeout = timeout })
end

local function open_layer(ctx, label, args, when)
  if ctx == nil or ctx.session_id == nil then
    error("grove: no session to open a layer in", 0)
  end
  return rex.session.new_layer(M.layer_spec(ctx.session_id, label, args, when))
end

-- Read the inbox with `exec` and return the decoded document; raise a sentence for the person otherwise.
function M.read_inbox(ctx, exec)
  local r, err = (exec or M.default_exec)(ctx, { "grove", "inbox", "--json" }, M.INBOX_TIMEOUT)
  if r == nil then
    error("grove: " .. tostring(err), 0)
  end
  local doc, why = M.parse_inbox(r, rex.json.decode)
  if doc == nil then
    error(why, 0)
  end
  return doc
end

-- Register the actions. opts.exec(ctx, argv, timeout) runs argv (`grove inbox --json`) and returns a result shaped like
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
      local rows, by_id = M.pick_items(doc)
      local id, why = rex.ui.pick { title = M.pick_title(doc), placeholder = "Filter items", items = rows }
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

  return M
end

return M
