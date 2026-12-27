-- mars-float: floating workspaces. Their windows float where they were tiled, open where their app
-- last sat, and can be minimized. window-choices.lua sets `workspaces` from Settings > Windows.
-- Plugin source: src/hypr/plugins/mars-float/README.md
if not mars_load_plugin("mars-float") then
    return
end
