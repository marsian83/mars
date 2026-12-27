-- mars-hyprskeleton: a glass card holds the slot where a launched app's window will open
-- (mars-core reserves it at launch). Source + plan: src/hypr/plugins/mars-hyprskeleton
if not mars_load_plugin("mars-hyprskeleton") then
    return
end

local loaded = false
for _, p in pairs(hl.get_loaded_plugins()) do
    loaded = loaded or p.name == "mars-hyprskeleton"
end
if not loaded then
    return
end

local theme = dofile(os.getenv("HOME") .. "/.config/mars/theme/hypr.lua")
hl.config({
    plugin = {
        mars_hyprskeleton = {
            bg = theme.bg,
            fg = theme.fg,
        },
    },
})
