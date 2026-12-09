-- Sourced before the bindings. hl.bind and hl.gesture are wrapped so Settings > Shortcuts can
-- list, change, turn off and add shortcuts, and the launcher can find and run one.
--
-- A default bind carries a stable `id` (`area.action`; a family member `family/member`, member =
-- what is printed on the key, e.g. workspace.go/1). Ids are permanent once shipped: they key the
-- user's changes. An id may list several keys (hl.bind({ "SUPER + RETURN", "SUPER + T" }, ...)),
-- and hl.bind with an id already known defines it again (its old binds go first), which is how
-- mars-core re-runs mars_bind_workspace_keys(). Binds without an id work as plain hl.bind.
-- mars_bind_forget(id) unbinds an id and drops it from the list (bindings/dictate.lua, when the
-- Copilot key is given to something else).
--
-- The user's changes: $XDG_CONFIG_HOME/mars/shortcuts.lua, data only, written by mars-core from
-- shortcuts.toml next to it, read here with loadfile in an empty environment (never source()d,
-- so saving it doesn't reload Hyprland). `keys[id]` is an id's whole list of keys ({} = off),
-- `modifiers[family]` moves a family's members to other held modifiers, `added` are the user's
-- own shortcuts (group "Your shortcuts", bound last by mars_bind_added()). A combo the user gave
-- to a shortcut is taken from a default that has it; a default left with no keys is "taken".
-- Kept ids, mouse binds and gestures always keep their defaults. A broken file means defaults
-- and a line in the error bar (mars_shortcuts_problem, raised at the end of bindings.lua); a
-- user combo Hyprland can't bind gives that id its defaults. mars_apply_shortcuts() (hyprctl
-- eval) reads the file again and binds every id again in declaration order; it answers with the
-- problem, if there is one.
--
-- `hyprctl binds` has no room for groups and `hyprctl eval` answers only "ok", so
-- mars_write_binding_groups(path) writes a file mars-core reads, one line per bound combo in
-- declaration order (an id with none gets one line with empty KEYS):
-- KEYS<tab>GROUP<tab>DEMO<tab>DESCRIPTION<tab>ID<tab>STATE<tab>DEFAULTS<tab>FAMILY<tab>KEPT
-- STATE is default, changed, off, added or taken; DEFAULTS the default combos joined by spaces;
-- KEPT is "kept" for an id the user can't change (KEPT below, every dictation.*), else empty.
-- Then described binds without an id as "KEYS<tab>GROUP<tab>DEMO", and gestures without one as
-- "MODS+gesture:FINGERS:DIRECTION<tab>GROUP<tab>DEMO<tab>DESCRIPTION". mars_bind_group("Windows")
-- names the group of the binds after it; `demo` names the scene the page plays (both are taken
-- out before Hyprland sees the options). mars_gesture_note({...}) lists a gesture mars-core
-- follows itself. mars_run_binding("SUPER+SHIFT+code:10") runs what a combo is bound to. KEYS
-- are named as name() below.

local bind = mars_bind_unwrapped or hl.bind -- (wrap once, should this file run twice in one state)
mars_bind_unwrapped = bind
local gesture = mars_gesture_unwrapped or hl.gesture
mars_gesture_unwrapped = gesture

local MODS = { SUPER = "SUPER", WIN = "SUPER", LOGO = "SUPER", MOD4 = "SUPER",
    CTRL = "CTRL", CONTROL = "CTRL", ALT = "ALT", MOD1 = "ALT", SHIFT = "SHIFT" }
local ORDER = { "SUPER", "CTRL", "ALT", "SHIFT" }
local ADDED_GROUP = "Your shortcuts"
local KEPT = { ["shell.apply-updates"] = true, ["shell.power-menu"] = true, ["media.sleep"] = true }

-- who wins a combo: kept and mouse binds, then the user's combos (the first one), then defaults
local FIXED, USER, DEFAULT = 3, 2, 1

-- the most the user's file may hold, and the steps it may take to build its table
local MAX_COMBOS, MAX_ADDED, MAX_NAME, MAX_RUN, MAX_STEPS = 32, 200, 200, 4096, 1000000

