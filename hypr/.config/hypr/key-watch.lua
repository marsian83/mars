-- Two keys only show themselves when pressed: a built-in keyboard always claims a number pad, and a
-- Copilot key is no key of its own (copilot-key.lua). This hears the keys and tells mars-core when
-- one of the two is let go, as Hyprland events:
--   custom>>mars-key number-pad KEYBOARD
--   custom>>mars-key copilot HOLDS BURST_MS CODE,CODE,... KEYBOARD
--   custom>>mars-key copilot-slow KEYBOARD
-- (copilot-slow: like it, but too slow to tell from the same keys pressed by hand quickly). Nothing
-- else that is typed leaves here. On the release, not the press: Hyprland calls this before it notes which
-- keyboard is in use.
-- It listens for as long as someone has a use for it, never all the time:
--   while Settings shows the keyboard: mars-core runs this file, then mars_stop_watching_keys()
--   run with "next": for the next Copilot key only, or ten minutes. The dictation bind does that on a
--   machine with no key record (bindings/dictate.lua)
local until_next = ... == "next"
local XKB_OFFSET = 8
local F23 = 193
-- a tap by hand keeps a key down longer than firmware that sends press and release at once
local HELD_FROM_MS = 20
-- firmware sends the whole press at once
local FIRMWARE_UP_TO_MS = 30
-- some firmware takes longer (54 ms on an HP); a hand on Super takes longer still
local SLOW_FIRMWARE_UP_TO_MS = 120
local NEXT_WITHIN_MS = 10 * 60 * 1000
local SUPERS = { [125] = true, [126] = true }
local SHIFTS = { [42] = true, [54] = true }
local SETTINGS = "com.marslinux.settings"
local NUMBER_PAD = {}
for code = 71, 83 do
    NUMBER_PAD[code] = true
end

local function keyboard_in_use()
    for _, device in ipairs(hl.get_devices()) do
        if device.type == "keyboard" and device.main then
            return device.name
        end
    end
end

local function tell(what)
    local keyboard = keyboard_in_use()
    if keyboard then
        hl.dispatch(hl.dsp.event("mars-key " .. what .. " " .. keyboard))
    end
end

if mars_stop_watching_keys then
    mars_stop_watching_keys()
end

local down, copilot = {}, nil
local settings_asked = false

-- The press F23 ends, if it took no longer than this. Without Super it is a touchpad key. A Super or
-- Shift that went down earlier is held by hand, and the firmware's own press of it never arrives, so
-- what the key sends can't be told then.
local function press_within(ms, at)
    local codes, first, has_super = {}, at, false
    for _, key in ipairs(down) do
        if at - key.at > ms then
            return nil
        end
        codes[#codes + 1] = key.code
        first = math.min(first, key.at)
        has_super = has_super or SUPERS[key.code] == true
    end
    codes[#codes + 1] = F23
    return has_super and { codes = table.concat(codes, ","), at = at, burst = at - first } or nil
end

local function pressed(code, at)
    if SUPERS[code] or SHIFTS[code] then
        down[#down + 1] = { code = code, at = at }
    elseif code == F23 then
        copilot = press_within(FIRMWARE_UP_TO_MS, at) or press_within(SLOW_FIRMWARE_UP_TO_MS, at)
    end
end

local function copilot_released(at)
    if copilot.burst <= FIRMWARE_UP_TO_MS then
        local holds = at - copilot.at >= HELD_FROM_MS
        tell(("copilot %s %d %s"):format(holds, copilot.burst, copilot.codes))
    elseif not until_next then
        tell("copilot-slow")
    end
    copilot = nil
    if until_next then
        mars_stop_watching_keys()
    end
end

local function released(code, at)
    if SUPERS[code] or SHIFTS[code] then
        for place, key in ipairs(down) do
            if key.code == code then
                table.remove(down, place)
                break
            end
        end
    elseif code == F23 and copilot then
        copilot_released(at)
    elseif NUMBER_PAD[code] and not until_next then
        tell("number-pad")
    end
end

local watch = hl.on("input.keyboard.key", function(keycode, at, state)
    local heard = state == 1 and pressed or released
    heard(keycode - XKB_OFFSET, at)
end)

local ten_minutes = until_next
    and hl.timer(function()
        mars_stop_watching_keys()
    end, { timeout = NEXT_WITHIN_MS, type = "oneshot" })

function mars_stop_watching_keys()
    watch:remove()
    if ten_minutes then
        ten_minutes:set_enabled(false)
    end
    mars_stop_watching_keys = nil
    mars_settings_asks_for_copilot_key = nil
    mars_settings_takes_copilot_key = nil
end

-- mars-core says when Settings shows the row that asks for a press of the key, and when it no longer
-- does.
function mars_settings_asks_for_copilot_key(asks)
    settings_asked = asks
end

-- For the dictation bind, which runs after this has heard the key: whether the Copilot key that is
-- down answers Settings. Only one press does, so that dictation is never lost for longer.
function mars_settings_takes_copilot_key()
    local window = hl.get_active_window()
    local takes = settings_asked and copilot ~= nil and window ~= nil and window.class == SETTINGS
    settings_asked = settings_asked and not takes
    return takes
end
