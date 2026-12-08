-- mars-pinch: pinch four or five fingers in and the desktop shrinks into the workspace overview.
-- Plugin source: ~/stow/src/hypr/plugins/mars-pinch/README.md
local plugin = os.getenv("HOME") .. "/.local/share/mars/plugins/mars-pinch.so"
local built = io.open(plugin, "r")
if not built then
    return
end
built:close()
hl.plugin.load(plugin)

-- Hyprland loads plugins after the config runs, then runs it again: its options only
-- exist on that second pass.
local loaded = false
for _, p in pairs(hl.get_loaded_plugins()) do
    loaded = loaded or p.name == "mars-pinch"
end
if not loaded then
    return
end

-- `mars-pinch off` and `reach` keep their choice in these files
local state = (os.getenv("XDG_STATE_HOME") or (os.getenv("HOME") .. "/.local/state")) .. "/mars/pinch-"
local function kept(name)
    local f = io.open(state .. name, "r")
    if not f then
        return nil
    end
    local value = f:read("*l")
    f:close()
    return value or ""
end

local theme = dofile(os.getenv("HOME") .. "/.config/mars/theme/hypr.lua")
local bg = theme.bg:match("rgba?%((%x%x%x%x%x%x)") or "000000"

hl.config({
    plugin = {
        mars_pinch = {
            enabled = kept("off") == nil,
            reach = tonumber(kept("reach")), -- how far the pinch scale falls for the whole zoom; nil keeps the plugin's
            dim = "rgba(" .. bg .. "8C)", -- the theme's background at 0.55 over the blurred desktop
        },
    },
})
