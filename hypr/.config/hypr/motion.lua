-- How windows, panels and workspaces move, and what they do instead while Reduce motion is on
-- (settings.toml [accessibility] reduce_motion). mars-core runs this file again after every set, and
-- at its start while the switch is on. While it is on, hyprland.lua also runs it after each load: the
-- switch wins over a person's own animations.
local reduced = dofile(mars_hypr_dir .. "mars-settings.lua")("accessibility").reduce_motion == true

-- off, and it was: these lines again would only go over a person's own
if not reduced and mars_motion_reduced == false then
    return
end

local function windows_open_and_close(style)
    hl.animation({ leaf = "windowsIn", enabled = true, speed = 4.1, bezier = "easeOutQuint", style = style })
    hl.animation({ leaf = "windowsOut", enabled = true, speed = 1.6, bezier = "easeInCubic", style = style })
end

-- Default animations, see https://wiki.hypr.land/configuring/core/animations/ for more

hl.curve("easeOutQuint", { type = "bezier", points = { { 0.23, 1 }, { 0.32, 1 } } })
hl.curve("easeInOutCubic", { type = "bezier", points = { { 0.65, 0.05 }, { 0.36, 1 } } })
hl.curve("linear", { type = "bezier", points = { { 0, 0 }, { 1, 1 } } })
hl.curve("almostLinear", { type = "bezier", points = { { 0.5, 0.5 }, { 0.75, 1.0 } } })
hl.curve("quick", { type = "bezier", points = { { 0.15, 0 }, { 0.1, 1 } } })
hl.curve("easeInCubic", { type = "bezier", points = { { 0.32, 0 }, { 0.67, 0 } } })

hl.animation({ leaf = "global", enabled = true, speed = 10, bezier = "default" })
hl.animation({ leaf = "border", enabled = true, speed = 5.39, bezier = "easeOutQuint" })
hl.animation({ leaf = "windows", enabled = true, speed = 3.79, bezier = "easeOutQuint" })
windows_open_and_close("popin 87%")
hl.animation({ leaf = "fadeIn", enabled = true, speed = 1.73, bezier = "almostLinear" })
hl.animation({ leaf = "fadeOut", enabled = true, speed = 1.46, bezier = "almostLinear" })
hl.animation({ leaf = "fade", enabled = true, speed = 3.03, bezier = "quick" })
hl.animation({ leaf = "layers", enabled = true, speed = 3.81, bezier = "easeOutQuint" })
hl.animation({ leaf = "layersIn", enabled = true, speed = 4, bezier = "easeOutQuint", style = "fade" })
hl.animation({ leaf = "layersOut", enabled = true, speed = 1.5, bezier = "easeInCubic", style = "fade" })
hl.animation({ leaf = "fadeLayersIn", enabled = true, speed = 1.79, bezier = "almostLinear" })
hl.animation({ leaf = "fadeLayersOut", enabled = true, speed = 1.39, bezier = "almostLinear" })
hl.animation({ leaf = "workspaces", enabled = true, speed = 2.6, bezier = "easeOutQuint", style = "slidefade 15%" })

if not reduced and not mars_motion_reduced then
    mars_motion_reduced = false
    return
end

local function has_any(name, words)
    local file = io.open(mars_user_dir .. name)
    if not file then
        return false
    end
    local found = false
    for line in file:lines() do
        local code = line:gsub("%-%-.*", "")
        for _, word in ipairs(words) do
            found = found or code:find(word, 1, true) ~= nil
        end
    end
    file:close()
    return found
end

-- Whether a person's own files may set animations: Lua can't ask Hyprland for the ones in effect.
-- A file user.lua loads counts too, unread; hyprland.lua loads Mars's.
local function users_own_motion()
    return has_any("user.lua", { "animation", "curve", "require", "dofile", "loadfile" })
        or has_any("hyprland.lua", { "animation", "curve" })
end

if reduced then
    -- opening and closing only fade: popin 100% is no growing at all, and without windowsOut a
    -- window is gone before its fade shows
    windows_open_and_close("popin 100%")
    -- the zoom, a new screen's arrival and the turning borders take global's: they jump with it
    local jumping = { "global", "windows", "layers", "layersIn", "layersOut", "workspaces" }
    if users_own_motion() then
        for _, leaf in ipairs({ "windowsMove", "workspacesIn", "workspacesOut", "specialWorkspace",
            "specialWorkspaceIn", "specialWorkspaceOut", "zoomFactor", "monitorAdded",
            "borderangle", "shadowangle", "glowangle" }) do
            jumping[#jumping + 1] = leaf
        end
    end
    for _, leaf in ipairs(jumping) do
        hl.animation({ leaf = leaf, enabled = false })
    end
elseif users_own_motion() then
    -- theirs load after Mars's, from the start; screens whose settings are the same stay as they are
    hl.dispatch(hl.dsp.reload_config())
end

-- the plugins that move have the option, once they are loaded
for _, plugin in pairs(hl.get_loaded_plugins()) do
    local name = plugin.name:gsub("%-", "_")
    if hl.get_config("plugin:" .. name .. ":reduced_motion") ~= nil then
        hl.config({ plugin = { [name] = { reduced_motion = reduced } } })
    end
end

mars_motion_reduced = reduced
