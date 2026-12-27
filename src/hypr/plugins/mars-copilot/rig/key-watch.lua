-- The config of rig/key-watch: the real copilot-key.lua, shortcuts.lua, bindings/dictate.lua and
-- key-watch.lua (hypr/ next to this file, a link), with every command told as an event, never run
mars_hypr_dir = debug.getinfo(1, "S").source:match("^@(.*/)") .. "hypr/"
mars_plugin_dir, mars_libexec_dir = "/nonexistent/", "/nonexistent/"
hl.dsp.exec_cmd = function(command)
    return hl.dsp.event("ran " .. command)
end
-- the ten minutes, ended by the test
local timer = hl.timer
hl.timer = function(callback, opts)
    local made = timer(callback, opts)
    if opts.timeout == 600000 then
        rig_ten_minutes_over = callback
        rig_ten_minutes_run = function()
            return made:is_enabled()
        end
    end
    return made
end
function mars_run_again(file)
    dofile(mars_hypr_dir .. file)
end
for _, file in ipairs({ "copilot-key", "shortcuts", "bindings/dictate" }) do
    dofile(mars_hypr_dir .. file .. ".lua")
end