-- "CTRL + SUPER + PRINT" -> "SUPER+CTRL+print": modifiers in one order, the key lowercase
-- (the launcher names them the same way from `hyprctl binds`)
local function name(keys)
    local held, key = {}, ""
    for part in keys:gmatch("[^+]+") do
        local word = part:match("^%s*(.-)%s*$")
        local mod = MODS[word:upper()]
        if mod then held[mod] = true else key = word:lower() end
    end
    local out = {}
    for _, mod in ipairs(ORDER) do
        if held[mod] then out[#out + 1] = mod end
    end
    out[#out + 1] = key
    return table.concat(out, "+")
end

-- "SUPER + code:10" -> "code:10", as spelled
local function key_of(keys)
    return (keys:match("([^+]+)$") or ""):match("^%s*(.-)%s*$")
end

local function spelled(combo)
    return (combo:gsub("%+", " + "))
end

local actions = {}  -- combo -> action of binds without an id
local plain = {}    -- groups file lines of described binds and gestures without an id
local entries = {}  -- id -> shortcut
local order = {}    -- ids in declaration order
local holders = {}  -- combo -> { [shortcut] = rank }
local mine = { keys = {}, modifiers = {}, added = {} }
local group = "Other"

function mars_bind_group(title)
    group = title
end

local function noted(line)
    mars_shortcuts_problem = (mars_shortcuts_problem and mars_shortcuts_problem .. "\n" or "")
        .. "Shortcuts: " .. line
end

-- opts without the fields only this file reads
local function passed(opts, ...)
    local out = {}
    for k, v in pairs(opts) do out[k] = v end
    for _, field in ipairs({ ... }) do out[field] = nil end
    return out
end

-- The user's file ------------------------------------------------------------------------

local function mine_path()
    local config = os.getenv("XDG_CONFIG_HOME")
    if config == nil or config == "" then
        config = os.getenv("HOME") .. "/.config"
    end
    return config .. "/mars/shortcuts.lua"
end

local function list_of(value, max)
    if type(value) ~= "table" then return nil end
    local count = 0
    for _ in pairs(value) do count = count + 1 end
    if count ~= #value or count > max then return nil end
    return value
end

local function combo_of(value)
    if type(value) ~= "string" or #value > 100 or not value:match("^[%w_:+ ]+$") then return nil end
    local keys = 0
    for part in (value .. "+"):gmatch("([^+]*)%+") do
        local word = part:match("^%s*(.-)%s*$")
        if word == "" or word:find("%s") then return nil end
        if not MODS[word:upper()] then keys = keys + 1 end
    end
    if keys ~= 1 then return nil end
    return name(value)
end

local function combos_of(value)
    local list = list_of(value, MAX_COMBOS)
    if not list then return nil end
    local out = {}
    for i, raw in ipairs(list) do
        out[i] = combo_of(raw)
        if not out[i] then return nil end
    end
    return out
end

local function modifiers_of(value)
    if type(value) ~= "string" or #value > 40 then return nil end
    local held, count = {}, 0
    for word in value:gmatch("[^+]+") do
        local mod = MODS[word:match("^%s*(.-)%s*$"):upper()]
        if not mod then return nil end
        held[mod], count = true, count + 1
    end
    if count == 0 then return nil end
    local out = {}
    for _, mod in ipairs(ORDER) do
        if held[mod] then out[#out + 1] = mod end
    end
    return table.concat(out, "+")
end

local function id_of(value)
    return type(value) == "string" and #value <= 100 and value:match("^[%w._/-]+$") and value or nil
end

local function text_of(value, max)
    return type(value) == "string" and #value > 0 and #value <= max and value or nil
end

local function shaped(data)
    if type(data) ~= "table" then return nil, "it doesn't return a table" end
    local out = { keys = {}, modifiers = {}, added = {} }
    if data.keys ~= nil then
        if type(data.keys) ~= "table" then return nil, "keys isn't a table" end
        for id, list in pairs(data.keys) do
            local combos = id_of(id) and combos_of(list)
            if not combos then return nil, "keys[" .. tostring(id) .. "] isn't a list of keys" end
            out.keys[id] = combos
        end
    end
    if data.modifiers ~= nil then
        if type(data.modifiers) ~= "table" then return nil, "modifiers isn't a table" end
        for id, mods in pairs(data.modifiers) do
            local held = id_of(id) and modifiers_of(mods)
            if not held then return nil, "modifiers[" .. tostring(id) .. "] isn't modifiers" end
            out.modifiers[id] = held
        end
    end
    if data.added ~= nil then
        local list = list_of(data.added, MAX_ADDED)
        if not list then return nil, "added isn't a list" end
        local seen = {}
        for i, item in ipairs(list) do
            local ok = type(item) == "table"
            local added = {
                id = ok and id_of(item.id),
                name = ok and text_of(item.name, MAX_NAME),
                run = ok and text_of(item.run, MAX_RUN),
                keys = ok and combos_of(item.keys or {}),
            }
            if not (added.id and added.name and added.run and added.keys) or seen[added.id] then
                return nil, "added[" .. i .. "] isn't a shortcut"
            end
            seen[added.id] = true
            out.added[i] = added
        end
    end
    return out
end

local function read_mine()
    local none = { keys = {}, modifiers = {}, added = {} }
    local path = mine_path()
    local file = io.open(path, "r")
    if not file then return none end
    file:close()
    local chunk, err = loadfile(path, "t", {})
    local data
    if chunk then
        local run = coroutine.create(chunk)
        if debug and debug.sethook then
            debug.sethook(run, function() error("it runs too long", 0) end, "", MAX_STEPS)
        end
        local ok, result = coroutine.resume(run)
        if ok and coroutine.status(run) == "dead" then
            data = result
        else
            err = ok and "it doesn't finish" or tostring(result)
        end
    end
    local shape
    if err == nil then
        shape, err = shaped(data)
    end
    if not shape then
        noted("your changes couldn't be read (" .. tostring(err) .. "), so every shortcut has its default keys")
        return none
    end
    return shape
end

-- The registry ---------------------------------------------------------------------------

local function kept(id)
    return KEPT[id] or id:match("^dictation%.") ~= nil
end

local function without(list, value)
    for i, item in ipairs(list) do
        if item == value then
            table.remove(list, i)
            return
        end
    end
end

local function released(entry)
    for combo, handle in pairs(entry.handles or {}) do
        handle:remove()
        if holders[combo] then holders[combo][entry] = nil end
    end
    entry.handles, entry.keys = {}, {}
end

-- `by` wins the combo
local function dropped(entry, combo, by)
    entry.handles[combo]:remove()
    entry.handles[combo] = nil
    holders[combo][entry] = nil
    without(entry.keys, combo)
    if entry.rank == USER then
        noted(combo .. " is kept for " .. by.description .. ", so " .. entry.description .. " doesn't have it")
    end
end

-- the shortcut that keeps `combo` from one of `rank`, if any
local function keeper(combo, rank)
    for other, other_rank in pairs(holders[combo] or {}) do
        if other_rank > rank or (other_rank == USER and rank == USER) then return other end
    end
end

-- Binds the combos no other shortcut keeps and takes them from lower ranks. With `whole`, one
-- combo Hyprland refuses unbinds the rest before anything is taken. Returns the first refused.
-- A release bind neither takes nor yields a combo: it isn't a press of it.
local function claimed(entry, combos, rank, whole)
    local got, kept_by, refused = {}, {}, nil
    for _, c in ipairs(combos) do
        local by = not entry.release and keeper(c.combo, rank)
        if by then
            kept_by[#kept_by + 1] = { combo = c.combo, by = by }
        elseif not entry.handles[c.combo] and not got[c.combo] then
            local extra = entry.extra or { n = 0 }
            local ok, handle = pcall(bind, c.keys, entry.action, entry.opts, table.unpack(extra, 1, extra.n))
            if ok and handle ~= nil then
                got[c.combo] = handle
                got[#got + 1] = c.combo
            else
                refused = refused or c.combo
            end
        end
    end
    if refused and whole then
        for _, combo in ipairs(got) do got[combo]:remove() end
        return refused
    end
    for _, combo in ipairs(got) do
        if not entry.release then
            local holding = holders[combo] or {}
            for other, other_rank in pairs(holding) do
                if other_rank < rank then dropped(other, combo, entry) end
            end
            holding[entry] = rank
            holders[combo] = holding
        end
        entry.handles[combo] = got[combo]
        entry.keys[#entry.keys + 1] = combo
    end
    if rank == USER then
        for _, k in ipairs(kept_by) do
            noted(k.combo .. " is used by " .. k.by.description .. ", so " .. entry.description .. " doesn't have it")
        end
    end
    return refused
end

-- the combos an id wants ({ combo, keys as Hyprland is given them }), and whether the user set them
local function wanted(entry)
    if entry.added then return entry.defaults, true end
    if entry.fixed then return entry.defaults, false end
    local own = mine.keys[entry.id]
    if own then
        local as_default = {}
        for _, default in ipairs(entry.defaults) do as_default[default.combo] = default.keys end
        local out = {}
        for i, combo in ipairs(own) do
            out[i] = { combo = combo, keys = as_default[combo] or spelled(combo) }
        end
        return out, true
    end
    local mods = entry.family and mine.modifiers[entry.family]
    if mods then
        local out = {}
        for i, default in ipairs(entry.defaults) do
            local keys = spelled(mods) .. " + " .. key_of(default.keys)
            out[i] = { combo = name(keys), keys = keys }
        end
        return out, true
    end
    return entry.defaults, false
end

local function bound(entry)
    local combos, users = wanted(entry)
    entry.rank = entry.fixed and FIXED or (users and USER or DEFAULT)
    entry.state = nil
    if entry.added then
        entry.state = "added"
    elseif users then
        entry.state = #combos == 0 and "off" or "changed"
    end
    local whole = entry.rank == USER and not entry.added
    local refused = claimed(entry, combos, entry.rank, whole)
    if refused and entry.added then
        noted("Hyprland can't bind " .. refused .. " for " .. entry.description)
    elseif refused and whole then
        noted("Hyprland can't bind " .. refused .. ", so " .. entry.description .. " has its default keys")
        entry.rank, entry.state = DEFAULT, nil
        claimed(entry, entry.defaults, DEFAULT, false)
    end
end

local function registered(id)
    local entry = entries[id]
    if entry then
        released(entry)
    else
        entry = { id = id, handles = {}, keys = {} }
        entries[id] = entry
        order[#order + 1] = id
    end
    return entry
end

local function defined(keys, action, opts, ...)
    local entry = registered(opts.id)
    entry.kind = "bind"
    entry.group, entry.description, entry.demo = group, opts.description or "", opts.demo or ""
    entry.action, entry.opts, entry.extra = action, passed(opts, "id", "demo"), table.pack(...)
    entry.mouse, entry.release = opts.mouse, opts.release
    entry.fixed = kept(opts.id) or opts.mouse or opts.release
    entry.family = opts.id:match("^(.+)/[^/]+$")
    entry.defaults = {}
    for _, one in ipairs(type(keys) == "table" and keys or { keys }) do
        entry.defaults[#entry.defaults + 1] = { combo = name(one), keys = one }
    end
    bound(entry)
    local first = entry.keys[1]
    return first and entry.handles[first] or nil
end

hl.bind = function(keys, action, opts, ...)
    if type(opts) == "table" and opts.id ~= nil then
        return defined(keys, action, opts, ...)
    end
    local described = type(opts) == "table" and opts.description ~= nil
    if type(keys) == "string" and described and not opts.release then
        plain[#plain + 1] = name(keys) .. "\t" .. group .. "\t" .. (opts.demo or "")
    end
    if type(keys) == "string" and not (type(opts) == "table" and (opts.release or opts.mouse)) then
        actions[name(keys)] = action
    end
    if type(opts) == "table" and opts.demo ~= nil then
        opts = passed(opts, "demo")
    end
    return bind(keys, action, opts, ...)
end

function mars_bind_forget(id)
    local entry = entries[id]
    if not entry then return end
    released(entry)
    entries[id] = nil
    without(order, id)
end

function mars_gesture_note(opts)
    local keys = name((opts.mods and opts.mods .. " + " or "") .. "gesture:" .. opts.fingers .. ":" .. opts.direction)
    if opts.id ~= nil then
        local entry = registered(opts.id)
        entry.kind, entry.fixed = "gesture", true
        entry.group, entry.description, entry.demo = group, opts.description or "", opts.demo or ""
        entry.defaults = { { combo = keys, keys = keys } }
        entry.keys = { keys }
    elseif opts.description ~= nil then
        plain[#plain + 1] = keys .. "\t" .. group .. "\t" .. (opts.demo or "") .. "\t" .. opts.description
    end
end

hl.gesture = function(opts, ...)
    if type(opts) ~= "table" then return gesture(opts, ...) end
    mars_gesture_note(opts)
    return gesture(passed(opts, "description", "demo", "id"), ...)
end

-- The user's own shortcuts, after every default; the ones bound last time go first
function mars_bind_added()
    for i = #order, 1, -1 do
        local entry = entries[order[i]]
        if entry.added then
            released(entry)
            entries[entry.id] = nil
            table.remove(order, i)
        end
    end
    for _, item in ipairs(mine.added) do
        if entries[item.id] then
            noted(item.name .. " has the id " .. item.id .. ", which a shortcut of Mars has")
        else
            local entry = registered(item.id)
            entry.kind, entry.added = "bind", true
            entry.group, entry.description, entry.demo = ADDED_GROUP, item.name, ""
            entry.action = hl.dsp.exec_cmd(item.run)
            entry.opts = { description = item.name }
            entry.defaults = {}
            for _, combo in ipairs(item.keys) do
                entry.defaults[#entry.defaults + 1] = { combo = combo, keys = spelled(combo) }
            end
            bound(entry)
        end
    end
end

function mars_apply_shortcuts()
    mars_shortcuts_problem = nil
    mine = read_mine()
    for _, id in ipairs(order) do
        if entries[id].kind == "bind" then released(entries[id]) end
    end
    holders = {}
    for _, id in ipairs(order) do
        local entry = entries[id]
        if entry.kind == "bind" and not entry.added then bound(entry) end
    end
    mars_bind_added()
    if mars_shortcuts_problem then error(mars_shortcuts_problem, 0) end
end

local function state_of(entry)
    if entry.state then return entry.state end
    if #entry.keys == 0 and #entry.defaults > 0 then return "taken" end
    return "default"
end

local function one_line(text)
    return (text:gsub("%c", " "))
end

function mars_write_binding_groups(path)
    local lines = {}
    for _, id in ipairs(order) do
        local entry = entries[id]
        local defaults = {}
        if not entry.added then
            for i, default in ipairs(entry.defaults) do defaults[i] = default.combo end
        end
        local fields = table.concat({ one_line(entry.group), one_line(entry.demo), one_line(entry.description),
            id, state_of(entry), table.concat(defaults, " "), entry.family or "",
            not entry.added and kept(id) and "kept" or "" }, "\t")
        if #entry.keys == 0 then
            lines[#lines + 1] = "\t" .. fields
        end
        for _, combo in ipairs(entry.keys) do
            lines[#lines + 1] = combo .. "\t" .. fields
        end
    end
    for _, line in ipairs(plain) do lines[#lines + 1] = line end
    local file = assert(io.open(path, "w"))
    file:write(table.concat(lines, "\n"), "\n")
    file:close()
end

function mars_run_binding(keys)
    local combo = name(keys)
    local action, rank = actions[combo], 0
    for entry, held_rank in pairs(holders[combo] or {}) do
        if not entry.mouse and held_rank > rank then
            action, rank = entry.action, held_rank
        end
    end
    if type(action) == "function" then
        action()
    elseif action ~= nil then
        hl.dispatch(action)
    end
end

mars_shortcuts_problem = nil
mine = read_mine()
