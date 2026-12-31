local dsp = hl.dsp

local function launch_card_took(action)
    local cards = hl.plugin.mars_hyprskeleton
    return cards and cards[action] and cards[action]()
end

local function in_floating()
    local float = hl.plugin.mars_float
    return float and float.floats and float.floats()
end

mars_bind_group("Windows")
hl.bind("SUPER + W", dsp.window.close(), { id = "window.close", description = "Close window", demo = "close" })
hl.bind("ALT + F4", function()
    if launch_card_took("close") then return end
    local workspace = hl.get_active_workspace()
    if not hl.get_active_window() and workspace and workspace.windows == 0 then
        hl.dispatch(dsp.exec_cmd("mars-shell toggle session"))
    else
        hl.dispatch(dsp.window.close())
    end
end, { id = "window.close-or-power", description = "Close window, or power menu on an empty desktop", demo = "close" })

hl.bind("SUPER + M", function()
    if launch_card_took("minimize") then return end
    if hl.plugin.mars_float and hl.plugin.mars_float.minimize then
        hl.plugin.mars_float.minimize()
    end
end, { id = "window.minimize", description = "Minimize window (floating desks)", demo = "minimize" })
hl.bind("SUPER + SHIFT + M", dsp.window.fullscreen({ mode = "maximized" }), { id = "window.maximize", description = "Maximize window", demo = "maximize" })
hl.bind("SUPER + D", dsp.exec_cmd("mars-shell toggle dock"), { id = "dock.toggle", description = "Show or hide the dock (floating desks)", demo = "dock" })
hl.bind("SUPER + SLASH", dsp.layout("togglesplit"), { id = "window.toggle-split", description = "Toggle split", demo = "split" }) -- dwindle
hl.bind("SUPER + P", dsp.window.pseudo(), { id = "window.pseudo", description = "Pseudo window", demo = "pseudo" }) -- dwindle
-- a window tiled on a floating workspace is floated again at once, as big as the tile it got
hl.bind("SUPER + grave", function()
    hl.dispatch(in_floating() and dsp.window.fullscreen({ mode = "maximized" }) or dsp.window.float())
end, { id = "window.float", description = "Toggle floating, or maximize in Floating", demo = "float" })
hl.bind("SUPER + F11", dsp.window.fullscreen({ mode = "fullscreen" }), { id = "window.fullscreen", description = "Force full screen", demo = "fullscreen" })
hl.bind("SUPER + ALT + F11", dsp.window.fullscreen({ mode = "maximized" }), { id = "window.full-width", description = "Full width", demo = "maximize" })
hl.bind("SUPER + R", dsp.layout("colresize +conf"), { id = "window.cycle-width", description = "Cycle column width", demo = "column-width" }) -- scrolling

-- A family's ids end in "/" and the name of the key (focus.move/left, workspace.go/1):
-- Settings > Shortcuts moves a family to other held modifiers as one.
local directions = {
    { arrow = "LEFT", dir = "left" },
    { arrow = "DOWN", dir = "down" },
    { arrow = "UP", dir = "up" },
    { arrow = "RIGHT", dir = "right" },
}

for _, d in ipairs(directions) do
    hl.bind("SUPER + " .. d.arrow, dsp.focus({ direction = d.dir }),
        { id = "focus.move/" .. d.dir, description = "Move focus " .. d.dir, demo = "focus" })
end

-- code:10..19 are the 1..0 keys, by position (so they work on any layout). Settings > Bar picks
-- where the numbers start ([bar] numbering in settings.toml): from 0, workspace 1 is on the 0 key
-- (the bar shows it as an icon) and N on N-1; from 1, N is on N and 10 on the 0 key. A description
-- names the number the bar shows; an id names the digit on the key, so it never moves. mars-core
-- runs this again after a change (hyprctl eval): binding an id again replaces what it bound before.
function mars_bind_workspace_keys()
    local from_one = dofile(mars_hypr_dir .. "mars-settings.lua")("bar").numbering == "from_one"
    mars_bind_group("Workspaces")
    local digits = from_one and { 1, 2, 3, 4, 5, 6, 7, 8, 9, 0 } or { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9 }
    for _, digit in ipairs(digits) do
        local code = "code:" .. (digit == 0 and 19 or digit + 9)
        local workspace = from_one and (digit == 0 and 10 or digit) or digit + 1
        local shown = from_one and workspace or digit
        hl.bind("SUPER + " .. code, dsp.focus({ workspace = workspace }),
            { id = "workspace.go/" .. digit, description = "Go to workspace " .. shown, demo = "workspace" })
        hl.bind("SUPER + SHIFT + " .. code, dsp.window.move({ workspace = workspace }),
            { id = "workspace.move-window/" .. digit, description = "Move window to workspace " .. shown, demo = "move-to-workspace" })
    end
