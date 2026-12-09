-- mars-shake: shake the pointer and the cursor grows so you can find it, then settles back.
-- Plugin source: src/hypr/plugins/mars-shake/README.md
hl.plugin.load(mars_plugin_dir .. "mars-shake.so")

-- Hyprland loads plugins after the config runs, then runs it again: its options only
-- exist on that second pass.
local loaded = false
for _, p in pairs(hl.get_loaded_plugins()) do
    loaded = loaded or p.name == "mars-shake"
end
if not loaded then
    return
end

-- `mars-shake off` leaves this file; `mars-shake on` removes it
local state = os.getenv("XDG_STATE_HOME") or (os.getenv("HOME") .. "/.local/state")
local off = io.open(state .. "/mars/shake-off", "r")
if off then
    off:close()
end

hl.config({
    plugin = {
        mars_shake = {
            enabled = off == nil,
            skip_fullscreen = true, -- never over a fullscreen window (games, videos)
            max_scale = 4, -- the largest it grows, times its size
            hold = 0.7, -- s it stays big after the shaking stops
        },
    },
})
