-- mars-float: floating workspaces. Their windows float where they were tiled, open where their app
-- last sat, and can be minimized. window-choices.lua sets `workspaces` from Settings > Windows.
-- Plugin source: src/hypr/plugins/mars-float/README.md
local plugin = mars_plugin_dir .. "mars-float.so"
local built = io.open(plugin, "r")
if not built then
    return
end
built:close()
hl.plugin.load(plugin)