end
mars_bind_workspace_keys()

hl.bind("SUPER + TAB", dsp.focus({ workspace = "e+1" }), { id = "workspace.next", description = "Next workspace", demo = "workspace-next" })
hl.bind("SUPER + SHIFT + TAB", dsp.focus({ workspace = "e-1" }), { id = "workspace.previous", description = "Previous workspace", demo = "workspace-previous" })
-- hl.bind("SUPER + CTRL + TAB", dsp.focus({ workspace = "previous" }), { description = "Former workspace" })

mars_bind_group("Windows")
for _, d in ipairs(directions) do
    -- in Floating it chooses a half or a quarter while the keys are held (mars-float's chooser)
    hl.bind("SUPER + SHIFT + " .. d.arrow, function()
        if in_floating() then
            local choose = hl.plugin.mars_float.choose
            if choose then choose(d.dir) end
        else
            hl.dispatch(dsp.window.swap({ direction = d.dir }))
        end
    end, { id = "window.swap/" .. d.dir, description = "Swap window " .. d.dir .. ", or choose a half in Floating", demo = "swap" })
end

-- switcher.lua has what they do; it hears them while it is open, and a held Tab goes on
hl.bind("ALT + TAB", function() mars_switch_step(1) end,
    { id = "window.cycle-next", description = "Switch windows", demo = "cycle", repeating = true, submap_universal = true })
hl.bind("ALT + SHIFT + TAB", function() mars_switch_step(-1) end,
    { id = "window.cycle-previous", description = "Switch windows, backwards", demo = "cycle", repeating = true, submap_universal = true })

-- Resize windows (code:20 is the - key, code:21 the = key); with Alt a little
local function resize(id, keys, desc, x, y)
    hl.bind(keys, dsp.window.resize({ x = x, y = y, relative = true }),
        { id = id, repeating = true, description = desc, demo = x ~= 0 and "resize-x" or "resize-y" })
end
resize("window.expand-left", "SUPER + code:20", "Expand window left", -50, 0)
resize("window.shrink-left", "SUPER + code:21", "Shrink window left", 50, 0)
resize("window.shrink-up", "SUPER + SHIFT + code:20", "Shrink window up", 0, -50)
resize("window.expand-down", "SUPER + SHIFT + code:21", "Expand window down", 0, 50)
resize("window.expand-left-fine", "SUPER + ALT + code:20", "Expand window left a little", -10, 0)
resize("window.shrink-left-fine", "SUPER + ALT + code:21", "Shrink window left a little", 10, 0)
resize("window.shrink-up-fine", "SUPER + ALT + SHIFT + code:20", "Shrink window up a little", 0, -10)
resize("window.expand-down-fine", "SUPER + ALT + SHIFT + code:21", "Expand window down a little", 0, 10)

-- -- Scroll through existing workspaces with SUPER + scroll
-- hl.bind("SUPER + mouse_down", dsp.focus({ workspace = "e+1" }), { description = "Scroll active workspace forward" })
-- hl.bind("SUPER + mouse_up", dsp.focus({ workspace = "e-1" }), { description = "Scroll active workspace backward" })

hl.bind("SUPER + mouse:272", dsp.window.drag(), { id = "window.drag-move", mouse = true, description = "Move window", demo = "drag-move" }) -- lmb
hl.bind("SUPER + mouse:273", dsp.window.resize(), { id = "window.drag-resize", mouse = true, description = "Resize window", demo = "drag-resize" }) -- rmb

mars_bind_group("Workspaces")
hl.bind("SUPER + ESCAPE", dsp.exec_cmd("mars-shell toggle overview"), { id = "workspace.overview", description = "Workspace overview", demo = "overview" })

mars_bind_group("Groups")
hl.bind("SUPER + G", dsp.group.toggle(), { id = "group.toggle", description = "Toggle window grouping", demo = "group" })
hl.bind("SUPER + ALT + G", dsp.window.move({ out_of_group = true }), { id = "group.move-out", description = "Move active window out of group", demo = "group-out" })

for _, d in ipairs(directions) do
    hl.bind("SUPER + ALT + " .. d.arrow, dsp.window.move({ into_group = d.dir }),
        { id = "group.move-into/" .. d.dir, description = "Move window into group " .. d.dir, demo = "group-into" })
end

hl.bind("SUPER + ALT + TAB", dsp.group.next(), { id = "group.next-window", description = "Next window in group", demo = "group-next" })
hl.bind("SUPER + ALT + SHIFT + TAB", dsp.group.prev(), { id = "group.previous-window", description = "Previous window in group", demo = "group-previous" })

for i = 1, 5 do
    hl.bind("SUPER + ALT + " .. i, dsp.group.active({ index = i }),
        { id = "group.pick/" .. i, description = "Switch to group window " .. i, demo = "group-pick" })
end
