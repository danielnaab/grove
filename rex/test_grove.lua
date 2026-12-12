-- Tests for rex/grove.lua's pure parts, with a plain Lua 5.1 and dkjson (no Rex):
--
--   cd rex && lua test_grove.lua        (nix flake check runs it as checks.rex-lua)
--
-- testdata/inbox.json is `grove inbox --json` in the fixture estate (tests/fixtures/world.sh DIR estate, host
-- testhost), with the world's home directory replaced by /home/fixture, and its tiers and summary as grove 0.12
-- decides them (kit's release for agents, mac's and old-mac's items elsewhere). The layer and host scripts run under
-- /bin/sh against a stub grove in a temporary directory, never the real one.

package.path = "./?.lua;" .. package.path
local grove = require("grove")
local dkjson = require("dkjson")

-- rex.json.decode's behavior: null becomes nil.
local function decode(s)
  local v, _, err = dkjson.decode(s, 1, nil)
  if v == nil then return nil, err end
  return v
end

local failures, count = 0, 0
local function test(name, fn)
  count = count + 1
  local ok, err = pcall(fn)
  if ok then
    io.write("ok   ", name, "\n")
  else
    failures = failures + 1
    io.write("FAIL ", name, "\n     ", tostring(err), "\n")
  end
end

local function show(v)
  if type(v) == "table" then
    local parts = {}
    for i, x in ipairs(v) do parts[i] = show(x) end
    return "{" .. table.concat(parts, ", ") .. "}"
  end
  return string.format("%q", tostring(v))
end

local function eq(got, want, what)
  if show(got) ~= show(want) then
    error((what or "value") .. ": got " .. show(got) .. ", want " .. show(want), 2)
  end
end

local function read(path)
  local f = assert(io.open(path, "r"))
  local s = f:read("*a")
  f:close()
  return s
end

local FIXTURE = read("testdata/inbox.json")
local function fixture_doc()
  return assert(grove.parse_inbox({ ok = false, code = 10, stdout = FIXTURE, stderr = "" }, decode))
end

-- Run a shell command; return its stdout and exit status.
local function sh(cmd)
  local p = assert(io.popen(cmd .. "; echo \"rc=$?\""))
  local out = p:read("*a")
  p:close()
  local body, rc = out:match("^(.*)rc=(%d+)\n$")
  return body, tonumber(rc)
end

-- parse_inbox

test("exit 10 with items is success", function()
  local doc = fixture_doc()
  eq(doc.schema, "grove/1")
  eq(doc.host, "testhost")
  eq(#doc.items, 17, "items")
end)

test("exit 0 is success", function()
  local doc = grove.parse_inbox({ ok = true, code = 0, stdout = '{"schema":"grove/1","command":"inbox","items":[]}', stderr = "" }, decode)
  eq(#doc.items, 0)
end)

test("exit 11 (only items for agents) is success", function()
  local doc = grove.parse_inbox({ ok = false, code = 11, stdout = '{"schema":"grove/1","command":"inbox","items":[]}', stderr = "" }, decode)
  eq(#doc.items, 0)
end)

test("exit 3 (partial) still shows the items, and says which sources failed", function()
  local doc = fixture_doc()
  doc.sources = { git = { state = "ok" }, pot = { state = "failed", detail = "pot runs: exit 1" },
    forge = { state = "failed", detail = "timed out" }, landing = { state = "absent" } }
  local again = assert(grove.parse_inbox({ ok = false, code = 3, stdout = dkjson.encode(doc), stderr = "" }, decode))
  eq(#again.items, 17, "items")
  eq(grove.pick_title(again), "grove inbox · testhost · 6 need you · unread: forge, pot")
end)

test("another exit raises grove's last stderr line", function()
  local doc, err = grove.parse_inbox({ ok = false, code = 1, stdout = "",
    stderr = "grove: no config at HEAD:grove/grove.toml\n  try: grove config check\n" }, decode)
  eq(doc, nil)
  eq(err, "grove inbox:   try: grove config check")
end)

test("another exit without stderr names the status", function()
  local _, err = grove.parse_inbox({ ok = false, code = 127, stdout = "", stderr = "" }, decode)
  eq(err, "grove inbox: exited with status 127")
end)

test("a timeout says so", function()
  local _, err = grove.parse_inbox({ ok = false, code = -1, timed_out = true, stdout = "", stderr = "" }, decode)
  eq(err, "grove inbox timed out")
end)

test("output that is not JSON is an error", function()
  local _, err = grove.parse_inbox({ ok = false, code = 10, stdout = "not json", stderr = "" }, decode)
  assert(err:find("^grove inbox printed no JSON"), err)
end)

test("another schema is an error", function()
  local _, err = grove.parse_inbox({ ok = true, code = 0, stdout = '{"schema":"grove/2","command":"inbox","items":[]}', stderr = "" }, decode)
  eq(err, "grove inbox printed grove/2 inbox, not grove/1 inbox")
end)

-- verb and grove_args

local function by_id(doc)
  local t = {}
  for _, item in ipairs(doc.items) do t[item.id] = item end
  return t
end

test("an item that runs here opens grove do with its rev", function()
  local item = by_id(fixture_doc())["run:testhost:a1b2:2026-11-20T09:00:00"]
  eq(grove.verb(item), "do")
  eq(grove.grove_args(item), { "do", "run:testhost:a1b2:2026-11-20T09:00:00", "--rev", "89815fcb827e" })
end)

test("a confirm class still opens grove do: the terminal asks", function()
  local items = by_id(fixture_doc())
  eq(grove.verb(items["plan:2026-11-30-tool-0.3.0"]), "do", "sign")
  eq(grove.verb(items["plan:2026-11-29-site-1.0.1"]), "do", "merge")
  eq(grove.verb(items["host:testhost:switch:.workstation"]), "do", "host")
end)

test("another host's item opens grove show", function()
  local item = by_id(fixture_doc())["host:mac:switch:.workstation"]
  eq(item.runs_here, false)
  eq(grove.grove_args(item), { "show", "host:mac:switch:.workstation" })
end)

test("a manual item opens grove show", function()
  local item = by_id(fixture_doc())["plan:2026-11-01-alpha"]
  eq(grove.grove_args(item), { "show", "plan:2026-11-01-alpha" })
end)

test("a production item (runs_here false on this host) opens grove show", function()
  local item = by_id(fixture_doc())["git.behind:testhost:/home/fixture/src/gamma:main"]
  eq(grove.verb(item), "show")
end)

test("an item with nothing to run opens grove show", function()
  local item = by_id(fixture_doc())["git.dirty:testhost:/home/fixture/src/beta"]
  eq(item.class, "none")
  eq(grove.verb(item), "show")
  eq(grove.verb({ id = "x", class = "read", runs_here = true, next = {} }), "show", "empty next")
end)

test("class manual or none opens grove show even when runs_here is true", function()
  eq(grove.verb({ id = "x", class = "manual", runs_here = true, next = { {} } }), "show", "manual")
  eq(grove.verb({ id = "x", class = "none", runs_here = true, next = { {} } }), "show", "none")
end)

test("without a rev, grove do gets the id alone", function()
  eq(grove.grove_args({ id = "x", class = "read", runs_here = true, next = { {} } }), { "do", "x" })
end)

-- pick_items

test("needs-you items first, in grove's order, then for agents, elsewhere and housekeeping", function()
  local rows = grove.pick_items(fixture_doc())
  local ids = {}
  for i, r in ipairs(rows) do ids[i] = r.id end
  eq(ids, {
    "plan:2026-11-30-tool-0.3.0",
    "plan:2026-11-29-site-1.0.1",
    "plan:2026-11-01-alpha",
    "run:testhost:a1b2:2026-11-20T09:00:00",
    "stop:testhost:repo:git.example.org/daniel/alpha",
    "host:testhost:switch:.workstation",
    "release:git.example.org/daniel/kit",
    "doctor:mac:bindings/credential/api.example",
    "host:mac:switch:.workstation",
    "report:mac",
    "report:old-mac",
    "git.behind:testhost:/home/fixture/src/gamma:main",
    "git.unpushed:testhost:/home/fixture/src/beta:main",
    "git.unpushed:testhost:/home/fixture/src/epsilon:main",
    "git.unpushed:testhost:/home/fixture/src/worktrees/gamma/feature:feature",
    "git.dirty:testhost:/home/fixture/src/beta",
    "pin:testhost:/home/fixture/src/app:pattern kit",
  })
end)

test("each row has grove's title, a short second line and the short id", function()
  local rows, items = grove.pick_items(fixture_doc())
  eq(rows[1].title, "plan 2026-11-30-tool-0.3.0: unsigned, expires 2099-01-01")
  eq(rows[1].subtitle, "sign · Sign plan")
  eq(rows[1].detail, "a16105")
  eq(items[rows[1].id].short, "a16105")
end)

test("the second line marks another host's item and why it only shows", function()
  local rows = grove.pick_items(fixture_doc())
  local sub = {}
  for _, r in ipairs(rows) do sub[r.id] = r.subtitle end
  eq(sub["host:mac:switch:.workstation"], "host · Switch · on mac · show only: it runs on mac; grove shows it and never runs it here")
  eq(sub["plan:2026-11-01-alpha"], "manual · Land plan · show only: a step is for a person to do")
  eq(sub["host:testhost:switch:.workstation"], "host · Switch")
  eq(sub["git.unpushed:testhost:/home/fixture/src/beta:main"], "housekeeping · push · Push")
  eq(sub["release:git.example.org/daniel/kit"], "for agents · push · Prepare release")
end)

test("an item with no tier, or one this module does not know, counts as needing you", function()
  local doc = fixture_doc()
  doc.items = {
    { id = "a", title = "a", tier = "housekeeping", class = "read", next = { {} } },
    { id = "b", title = "b", class = "read", next = { {} } },
    { id = "c", title = "c", tier = "someday", class = "read", next = { {} } },
  }
  local rows = grove.pick_items(doc)
  local ids = {}
  for i, r in ipairs(rows) do ids[i] = r.id end
  eq(ids, { "b", "c", "a" })
end)

test("an item grove ran a step on since the saved read says so first", function()
  local doc = fixture_doc()
  doc.items[1].acted = { at = "2026-12-07T10:00:00Z", action = "20261207T095959Z-7-1", class = "sign" }
  local now = grove.parse_time("2026-12-07T10:02:30Z")
  local rows = grove.pick_items(doc, now)
  eq(rows[1].subtitle, "done 2m ago · confirming · sign · Sign plan")
  eq(rows[2].subtitle, "merge · Land plan")
  -- Without a clock, it still says it was done.
  eq(grove.subtitle(doc.items[1], doc.host), "done · confirming · sign · Sign plan")
end)

test("hidden items are left out", function()
  local doc = fixture_doc()
  doc.items[1].hidden = { until_ = "later" }
  local rows = grove.pick_items(doc)
  eq(rows[1].id, "plan:2026-11-29-site-1.0.1")
end)

test("items folded into a cleanup item are left out: the cleanup item lists them", function()
  local doc = fixture_doc()
  local folded = "git.unpushed:testhost:/home/fixture/src/worktrees/gamma/feature:feature"
  for _, item in ipairs(doc.items) do
    if item.id == folded then item.folded_into = "git.worktrees:testhost:/home/fixture/src/gamma" end
  end
  local rows, items = grove.pick_items(doc)
  eq(items[folded], nil)
  eq(#rows, 16)
end)

test("nothing needs you: one row counts the other tiers, and they follow", function()
  local doc = fixture_doc()
  local kept = {}
  for _, item in ipairs(doc.items) do
    if item.tier ~= "needs_you" then kept[#kept + 1] = item end
  end
  doc.items = kept
  local rows = grove.pick_items(doc)
  eq(rows[1].id, grove.NOTHING_ID)
  eq(rows[1].subtitle, "1 for agents · 4 elsewhere · 6 housekeeping items below")
  eq(rows[2].id, "release:git.example.org/daniel/kit")
  eq(#rows, 12)
end)

test("nothing needs you: one row says so, housekeeping follows", function()
  local doc = fixture_doc()
  local kept = {}
  for _, item in ipairs(doc.items) do
    if item.tier == "housekeeping" then kept[#kept + 1] = item end
  end
  doc.items = kept
  local rows, items = grove.pick_items(doc)
  eq(rows[1].id, grove.NOTHING_ID)
  eq(rows[1].title, "Nothing needs you")
  eq(rows[1].subtitle, "6 housekeeping items below")
  eq(items[grove.NOTHING_ID], nil)
  eq(#rows, 7)
end)

test("an empty inbox: one row", function()
  local rows = grove.pick_items({ host = "testhost", items = {} })
  eq(#rows, 1)
  eq(rows[1].subtitle, "grove inbox on testhost is empty")
end)

test("at most MAX_ITEMS rows", function()
  local items = {}
  for i = 1, 2100 do items[i] = { id = "i" .. i, title = "t", tier = "needs_you", class = "read", next = { {} } } end
  local rows = grove.pick_items({ items = items })
  eq(#rows, grove.MAX_ITEMS)
end)

test("the picker's title carries the host and the count", function()
  eq(grove.pick_title(fixture_doc()), "grove inbox · testhost · 6 need you")
  eq(grove.pick_title({ host = "h", summary = { needs_you = 1 } }), "grove inbox · h · 1 needs you")
end)

-- the saved inbox's age

test("parse_time reads grove's UTC times, and nothing else", function()
  eq(grove.parse_time("1970-01-01T00:00:00Z"), 0)
  eq(grove.parse_time("2000-03-01T00:00:00Z"), 951868800)
  eq(grove.parse_time("2024-02-29T23:59:59Z"), 1709251199)
  eq(grove.parse_time("2026-12-07T10:00:00Z"), 1796637600)
  eq(grove.parse_time("2026-12-07T10:00:00+01:00"), nil)
  eq(grove.parse_time("yesterday"), nil)
  eq(grove.parse_time(nil), nil)
end)

test("age says it as grove does", function()
  local t = 1796637600
  eq(grove.age("2026-12-07T10:00:00Z", t + 12), "12s ago")
  eq(grove.age("2026-12-07T10:00:00Z", t + 5 * 60 + 59), "5m ago")
  eq(grove.age("2026-12-07T10:00:00Z", t + 3 * 3600), "3h ago")
  eq(grove.age("2026-12-07T10:00:00Z", t + 2 * 86400 + 5), "2d ago")
  eq(grove.age("2026-12-07T10:00:00Z", t - 30), "0s ago", "a clock behind grove's")
  eq(grove.age("not a time", t), nil)
  eq(grove.age("2026-12-07T10:00:00Z", nil), nil)
end)

test("a saved inbox's title says how old it is; a fresh read's does not", function()
  local doc = fixture_doc()
  local now = grove.parse_time(doc.observed_at) + 125
  eq(grove.pick_title(doc, now), "grove inbox · testhost · 6 need you")
  doc.cached = true
  eq(grove.pick_title(doc, now), "grove inbox · testhost · 6 need you · saved 2m ago")
  eq(grove.pick_title(doc), "grove inbox · testhost · 6 need you", "no clock")
  doc.sources = { pot = { state = "failed", detail = "x" } }
  eq(grove.pick_title(doc, now), "grove inbox · testhost · 6 need you · saved 2m ago · unread: pot")
end)

-- layer_spec, host_argv, shq

test("a Rex server without prompts (no rex.ui, or no rex.ui.pick) gets a sentence that says to update it", function()
  local why = grove.no_prompts(nil)
  assert(why ~= nil and why:find("no prompts (rex.ui)", 1, true), show(why))
  assert(why:find("Settings → Server", 1, true), why)
  eq(grove.no_prompts({}), why)
  eq(grove.no_prompts({ pick = function() end }), nil)
end)

test("the layer runs grove through LAYER_SH in the session", function()
  local spec = grove.layer_spec("session:1", "grove do a16105", { "do", "plan:x", "--rev", "c5c6" }, "always")
  eq(spec.session_id, "session:1")
  eq(spec.focus, true)
  eq(spec.bounds, { 0.15, 0.10, 0.70, 0.80 })
  local block = spec.layout.block
  eq(block.flavor, "com.superlogical.terminal.shell")
  eq(block.label, "grove do a16105")
  eq(block.options.exit.on_completion, true)
  eq(block.options.command, { "/bin/sh", "-c", grove.LAYER_SH, "grove", "always", "do", "plan:x", "--rev", "c5c6" })
end)

test("host_argv puts the tool behind HOST_SH", function()
  eq(grove.host_argv({ "grove", "inbox", "--json" }), { "/bin/sh", "-c", grove.HOST_SH, "sh", "grove", "inbox", "--json" })
end)

test("the inbox is read by INBOX_SH, through sh", function()
  eq(grove.inbox_argv(), { "sh", "-c", grove.INBOX_SH, "sh" })
  eq(grove.host_argv(grove.inbox_argv()), { "/bin/sh", "-c", grove.HOST_SH, "sh", "sh", "-c", grove.INBOX_SH, "sh" })
end)

test("shq quotes for a POSIX shell", function()
  eq(grove.shq("pin:h:/a b:pattern kit"), "'pin:h:/a b:pattern kit'")
  eq(grove.shq("it's"), [['it'\''s']])
end)

-- The scripts themselves, under /bin/sh, with a stub grove.

local tmp = assert(io.popen("mktemp -d")):read("*l")
assert(tmp and tmp:match("^/"), "mktemp -d")
-- The scripts' PATH holds only uname (they name the host), so no real grove can answer.
local uname = assert(io.popen("command -v uname")):read("*l")
assert(uname and uname:match("^/"), "uname on PATH")
assert(os.execute("mkdir -p " .. grove.shq(tmp .. "/sys") .. " && ln -s " .. grove.shq(uname) .. " " .. grove.shq(tmp .. "/sys/uname")) == 0)
-- The watcher.

test("session_of takes an id, a ctx, a session_created event or a session", function()
  eq(grove.session_of("s1"), "s1")
  eq(grove.session_of({ session_id = "s2" }), "s2")
  eq(grove.session_of({ session = { session_id = "s3", label = "work" } }), "s3")
  eq(grove.session_of({}), nil)
  eq(grove.session_of({ session = {} }), nil)
  eq(grove.session_of(""), nil)
  eq(grove.session_of(nil), nil)
end)

-- new_split's input fields (Rex's session.new_split schema: additionalProperties is false).
local NEW_SPLIT_FIELDS = { anchor_id = true, direction = true, focus = true, idempotency_key = true, layout = true,
  ratio = true, session_id = true, side = true, window_id = true }

local function only_new_split_fields(spec)
  for k in pairs(spec) do
    assert(NEW_SPLIT_FIELDS[k], "new_split has no field " .. tostring(k))
  end
  for _, k in ipairs({ "session_id", "direction", "side", "layout" }) do
    assert(spec[k] ~= nil, "new_split needs " .. k)
  end
end

test("the watcher runs grove watch --session ID through WATCH_SH, below, unfocused, labelled", function()
  local spec = grove.watcher_spec("s1")
  only_new_split_fields(spec)
  eq(spec.session_id, "s1")
  eq(spec.focus, false)
  eq(spec.side, "after")
  eq(spec.direction, "vertical")
  eq(spec.ratio, grove.WATCH_RATIO)
  eq(spec.anchor_id, nil)
  eq(spec.idempotency_key, "grove-watch:s1")
  local block = spec.layout.block
  eq(block.label, grove.WATCH_LABEL)
  eq(block.flavor, "com.superlogical.terminal.shell")
  eq(block.options.exit.on_completion, true)
  eq(block.options.command, { "/bin/sh", "-c", grove.WATCH_SH, "grove", "watch", "--session", "s1" })
end)

test("watcher_spec takes focus, an interval, a direction, a ratio and an anchor", function()
  local spec = grove.watcher_spec("s1", { focus = true, interval = 120, direction = "horizontal", ratio = 0.7,
    anchor_id = "block:9", idempotency_key = false })
  only_new_split_fields(spec)
  eq(spec.focus, true)
  eq(spec.direction, "horizontal")
  eq(spec.ratio, 0.7)
  eq(spec.anchor_id, "block:9")
  eq(spec.idempotency_key, nil)
  local c = spec.layout.block.options.command
  eq({ c[5], c[6], c[7], c[8], c[9] }, { "watch", "--session", "s1", "--interval", "120" })
end)

test("find_watcher finds the block labelled grove watch in list_blocks' result", function()
  local mine = { block_id = "block:2", label = grove.WATCH_LABEL, host_id = "h", placement = "window",
    flavor = "com.superlogical.terminal.shell", creator_name = "com.superlogical.terminal" }
  eq(grove.find_watcher({ blocks = { { block_id = "block:1", label = "zsh" }, mine } }), mine)
  eq(grove.find_watcher({ blocks = { { block_id = "block:1", label = "zsh" } } }), nil)
  eq(grove.find_watcher({ blocks = {} }), nil)
  eq(grove.find_watcher({}), nil)
  eq(grove.find_watcher(nil), nil)
end)

-- A stub of the part of `rex` start_watcher uses, with the server's shapes: list_blocks gives { blocks = ... },
-- new_split refuses a field its schema lacks and gives { anchor_id, block_ids, split_ids, revision }, and a failed
-- call returns nil and a message. fail_list makes list_blocks fail. As on the server, a stream is attached only to
-- its own session (s1) until session.attach_all (event_scope "all"); new_split elsewhere is a 409 before that.
local function stub_rex(fail_list)
  local opened, blocks, focused = {}, {}, {}
  local attached_all = false
  local session = {
    new_split = function(spec)
      if spec.session_id ~= "s1" and not attached_all then
        return nil, "stream is not attached to session " .. tostring(spec.session_id) .. " (status=409 code=conflict)"
      end
      for k in pairs(spec) do
        if not NEW_SPLIT_FIELDS[k] then return nil, "bad_request: unknown field " .. k end
      end
      opened[#opened + 1] = spec
      local id = "block:" .. #opened
      blocks[#blocks + 1] = { block_id = id, label = spec.layout.block.label, session = spec.session_id }
      return { anchor_id = "block:0", block_ids = { id }, split_ids = { "split:" .. #opened }, revision = #opened }
    end,
    list_blocks = function(args)
      if fail_list then return nil, "not_found" end
      local mine = {}
      for _, b in ipairs(blocks) do
        if b.session == args.session_id then mine[#mine + 1] = { block_id = b.block_id, label = b.label } end
      end
      return { blocks = mine }
    end,
    focus_block = function(args)
      focused[#focused + 1] = args
      return {}
    end,
  }
  local sessions = { { session_id = "s1", label = "one" }, { session_id = "s2", label = "two" } }
  local call = function(method, args)
    if method == "session.list" then return { sessions = sessions } end
    if method == "session.attach_all" then
      if args == nil or (args.event_scope ~= "all" and args.event_scope ~= "session") then
        return nil, 'session.attach_all request: event_scope must be "all" or "session" (status=400 code=bad_request)'
      end
      attached_all = args.event_scope == "all"
      return { sessions = sessions }
    end
    return nil, "not_found: " .. method
  end
  return { session = session, call = call }, opened, focused
end

local function with_rex(stub, fn)
  local saved = rawget(_G, "rex")
  rex = stub
  local ok, err = pcall(fn)
  rex = saved
  if not ok then error(err, 0) end
end

test("start_watcher in another session than the script's is refused until it attaches to all", function()
  local stub = stub_rex(false)
  local ok, err = pcall(with_rex, stub, function() grove.start_watcher("s2") end)
  eq(ok, false)
  eq(err:find("not attached", 1, true) ~= nil, true)
end)

test("start_watcher opens one watcher per session, and none when the session has one", function()
  local stub, opened = stub_rex(false)
  local first, again, event, other
  with_rex(stub, function()
    rex.call("session.attach_all", { event_scope = "all" })
    first = grove.start_watcher({ session_id = "s1" })
    again = grove.start_watcher("s1")
    event = grove.start_watcher({ session = { session_id = "s1" } })
    other = grove.start_watcher("s2")
  end)
  eq({ first.started, first.block }, { true, "block:1" })
  eq({ again.started, again.block }, { false, "block:1" })
  eq({ event.started, event.block }, { false, "block:1" })
  eq({ other.started, other.block }, { true, "block:2" })
  eq(#opened, 2)
  eq(opened[1].focus, false)
end)

test("start_watcher opens one when list_blocks fails: grove watch --session is one per session itself", function()
  local stub, opened = stub_rex(true)
  local r
  with_rex(stub, function() r = grove.start_watcher("s1") end)
  eq(r.started, true)
  eq(#opened, 1)
end)

test("start_watchers starts one in each session the server has", function()
  local stub, opened = stub_rex(false)
  local n, again
  with_rex(stub, function()
    n = grove.start_watchers()
    again = grove.start_watchers()
  end)
  eq(n, 2)
  eq(again, 0)
  eq({ opened[1].session_id, opened[2].session_id }, { "s1", "s2" })
end)

test("start_watcher without a session raises a sentence", function()
  local ok, err = pcall(grove.start_watcher, {})
  eq(ok, false)
  eq(err, "grove: no session to start a watcher in")
end)

test("start_watcher raises new_split's error as a sentence", function()
  local stub = stub_rex(false)
  stub.session.new_split = function() return nil, "conflict: too many blocks" end
  local ok, err = pcall(with_rex, stub, function() grove.start_watcher("s1") end)
  eq(ok, false)
  eq(err, "grove: could not open grove watch (conflict: too many blocks)")
end)

test("the grove: Watch action opens a watcher, focused, or focuses the one there", function()
  local stub, opened, focused = stub_rex(false)
  local actions = {}
  stub.action = function(a) actions[a.name] = a end
  local first, again
  with_rex(stub, function()
    grove.setup({ exec = function() return nil, "unused" end })
    first = actions.grove_watch.run({ session_id = "s1" })
    again = actions.grove_watch.run({ session_id = "s1" })
  end)
  eq({ first.started, again.started }, { true, false })
  eq(opened[1].focus, true)
  eq(opened[1].idempotency_key, nil)
  eq(focused, { { session_id = "s1", block_id = "block:1" } })
end)

test("grove: Here and grove: Rollout open grove here and grove rollout in a layer that waits for Enter", function()
  local stub = stub_rex(false)
  local layers, actions = {}, {}
  stub.action = function(a) actions[a.name] = a end
  stub.session.new_layer = function(spec)
    layers[#layers + 1] = spec
    return { layer_id = "layer:" .. #layers }
  end
  local here, rollout
  with_rex(stub, function()
    grove.setup({ exec = function() return nil, "unused" end })
    here = actions.grove_here.run({ session_id = "s1" })
    rollout = actions.grove_rollout.run({ session_id = "s1" })
  end)
  eq({ actions.grove_here.title, actions.grove_here.category }, { "grove: Here", "grove" })
  eq({ actions.grove_rollout.title, actions.grove_rollout.category }, { "grove: Rollout", "grove" })
  for i, view in ipairs({ "here", "rollout" }) do
    local spec, block = layers[i], layers[i].layout.block
    eq({ spec.session_id, spec.focus == true, block.label }, { "s1", "true", "grove " .. view })
    eq(block.options.command, { "/bin/sh", "-c", grove.LAYER_SH, "grove", "always", view })
  end
  eq({ here.layer.layer_id, rollout.layer.layer_id }, { "layer:1", "layer:2" })
  local ok, err = pcall(with_rex, stub, function() actions.grove_here.run({}) end)
  eq({ ok, err }, { false, "grove: no session to open a layer in" })
end)

local function in_tmp(script)
  -- USER names nobody, so /etc/profiles/per-user/$u/bin is absent; HOME is the temporary directory.
  return "cd " .. grove.shq(tmp) .. " && env -i HOME=" .. grove.shq(tmp) .. " USER=grove-test-nobody PATH="
    .. grove.shq(tmp .. "/sys") .. " " .. script
end
local function argv_line(argv)
  local words = {}
  for i, a in ipairs(argv) do words[i] = grove.shq(a) end
  return table.concat(words, " ")
end

test("LAYER_SH without grove says so and exits 127", function()
  local out, rc = sh(in_tmp(argv_line(grove.layer_spec("s", "l", { "show", "x" }, "always").layout.block.options.command)) .. " </dev/null")
  eq(rc, 127)
  assert(out:find("grove is not installed on ", 1, true), out)
  assert(out:find("Press Enter to close.", 1, true), out)
end)

-- HOST_SH replaces PATH and LAYER_SH prepends to it, both with ~/.nix-profile/bin: the stub goes there.
local stub_dir = tmp .. "/.nix-profile/bin"
assert(os.execute("mkdir -p " .. grove.shq(stub_dir)) == 0)
local stub = assert(io.open(stub_dir .. "/grove", "w"))
-- With STUB_LOG set, it logs its arguments and plays the inbox: `--help` names --cached (unless STUB_OLD), `--cached`
-- prints STUB_OUT, and a full read sleeps STUB_SLEEP seconds, then logs `done`.
stub:write([[#!/bin/sh
if [ "$*" = "watch --help" ]; then
  [ -z "$STUB_NO_WATCH" ] || { echo "error: unrecognized subcommand 'watch'" >&2; exit 2; }
  echo "Usage: grove watch"; exit 0
fi
if [ -n "$STUB_LOG" ]; then
  echo "$*" >>"$STUB_LOG"
  case "$*" in
  "inbox --help") [ -n "$STUB_OLD" ] || echo "      --cached  Print the inbox the last full read saved"; exit 0 ;;
  "inbox --cached --json") printf '%s\n' "$STUB_OUT"; exit "${STUB_RC:-0}" ;;
  "inbox --json"|"inbox --no-wait --json") [ -z "$STUB_SLEEP" ] || sleep "$STUB_SLEEP"; echo done >>"$STUB_LOG"; echo full; exit "${STUB_RC:-0}" ;;
  esac
fi
printf 'stub grove:'
for a; do printf ' [%s]' "$a"; done
echo
exit ${STUB_RC:-0}
]])
stub:close()
assert(os.execute("chmod +x " .. grove.shq(stub_dir .. "/grove")) == 0)

test("LAYER_SH runs grove ARGS as words and waits after it (always)", function()
  local cmd = grove.layer_spec("s", "l", { "do", "pin:h:/a b:pattern kit", "--rev", "r1" }, "always").layout.block.options.command
  local out, rc = sh(in_tmp(argv_line(cmd)) .. " </dev/null")
  eq(rc, 0)
  assert(out:find("stub grove: [do] [pin:h:/a b:pattern kit] [--rev] [r1]", 1, true), out)
  assert(out:find("grove do: exit 0 (done). Press Enter to close.", 1, true), out)
end)

test("LAYER_SH passes an id with shell metacharacters as one word", function()
  local id = [[pin:h:/a b:x'; touch pwned; $(touch pwned2) `id` "q"]]
  local cmd = grove.layer_spec("s", "l", { "show", id }, "always").layout.block.options.command
  local out, rc = sh(in_tmp(argv_line(cmd)) .. " </dev/null")
  eq(rc, 0)
  assert(out:find("stub grove: [show] [" .. id .. "]", 1, true), out)
  local f = io.open(tmp .. "/pwned", "r") or io.open(tmp .. "/pwned2", "r")
  assert(f == nil, "a word ran as a command")
end)

test("LAYER_SH passes grove's exit status on and names 10", function()
  local cmd = grove.layer_spec("s", "l", { "do", "x" }, "always").layout.block.options.command
  local out, rc = sh(in_tmp("STUB_RC=10 " .. argv_line(cmd)) .. " </dev/null")
  eq(rc, 10)
  assert(out:find("grove do: exit 10 (not run: a person has to decide)", 1, true), out)
end)

test("LAYER_SH for the dashboard waits only on failure", function()
  local cmd = grove.layer_spec("s", "l", {}, "failure").layout.block.options.command
  local out, rc = sh(in_tmp(argv_line(cmd)) .. " </dev/null")
  eq(rc, 0)
  eq(out, "stub grove:\n")
  out, rc = sh(in_tmp("STUB_RC=1 " .. argv_line(cmd)) .. " </dev/null")
  eq(rc, 1)
  assert(out:find("grove: exit 1 (failed). Press Enter to close.", 1, true), out)
end)

test("WATCH_SH runs grove watch, and waits only when it fails", function()
  local cmd = grove.watcher_spec("s1").layout.block.options.command
  local out, rc = sh(in_tmp(argv_line(cmd)) .. " </dev/null")
  eq(rc, 0)
  eq(out, "stub grove: [watch] [--session] [s1]\n")
  out, rc = sh(in_tmp("STUB_RC=1 " .. argv_line(cmd)) .. " </dev/null")
  eq(rc, 1)
  assert(out:find("grove watch: exit 1 (failed). Press Enter to close.", 1, true), out)
end)

test("WATCH_SH with a grove before grove watch exits 0 at once, quietly, so the block closes", function()
  local cmd = grove.watcher_spec("s1").layout.block.options.command
  local out, rc = sh(in_tmp("STUB_NO_WATCH=1 " .. argv_line(cmd)) .. " </dev/null 2>&1")
  eq(rc, 0)
  eq(out, "")
end)

test("HOST_SH runs the tool from PATH, or exits 127 with a sentence on stderr", function()
  local out, rc = sh(in_tmp(argv_line(grove.host_argv({ "grove", "inbox", "--json" }))))
  eq(rc, 0)
  eq(out, "stub grove: [inbox] [--json]\n")
  out, rc = sh(in_tmp(argv_line(grove.host_argv({ "no-such-tool-here" })) .. " 2>&1"))
  eq(rc, 127)
  assert(out:find("no-such-tool-here is not installed on ", 1, true), out)
end)

-- INBOX_SH needs grep, sleep and setsid or nohup; HOST_SH's PATH may have none of them (the Nix build's sandbox has
-- only /bin/sh), so they go next to the stub.
local linked = {}
for _, tool in ipairs({ "grep", "sleep", "setsid", "nohup", "cat" }) do
  local path = io.popen("command -v " .. tool):read("*l")
  if path and path:match("^/") then
    assert(os.execute("ln -s " .. grove.shq(path) .. " " .. grove.shq(stub_dir .. "/" .. tool)) == 0)
    linked[#linked + 1] = tool
  end
end

local function read_log(path)
  local f = io.open(path, "r")
  if f == nil then return "" end
  local text = f:read("*a")
  f:close()
  return text
end

local function wait_for(path, text)
  for _ = 1, 50 do
    if read_log(path):find(text, 1, true) then return true end
    sh("sleep 0.1")
  end
  return false
end

local function inbox_sh(env)
  local words = {}
  for k, v in pairs(env) do words[#words + 1] = k .. "=" .. grove.shq(v) end
  table.sort(words)
  return sh(in_tmp(table.concat(words, " ") .. " " .. argv_line(grove.host_argv(grove.inbox_argv()))) .. " 2>&1")
end

test("INBOX_SH prints the saved inbox and its exit, and starts a full read it does not wait for", function()
  local log = tmp .. "/log1"
  local out, rc = inbox_sh({ STUB_LOG = log, STUB_RC = "10", STUB_SLEEP = "1",
    STUB_OUT = '{"schema": "grove/1", "command": "inbox", "cached": true, "items": []}' })
  eq(rc, 10)
  eq(out, '{"schema": "grove/1", "command": "inbox", "cached": true, "items": []}\n')
  assert(not read_log(log):find("done", 1, true), "it waited for the full read: " .. read_log(log))
  assert(wait_for(log, "done"), "the full read never finished: " .. read_log(log))
  eq(read_log(log), "inbox --help\ninbox --cached --json\ninbox --no-wait --json\ndone\n")
  os.remove(log)
end)

test("INBOX_SH starts no second read when grove just read in full (nothing was saved)", function()
  local log = tmp .. "/log2"
  local out, rc = inbox_sh({ STUB_LOG = log, STUB_OUT = '{"schema": "grove/1", "command": "inbox", "items": []}' })
  eq(rc, 0)
  eq(out, '{"schema": "grove/1", "command": "inbox", "items": []}\n')
  sh("sleep 0.3")
  eq(read_log(log), "inbox --help\ninbox --cached --json\n")
  os.remove(log)
end)

test("INBOX_SH with a grove before --cached reads in full, in the foreground", function()
  local log = tmp .. "/log3"
  local out, rc = inbox_sh({ STUB_LOG = log, STUB_OLD = "1", STUB_RC = "3" })
  eq(rc, 3)
  eq(out, "full\n")
  eq(read_log(log), "inbox --help\ninbox --json\ndone\n")
  os.remove(log)
end)

for _, tool in ipairs(linked) do os.remove(stub_dir .. "/" .. tool) end

test("INBOX_SH without grove says so and exits 127", function()
  os.rename(stub_dir .. "/grove", stub_dir .. "/grove.off")
  local out, rc = inbox_sh({})
  os.rename(stub_dir .. "/grove.off", stub_dir .. "/grove")
  eq(rc, 127)
  assert(out:find("grove is not installed on ", 1, true), out)
end)

test("WATCH_SH without grove exits 0 at once, quietly", function()
  os.rename(stub_dir .. "/grove", stub_dir .. "/grove.off")
  local out, rc = sh(in_tmp(argv_line(grove.watcher_spec("s1").layout.block.options.command)) .. " </dev/null 2>&1")
  os.rename(stub_dir .. "/grove.off", stub_dir .. "/grove")
  eq(rc, 0)
  eq(out, "")
end)

os.execute("rm -f " .. grove.shq(stub_dir .. "/grove") .. " && rmdir " .. grove.shq(stub_dir) .. " "
  .. grove.shq(tmp .. "/.nix-profile") .. " && rm -f " .. grove.shq(tmp .. "/sys/uname") .. " && rmdir "
  .. grove.shq(tmp .. "/sys") .. " " .. grove.shq(tmp))

io.write(string.format("\n%d tests, %d failed\n", count, failures))
os.exit(failures == 0 and 0 or 1)
