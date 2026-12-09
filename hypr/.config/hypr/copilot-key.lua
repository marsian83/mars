-- The Copilot key isn't a key of its own: its firmware sends a fixed sequence, modifiers then a
-- trigger (Super+Shift+F23 on most laptops), and either holds it while the key is down or sends
-- the press and the release at once. The record ($XDG_STATE_HOME/mars/copilot-key.json) says
-- which, on this machine:
--   {"version":1,"device":"at-translated-set-2-keyboard","press":[125,42,193],"holds":true,
--    "burst_ms":3,"default":"dictation"}
-- press: evdev codes in arrival order, the last the trigger; device: the keyboard as `hyprctl
-- devices` names it; burst_ms: the largest gap seen inside the sequence; default: what the key is
-- for until Settings says otherwise, decided by the installer ("right_ctrl" where dictation can't
-- run; missing: "dictation"). Without a record the key is the one this file was written on
-- (Super+Shift+F23, held) and stays dictation's.
--
-- What it is for: [input] copilot_key in ~/.config/mars/settings.toml, "dictation", "right_ctrl"
-- or "super_shift"; unset or anything else, the record's default. Dictation binds the sequence
-- (bindings/dictate.lua); the other two have mars-copilot rewrite it into those keys on that
-- keyboard (src/hypr/plugins/mars-copilot).
--
-- mars_copilot_key, for the binds and for mars-dictate's Esc:
--   recorded  whether a record was read
--   combo     the sequence as a bind names it ("SUPER + SHIFT + code:201"); trigger its last key
--   escape    Esc as it arrives while the key is held for dictation ("SUPER + SHIFT + Escape"),
--             nil when it needs no chord of its own
--   holds     whether the firmware holds the sequence while the key is down
--   wanted    what it is set to do (the setting, else default); default the record's default
--   choice    what it does now: wanted, or dictation where the rewrite can't be had; wanted while the
--             reload this run asked for loads mars-copilot (that reload's pass says what came of it)
--   installed whether mars-copilot is loaded (hl.plugin.mars_copilot), or is being loaded
-- Runs again from outside Hyprland after a change: hyprctl eval 'mars_run_again([[copilot-key.lua]])'.

local CHOICES = { dictation = true, right_ctrl = true, super_shift = true }
local MODIFIERS = { [29] = "CTRL", [97] = "CTRL", [42] = "SHIFT", [54] = "SHIFT",
    [56] = "ALT", [100] = "ALT", [125] = "SUPER", [126] = "SUPER" }
local ORDER = { "SUPER", "CTRL", "ALT", "SHIFT" }
local MAX_KEYS, MAX_CODE, MAX_BURST_MS = 8, 767, 1000

local function state_dir()
    local state = os.getenv("XDG_STATE_HOME")
    if state == nil or state == "" then
        state = os.getenv("HOME") .. "/.local/state"
    end
    return state .. "/mars/"
end

local function read_all(path)
    local file = io.open(path, "r")
    if not file then return nil end
    local text = file:read("a")
    file:close()
    return text
end

local function recorded_key()
    local text = read_all(state_dir() .. "copilot-key.json")
    if not text or tonumber(text:match('"version"%s*:%s*(%d+)')) ~= 1 then return nil end
    local device = text:match('"device"%s*:%s*"([^"\\]+)"')
    local list = text:match('"press"%s*:%s*%[([%d%s,]*)%]')
    local holds = text:match('"holds"%s*:%s*(%a+)')
    if not device or not list or (holds ~= "true" and holds ~= "false") then return nil end
    local press = {}
    for code in list:gmatch("%d+") do
        press[#press + 1] = tonumber(code)
    end
    if #press == 0 or #press > MAX_KEYS then return nil end
    for i, code in ipairs(press) do
        if code < 1 or code > MAX_CODE or (MODIFIERS[code] ~= nil) ~= (i < #press) then return nil end
    end
    local burst = tonumber(text:match('"burst_ms"%s*:%s*(%d+)')) or 0
    local default = text:match('"default"%s*:%s*"([%a_]+)"')
    return { device = device, press = press, holds = holds == "true", burst_ms = math.min(burst, MAX_BURST_MS),
        default = default == "right_ctrl" and "right_ctrl" or "dictation" }
end

local record = recorded_key()
local default = record and record.default or "dictation"
local chosen = dofile(mars_hypr_dir .. "mars-settings.lua")("input").copilot_key
local wanted = CHOICES[chosen] and chosen or default

-- The other two need a record and mars-copilot, which is asked for only for them: a machine without the
-- key, or with it on dictation, never loads it, and a reload that no longer asks unloads it. Hyprland loads
-- what was asked for after a config pass and reloads, so the next pass finds it. Run again from outside
-- (Settings), this file asks for that reload itself: a reload starts Lua afresh, so only a run again finds
-- mars_copilot_key already set. Until then, or when it can't be had, the key stays dictation's
local choice, problem, loading = "dictation", nil, false
if record and wanted ~= "dictation" then
    local plugin = os.getenv("HOME") .. "/.local/share/mars/plugins/mars-copilot.so"
    local built = io.open(plugin, "r")
    if built then
        built:close()
        hl.plugin.load(plugin)
        if mars_copilot_key ~= nil and not hl.plugin.mars_copilot then
            hl.dispatch(hl.dsp.reload_config())
            loading = true
        end
    end
elseif mars_copilot_key ~= nil and hl.plugin.mars_copilot then
    hl.dispatch(hl.dsp.reload_config())
end
if hl.plugin.mars_copilot then
    local rewrite = record ~= nil and wanted ~= "dictation"
    local ok, why = hl.plugin.mars_copilot.set(rewrite and {
        device = record.device,
        press = record.press,
        holds = record.holds,
        burst_ms = record.burst_ms,
        act = wanted,
    } or { act = "none" })
    if ok then
        choice = rewrite and wanted or "dictation"
    else
        problem = "Copilot key: " .. tostring(why)
    end
end
if loading then choice = wanted end

local held, trigger = { SUPER = true, SHIFT = true }, "code:201"
if record then
    held = {}
    for i = 1, #record.press - 1 do
        held[MODIFIERS[record.press[i]]] = true
    end
    trigger = "code:" .. (record.press[#record.press] + 8)
end
local mods = {}
for _, mod in ipairs(ORDER) do
    if held[mod] then mods[#mods + 1] = mod end
end
local holds = not record or record.holds
local prefix = #mods > 0 and table.concat(mods, " + ") .. " + " or ""

mars_copilot_key = {
    recorded = record ~= nil,
    combo = prefix .. trigger,
    trigger = trigger,
    escape = choice == "dictation" and holds and prefix ~= "" and prefix .. "Escape" or nil,
    holds = holds,
    wanted = wanted,
    choice = choice,
    default = default,
    installed = hl.plugin.mars_copilot ~= nil or loading,
}

if mars_bind_dictation then mars_bind_dictation() end

if problem then error(problem, 0) end
