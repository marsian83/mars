-- mars-glide: when Hyprland moves the cursor for you (focusing a window from the overview,
-- SUPER+arrows), it glides there instead of jumping. Focus still changes at once.
mars_load_plugin("mars-glide")

local loaded = false
for _, p in pairs(hl.get_loaded_plugins()) do
    loaded = loaded or p.name == "mars-glide"
end
if not loaded then
    return
end

hl.config({
    plugin = {
        mars_glide = {
            duration = 90, -- ms; 0 jumps like before
        },
    },
})
