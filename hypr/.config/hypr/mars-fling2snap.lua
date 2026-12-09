-- mars-fling2snap: throw a floating window and it glides on a spring; thrown past a screen
-- edge it parks against that edge. Plugin source: src/hypr/plugins/mars-fling2snap/README.md
hl.plugin.load(mars_plugin_dir .. "mars-fling2snap.so")

-- Hyprland loads plugins after the config runs, then runs it again: its options only
-- exist on that second pass.
local loaded = false
for _, p in pairs(hl.get_loaded_plugins()) do
    loaded = loaded or p.name == "mars-fling2snap"
end
if not loaded then
    return
end

hl.config({
    plugin = {
        mars_fling2snap = {
            -- enabled and carry are set by window-choices.lua (Settings > Windows > Throw windows);
            -- the spring is the system's THROW feel (src/mars-shell/ui/feels.json), built into the plugin
            throw_speed = 500, -- px/s; a slower release just drops the window
            overshoot = 24, -- px, most a glide may pass its rest
            corner = 0.15, -- share of each edge's ends that sends a throw to the corner
            side = 0.25, -- top and bottom stops at 25%, 50% and 75% of the width
            lift = 1.02, -- scale while held
        },
    },
})
