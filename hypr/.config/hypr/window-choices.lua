-- Settings > Windows. mars-core runs this file again (hyprctl eval dofile) after each change,
-- so a choice applies at once; at load it keeps them across reloads and logins.
local chosen = dofile(mars_hypr_dir .. "mars-settings.lua")("windows")

local spacings = {
    none = { inner = 0, outer = 0 },
    compact = { inner = 3, outer = 8 },
    roomy = { inner = 6, outer = 16 },
}
local spacing = spacings[chosen.spacing] or spacings.compact

-- a plugin's options exist only once it is loaded
local loaded = {}
for _, plugin in pairs(hl.get_loaded_plugins()) do
    loaded[plugin.name] = true
end

hl.config({
    general = {
        gaps_in = spacing.inner,
        gaps_out = spacing.outer,
        -- a maximized floating window leaves this gap; Hyprland's own default is none
        float_gaps = spacing.outer,
    },
    input = {
        follow_mouse = chosen.focus_follows_pointer == false and 0 or 1,
    },
})

-- Settings > Windows > Layout. The layout, the split side and snapping are Settings' keys: each
-- change in Settings writes them again, over anything user.lua set. Floating needs mars-float
-- (without it the windows stay tiled, in the layout they were in).
-- Switching to it leaves the tiled layout underneath as it is, so the windows open at the switch
-- float exactly where they are; a reload sets Hyprland's own (dwindle) underneath. A rule floats
-- every new window outside the special workspaces, and mars-float places them and floats or
-- tiles again the ones open when the layout changes.
local floating = chosen.layout == "floating" and loaded["mars-float"] == true

local tiled_layouts = { tiling = "dwindle", scrolling = "scrolling" }
local split_sides = { before = 1, after = 2 }
local fit_methods = { centre = 0, fit = 1 }

if chosen.layout ~= "floating" then
    hl.config({ general = { layout = tiled_layouts[chosen.layout] or tiled_layouts.tiling } })
end

hl.config({
    general = {
        snap = {
            enabled = floating and chosen.floating_snap ~= false,
            respect_gaps = true,
        },
    },
    dwindle = {
        force_split = split_sides[chosen.tiling_new_window] or split_sides.after,
    },
    scrolling = {
        focus_fit_method = fit_methods[chosen.scrolling_focus] or fit_methods.fit,
    },
})

-- declared in windows.lua with their effects; as with mars-always-solid below, only the name,
-- the match and enabled go here
hl.window_rule({
    name = "mars-floating-layout",
    match = { class = ".*", workspace = "s[false]" },
    enabled = floating,
})
hl.window_rule({ name = "mars-no-maximize", match = { class = ".*" }, enabled = not floating })

if loaded["mars-float"] then
    hl.config({ plugin = { mars_float = { workspaces = floating and "*" or "" } } })
end

if loaded["mars-press"] then
    hl.config({ plugin = { mars_press = { enabled = chosen.press ~= false } } })
end

local carries = { short = 0.18, medium = 0.30, far = 0.45 }

if loaded["mars-fling2snap"] then
    hl.config({
        plugin = {
            mars_fling2snap = {
                enabled = chosen.throw ~= false,
                carry = carries[chosen.throw_carry] or carries.medium,
            },
        },
    })
end

-- Settings > Windows > Glass. The numbers are the values in effect (core writes a preset's
-- numbers with its choice); a missing key reads as Frosted, as core reads it.
local function glass_number(key, fallback, low, high)
    local value = chosen[key]
    if type(value) ~= "number" then
        value = fallback
    end
    return math.floor(math.min(math.max(value, low), high))
end

local focused = glass_number("glass_focused", 93, 50, 100)
local others = glass_number("glass_others", 84, 40, 100)
local blur = glass_number("glass_blur", 90, 0, 100)
local darken = glass_number("glass_darken", 0, 0, 60)
local bend = glass_number("glass_bend", 0, 0, 100)
local rim = chosen.glass_rim == true

-- Hyprland's blur is one setting for windows and panels: panels that show glass over solid
-- windows keep it on at Frosted strength, which the opaque windows never show
local panels_glass = focused < 100
if type(chosen.panel_ground) == "number" then
    panels_glass = chosen.panel_ground < 100
end
if blur == 0 and panels_glass then
    blur = 90
end

local blur_passes = 1
if blur >= 60 then
    blur_passes = 3
elseif blur >= 25 then
    blur_passes = 2
end

-- Hyprland's own blur defaults, squeezed as the glass darkens so the desk's range is
-- narrowed under it instead of greyed; with mars-glass the plugin squeezes it instead
local glass = loaded["mars-glass"]
local squeeze = glass and 0 or darken / 100

hl.config({
    decoration = {
        active_opacity = focused / 100,
        inactive_opacity = others / 100,
        blur = {
            enabled = blur > 0,
            size = blur > 0 and math.max(1, math.floor(blur * 9 / 100 + 0.5)) or 0,
            passes = blur_passes,
            brightness = 0.8172 * (1 - 0.7 * squeeze),
            contrast = 0.8916 * (1 - 0.6 * squeeze),
            vibrancy = 0.1696 + 0.6 * squeeze,
        },
    },
})

-- Settings > Bar & Panels > Glass. Core writes the numbers in effect, those of the windows'
-- glass while the panels follow it; a missing key reads as the windows' number.
if glass then
    hl.config({ plugin = { mars_glass = { bend = bend, rim = rim, darken = darken } } })
    local panel_rim = rim
    if type(chosen.panel_rim) == "boolean" then
        panel_rim = chosen.panel_rim
    end
    hl.config({
        plugin = {
            mars_glass = {
                panel_bend = glass_number("panel_bend", bend, 0, 100),
                panel_rim = panel_rim,
                panel_darken = glass_number("panel_darken", darken, 0, 60),
            },
        },
    })
    -- core works out how much of the edge the panels' thin face should show, as a window's shows
    local edge = type(chosen.panel_edge) == "number" and chosen.panel_edge or 100
    hl.config({ plugin = { mars_glass = { panel_edge = edge } } })
end

-- Always solid: windows.lua declares this rule once with its effect. A named rule declared
-- again keeps its place and takes the new match, but Hyprland adds its effects again each
-- time, so only the name, the match and enabled go here.
local default_solid_apps = "mpv imv vlc org.kde.kdenlive com.obsproject.Studio steam"
local solid_classes = {}
for class in (type(chosen.solid_apps) == "string" and chosen.solid_apps or default_solid_apps):gmatch("%S+") do
    table.insert(solid_classes, (class:gsub("%.", "\\.")))
end

hl.window_rule({
    name = "mars-always-solid",
    match = { class = "^(" .. table.concat(solid_classes, "|") .. ")$" },
    enabled = #solid_classes > 0,
})

-- Ghostty draws its own background at the focused number (mars-core writes it into
-- ~/.config/mars/theme/ghostty-glass, 1 when Ghostty is always solid), so its text stays solid:
-- focused, Hyprland leaves it whole; unfocused, it fades it by others/focused, which brings the
-- background to the others' number. An opacity effect added again wins over the earlier ones,
-- so this rule takes the new fade each run; windows.lua declares it before mars-always-solid,
-- which then wins for an always-solid Ghostty.
hl.window_rule({
    name = "mars-terminal-glass",
    match = { class = "^com\\.mitchellh\\.ghostty$" },
    enabled = true,
    opacity = string.format("1 override %.3f override 1", math.min(others / focused, 1)),
})
