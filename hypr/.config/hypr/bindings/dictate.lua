-- Dictation (src/mars-dictate): hold the Copilot key and talk, let go and the text is typed
-- where you are. Double-tap it for hands-free: it listens until the next press. Esc cancels (the
-- daemon binds it only while a dictation is on). A key whose firmware can't hold (it sends the
-- press and the release at once) is tapped instead: a tap starts a hands-free dictation, the next
-- one types it.
-- What the key sends is copilot-key.lua's (mars_copilot_key): here, the firmware holds
-- Super+Shift+F23 for as long as the key is down. F23 is code:201: by keysym, xkb names it
-- XF86TouchpadOff, so binds name the code, and a plain F23 (a touchpad-off key,
-- bindings/media.lua) stays apart by its missing Super+Shift. Settings > Shortcuts lists these
-- and keeps them as they are. When Settings gives the key to Right Ctrl, Super or Super+Shift, they
-- step aside; copilot-key.lua runs this again after every change.
-- Without a key record, using the key is also how Mars learns it. One press can't tell: Super and
-- Shift are down by the time a bind runs, and when they went down is what sets the key apart from a
-- hand on Super. So a press has the next one listened to (key-watch.lua), and mars-core then writes
-- the record.
local exec = hl.dsp.exec_cmd
local IDS = { "dictation.hold", "dictation.again", "dictation.learn", "dictation.window" }

local function start_and_learn_the_key()
    if mars_settings_takes_copilot_key and mars_settings_takes_copilot_key() then
        return
    end
    hl.dispatch(exec("mars-dictate start"))
    if not mars_stop_watching_keys then
        loadfile(mars_hypr_dir .. "key-watch.lua")("next")
    end
end

function mars_bind_dictation()
    local key = mars_copilot_key
        or { recorded = true, combo = "SUPER + SHIFT + code:201", trigger = "code:201", holds = true, choice = "dictation" }
    if mars_dictation_stop then
        mars_dictation_stop:remove()
        mars_dictation_stop = nil
    end
    if key.choice ~= "dictation" then
        for _, id in ipairs(IDS) do
            mars_bind_forget(id)
        end
        return
    end
    mars_bind_group("Dictation")
    if key.holds then
        local start = key.recorded and exec("mars-dictate start") or start_and_learn_the_key
        hl.bind(key.combo, start, { id = "dictation.hold", description = "Dictate (hold)", demo = "dictate" })
        -- The release must always arrive, or it keeps listening after the key is up. transparent:
        -- pressing any other key while holding this one "shadows" its binds (Hyprland's way of
        -- stopping a held key's binds once it's part of a combo), and a shadowed release never
        -- fires. ignore_mods: the firmware lets go of the modifiers with the trigger, in any order.
        mars_dictation_stop = hl.bind(key.trigger, exec("mars-dictate stop"), { release = true, transparent = true, ignore_mods = true })
    else
        hl.bind(key.combo, exec("mars-dictate toggle"), { id = "dictation.hold", description = "Dictate (tap to start and stop)", demo = "dictate" })
    end
    -- The modifiers below are added to the key's own. One the key already sends can't be told
    -- apart from the key alone, so that bind is left out (its id forgotten, as for an earlier key).
    local sent = {}
    for mod in key.combo:gmatch("(%u+) %+ ") do
        sent[mod] = true
    end
    local function with(mods, command, id, description, demo)
        for _, mod in ipairs(mods) do
            if sent[mod] then
                mars_bind_forget(id)
                return
            end
        end
        hl.bind(table.concat(mods, " + ") .. " + " .. key.combo, exec(command), { id = id, description = description, demo = demo })
    end
    -- Ctrl + the key: the last dictation typed again, where you are now (it went to the wrong
    -- window, or got lost)
    with({ "CTRL" }, "mars-dictate again", "dictation.again", "Type the last dictation again", "dictate-again")
    -- Ctrl+Alt + the key: you fixed a word it got wrong, selected your fix: learn it. Fixes are
    -- learned on their own where the app lets them be seen; VS Code and other Electron apps don't.
    with({ "CTRL", "ALT" }, "mars-dictate learn", "dictation.learn", "Dictation: learn the selected fix", "dictate-learn")
    -- Alt + the key: the Dictation window, on its History tab. Not Super: Super held before the
    -- key reads the same as the key alone, since the firmware sends Super itself.
    with({ "ALT" }, "mars-shell toggle dictation history", "dictation.window", "Dictation window", "dictation-window")
end

mars_bind_dictation()
