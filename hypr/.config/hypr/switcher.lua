-- Alt+Tab: the windows of this workspace, last used first. A tap goes to the window before this one,
-- and a second tap comes back; holding the modifier shows them all and letting go picks one. The
-- keys and the focus are all here, so it works without the shell; the shell only draws it.
-- With None chosen in Settings (mars_switcher_shown is false, window-choices.lua) nothing is drawn and
-- no key is taken: each Tab goes to the next window at once.
-- It hears about it, through mars-core, as Hyprland events:
--   custom>>mars-switch show PLACE ADDRESS ADDRESS ...   PLACE counts from 0
--   custom>>mars-switch at PLACE
--   custom>>mars-switch end picked|cancelled
-- and mars-core calls mars_switch_point(ADDRESS), mars_switch_pick(ADDRESS) and mars_switch_cancel()
-- for the pointer. bindings/tiling.lua binds mars_switch_step(1 or -1).
local dsp = hl.dsp

local SUBMAP = "mars-switcher"
-- a tap is over before this, so it never flashes the switcher
local SHOWN_AFTER_MS = 130
-- how fast a held Tab goes through the windows, whatever the keyboard's own repeat rate
local REPEAT_MS = 90
-- should the release never arrive (a keyboard unplugged), the keys come back within this
local CHECKED_EVERY_MS = 1000
-- xkb codes of both Ctrls, Alts and Supers, and Caps Lock, which can be made any of them
local MODIFIERS = { 37, 105, 64, 108, 133, 134, 66 }
local NEVER_FOCUSED = math.huge
-- between the focused window's place, 0, and the next one's
local JUST_BEFORE = 0.5
-- farther than any pointer moves, in logical px
local NO_HOVER_PX = 1000000
-- how long to wait for the shell's layer to go, in case it never came
local HOVER_BACK_MS = 1500
-- Hyprland cuts an event at 1024 bytes, and an address takes 15
local MOST_WINDOWS = 64
local DOCK_LAYER = "mars-switcher-dock"
-- the shell's layer for each design, and an opacity just above the shade it puts over the whole
-- screen (Tokens.switcherShade and switcherOrbitShade)
local LAYERS = { [DOCK_LAYER] = 0.46, ["mars-switcher-pictures"] = 0.46, ["mars-switcher-orbit"] = 0.83 }

local open -- { windows = { address, ... }, at, held = { [code] = true }, shown, ... } while it is open
local passed -- { from, to, watch }: Tab went past other windows, but a tap still goes back to where it began

local show_soon, check_held
local hover -- the pointer's own threshold, kept while it may focus nothing

local function tell(what)
    hl.dispatch(dsp.event("mars-switch " .. what))
end

local function modifiers_down()
    local down, any = {}, false
    for _, code in ipairs(MODIFIERS) do
        if hl.is_key_down(code) then
            down[code], any = true, true
        end
    end
    return any and down or nil
end

-- the drag pictures and popups of XWayland apps, which windows.lua gives no focus
local function takes_no_focus(window)
    return window.xwayland and window.floating and window.class == "" and window.title == ""
end

