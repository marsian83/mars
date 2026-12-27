-- Settings > Windows. mars-core runs this file again (hyprctl eval dofile) after each change,
-- so a choice applies at once; at load it keeps them across reloads and logins.
local read_table = dofile(mars_hypr_dir .. "mars-settings.lua")
local chosen = read_table("windows")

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

-- read by switcher.lua at each Alt+Tab
mars_switcher_shown = chosen.switcher ~= "none"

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
-- numbers with its choice); a missing key reads as the chosen preset's, Frosted's for Custom, as
-- core reads it. The presets' numbers are in glass-presets.toml beside this file, which mars-core
-- reads too.
local presets_file = mars_hypr_dir .. "glass-presets.toml"
-- Settings > Accessibility > Reduce transparency: Solid in effect for windows and panels, the
-- person's own choices left as they are in the file (core does the same: settings_file/transparency.rs)
local reduced = read_table("accessibility").reduce_transparency == true
if reduced then
    for key in pairs(chosen) do
        if key:match("^glass") or key:match("^panel_") then
            chosen[key] = nil
        end
    end
    chosen.glass, chosen.panel_glass = "solid", "solid"
end
local frosted = read_table("windows.frosted", presets_file)
local window_preset = read_table("windows." .. tostring(chosen.glass), presets_file)
if next(window_preset) == nil then
    window_preset = frosted
end

local function glass_number(key, fallback, low, high)
    local value = chosen[key]
    if type(value) ~= "number" then
        value = fallback
    end
    return math.floor(math.min(math.max(value, low), high))
end

local function glass_flag(key, fallback)
    if type(chosen[key]) == "boolean" then
        return chosen[key]
    end
    return fallback
end

local focused = glass_number("glass_focused", window_preset.focused, 50, 100)
local others = glass_number("glass_others", window_preset.others, 40, 100)
local blur = glass_number("glass_blur", window_preset.blur, 0, 100)
local darken = glass_number("glass_darken", window_preset.darken, 0, 60)
local bend = glass_number("glass_bend", window_preset.bend, 0, 100)
local rim = glass_flag("glass_rim", window_preset.rim)

-- Settings > Bar & Panels > Glass. Core writes the numbers in effect with each choice; a missing
-- key reads as the chosen preset's, Clear's (the default) for Custom, or, while the panels
-- follow the windows, as the windows' number, as core reads it.
local panels_follow = chosen.panel_glass == "follow"
local panel_preset = read_table("panels." .. tostring(chosen.panel_glass), presets_file)
if next(panel_preset) == nil then
    panel_preset = read_table("panels.clear", presets_file)
end
local function panel_number(key, windows, low, high)
    return glass_number("panel_" .. key, panels_follow and windows or panel_preset[key], low, high)
end

-- Hyprland's blur is one setting for windows and panels: panels that show glass over solid
-- windows keep it on at Frosted strength, which the opaque windows never show
local panels_glass = panel_number("ground", focused, 10, 100) < 100
if blur == 0 and panels_glass then
    blur = frosted.blur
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

local decoration = {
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
}
hl.config({ decoration = decoration })

-- hyprland.lua calls it once everything has loaded, so an opacity in user.lua doesn't undo Reduce
-- transparency at the next reload
mars_solid_again = reduced and function()
    hl.config({ decoration = decoration })
    if loaded["mars-hyprskeleton"] then
        hl.config({ plugin = { mars_hyprskeleton = { glass_alpha = 1 } } })
    end
end or nil

-- The card a launched app's window opens in is glass by itself (its own default is 0.85). Written
-- only for Reduce transparency and once after it, so a value from user.lua stays otherwise.
if loaded["mars-hyprskeleton"] and (reduced or mars_launch_card_was_solid) then
    hl.config({ plugin = { mars_hyprskeleton = { glass_alpha = reduced and 1 or 0.85 } } })
end
mars_launch_card_was_solid = reduced

if glass then
    hl.config({ plugin = { mars_glass = { bend = bend, rim = rim, darken = darken } } })
    local preset_rim = panel_preset.rim
    if panels_follow then
        preset_rim = rim
    end
    local panel_rim = glass_flag("panel_rim", preset_rim)
    hl.config({
        plugin = {
            mars_glass = {
                panel_bend = panel_number("bend", bend, 0, 100),
                panel_rim = panel_rim,
                panel_darken = panel_number("darken", darken, 0, 60),
            },
        },
    })
    -- core works out how much of the edge the panels' thin face should show, as a window's shows
    local edge = type(chosen.panel_edge) == "number" and chosen.panel_edge or 100
    hl.config({ plugin = { mars_glass = { panel_edge = edge } } })
end

-- Always solid: windows.lua declares this rule once with its effect. A named rule declared
-- again keeps its place and takes the new match, but Hyprland adds its effects again each
-- time, so only the name, the match and enabled go here. Without a saved list, Mars's own:
-- the solid-apps file beside this one, which mars-core reads too.
local function shipped_solid_apps()
    local file = io.open(mars_hypr_dir .. "solid-apps", "r")
    if not file then
        return ""
    end
    local classes = file:read("*a")
    file:close()
    return classes
end

local solid_apps = type(chosen.solid_apps) == "string" and chosen.solid_apps or shipped_solid_apps()
local solid_classes = {}
for class in solid_apps:gmatch("%S+") do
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
