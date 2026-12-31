-- mars-float: floating workspaces. Their windows float where they were tiled, open where their app
-- last sat, and can be minimized. window-choices.lua sets `workspaces` from Settings > Windows.
-- Plugin source: src/hypr/plugins/mars-float/README.md
mars_load_plugin("mars-float")

-- not loaded yet, or still the build from before an update
if hl.get_config("plugin:mars_float:accent") == nil then
    return
end

local theme = dofile(os.getenv("HOME") .. "/.config/mars/theme/hypr.lua")
hl.config({
    plugin = {
        mars_float = {
            accent = theme.accent,
            bg = theme.bg,
            fg = theme.fg,
        },
    },
})