-- a group shows one of its windows and hides the others, so it counts as one; a minimized window
-- is hidden without a group, and comes after every other. Windows under a fullscreen one count too,
-- though Hyprland says they take no input.
local function windows_here(with_minimized)
    local active = hl.get_active_window()
    local workspace = active and active.workspace or hl.get_active_workspace()
    if not workspace then
        return {}, nil
    end
    local found = {}
    for _, window in ipairs(hl.get_windows({ workspace = workspace })) do
        local minimized = window.hidden and not window.group
        if (minimized and with_minimized or not window.hidden) and not takes_no_focus(window) then
            local order = window.focus_history_id or -1
            if passed and passed.from == window.address then
                order = JUST_BEFORE
            end
            found[#found + 1] = {
                address = window.address,
                minimized = minimized,
                order = order >= 0 and order or NEVER_FOCUSED,
                place = #found,
            }
        end
    end
    table.sort(found, function(a, b)
        if a.minimized ~= b.minimized then
            return b.minimized
        elseif a.order ~= b.order then
            return a.order < b.order
        end
        return a.place < b.place
    end)
    local addresses = {}
    for i = 1, math.min(#found, MOST_WINDOWS) do
        addresses[i] = found[i].address
    end
    return addresses, active and active.address
end

local function go_to(address)
    if not address then
        return
    end
    hl.dispatch(dsp.focus({ window = "address:" .. address }))
    hl.dispatch(dsp.window.alter_zorder({ mode = "top" }))
end

-- When a layer goes, Hyprland focuses the window under a pointer that moved in the last half second,
-- so pointing at one and letting go would lose the focus to whatever is behind the switcher.
local function hold_hover()
    if hover == nil then
        hover = hl.get_config("input.follow_mouse_threshold") or 0
        hl.config({ input = { follow_mouse_threshold = NO_HOVER_PX } })
    end
end

local function give_back_hover()
    if hover ~= nil and not (open and open.shown) then
        hl.config({ input = { follow_mouse_threshold = hover } })
        hover = nil
    end
end

local function after(ms, run)
    hl.timer(run, { timeout = ms, type = "oneshot" })
end

local function forget_start()
    if passed then
        passed.watch:remove()
        passed = nil
    end
end

local function remember_start(was)
    local now = was.windows[was.at]
    local active = hl.get_active_window()
    forget_start()
    if was.from and now ~= was.from and active and active.address == now then
        passed = { from = was.from, to = now }
        passed.watch = hl.on("window.active", function(window)
            if window and window.address ~= now then
                forget_start()
            end
        end)
    end
end

-- the keyboard first: whatever fails after this, the keys are the desktop's again
local function closed(how)
    local was = open
    open = nil
    if was.drawn then
        hl.dispatch(dsp.submap("reset"))
    end
    for _, watch in ipairs(was.watches) do
        watch:remove()
    end
    show_soon:set_enabled(false)
    check_held:set_enabled(false)
    if was.shown then
        tell("end " .. how)
        after(HOVER_BACK_MS, give_back_hover)
    end
    return was
end

local function picked()
    local was = closed("picked")
    if was.drawn then
        go_to(was.windows[was.at])
    else
        remember_start(was)
    end
end

local function show()
    if open and open.drawn and not open.shown then
        open.shown = true
        hold_hover()
        tell("show " .. (open.at - 1) .. " " .. table.concat(open.windows, " "))
    end
end

local function moved_to(at)
    if at ~= open.at then
        open.at = at
        if not open.drawn then
            go_to(open.windows[at])
        elseif open.shown then
            tell("at " .. (at - 1))
        end
    end
end

local function place_of(address)
    for i, one in ipairs(open and open.windows or {}) do
        if one == address then
            return i
        end
    end
end

local function heard_key(code, _, state)
    if state == 1 then
        open.fresh = true
    elseif open.held[code] then
        picked()
    end
end

local function window_went(window)
    local place = window and place_of(window.address)
    if not place then
        return
    end
    table.remove(open.windows, place)
    if #open.windows == 0 then
        closed("cancelled")
        return
    end
    if place < open.at or open.at > #open.windows then
        open.at = open.at - 1
    end
    if open.shown then
        open.shown = false
        show()
    end
end

local function still_held()
    if open and not modifiers_down() then
        closed("cancelled")
    end
end

-- made once: Hyprland keeps a timer that was stopped until the settings load again
show_soon = hl.timer(function()
    show_soon:set_enabled(false)
    show()
end, { timeout = SHOWN_AFTER_MS, type = "repeat" })
check_held = hl.timer(still_held, { timeout = CHECKED_EVERY_MS, type = "repeat" })
show_soon:set_enabled(false)
check_held:set_enabled(false)

local function step(by)
    local held_down = not open.fresh
    open.fresh = false
    if held_down then
        -- a held Tab stops at the end instead of going round and round
        if open.resting or not open.windows[open.at + by] then
            return
        end
        open.resting = true
        after(REPEAT_MS, function()
            if open then
                open.resting = false
            end
        end)
    end
    show()
    moved_to((open.at - 1 + by) % #open.windows + 1)
end

function mars_switch_step(by)
    if open then
        step(by)
        return
    end
    local drawn = mars_switcher_shown ~= false
    local windows, active = windows_here(drawn)
    if #windows == 0 then
        return
    end
    local at = #windows
    if by > 0 then
        at = windows[1] == active and #windows > 1 and 2 or 1
    end
    -- run from the launcher, or bound to a key alone: nothing to hold, so it is a tap
    local held = modifiers_down()
    if not held then
        go_to(windows[at])
        return
    end
    open = { windows = windows, at = at, from = active, held = held, drawn = drawn, shown = false, fresh = false, watches = {} }
    if drawn then
        hl.dispatch(dsp.submap(SUBMAP))
        show_soon:set_enabled(true)
    else
        go_to(windows[at])
    end
    open.watches = {
        hl.on("input.keyboard.key", heard_key),
        hl.on("window.close", window_went),
        hl.on("workspace.active", function()
            closed("cancelled")
        end),
    }
    if not drawn then
        -- a click or a closed window moves the focus too, and Tab goes on from there
        open.watches[#open.watches + 1] = hl.on("window.active", function(window)
            open.at = window and place_of(window.address) or open.at
        end)
    end
    check_held:set_enabled(true)
end

function mars_switch_point(address)
    local place = place_of(address)
    if place then
        moved_to(place)
    end
end

function mars_switch_pick(address)
    local place = place_of(address)
    if place then
        open.at = place
        picked()
    end
end

function mars_switch_cancel()
    if open then
        closed("cancelled")
    end
end

-- while it is open every other key is its own, so nothing typed reaches the window underneath
local bind = mars_bind_unwrapped or hl.bind
hl.define_submap(SUBMAP, function()
    local whatever_is_held = { ignore_mods = true }
    local again = { ignore_mods = true, repeating = true }
    local function by(steps)
        return function()
            if open then
                step(steps)
            end
        end
    end
    bind("Escape", mars_switch_cancel, whatever_is_held)
    bind("Right", by(1), again)
    bind("Down", by(1), again)
    bind("Left", by(-1), again)
    bind("Up", by(-1), again)
    for _, key in ipairs({ "Return", "KP_Enter", "Space" }) do
        bind(key, function()
            if open then
                picked()
            end
        end, whatever_is_held)
    end
    -- the pointer's buttons are the shell's
    for button = 272, 276 do
        bind("mouse:" .. button, function() end, { ignore_mods = true, non_consuming = true })
    end
    bind("catchall", function() end, whatever_is_held)
end)

-- The dock design opens as an exact copy of the dock, which goes the moment the copy is there: a
-- fade in would leave a moment with no dock at all. It still fades out, so the rule is off while it closes.
local no_fade_in = hl.layer_rule({ match = { namespace = DOCK_LAYER }, no_anim = true })
-- Hyprland blurs behind all of a layer that fades out, and this one shades the whole screen: only
-- its glass may blur then. While it is open the shell says where the glass is.
local blurs_only_glass = {}
for layer, shade in pairs(LAYERS) do
    hl.layer_rule({ match = { namespace = layer }, animation = "fade" })
    blurs_only_glass[layer] = hl.layer_rule({ match = { namespace = layer }, ignore_alpha = shade })
    blurs_only_glass[layer]:set_enabled(false)
end
-- heard before Hyprland starts the fade out and looks under the pointer, hence the wait
hl.on("layer.closed", function(layer)
    local rule = layer and blurs_only_glass[layer.namespace]
    if rule then
        rule:set_enabled(true)
        no_fade_in:set_enabled(false)
        after(1, function()
            give_back_hover()
            rule:set_enabled(false)
            no_fade_in:set_enabled(true)
        end)
    end
end)
