local theme = dofile(os.getenv("HOME") .. "/.config/mars/theme/hypr.lua")
local active_border = { colors = { theme.fg, theme.border_glow }, angle = 45 }

hl.config({
    general = {
        border_size = 2,
        col = {
            active_border = active_border,
            inactive_border = theme.border_inactive,
        },

        resize_on_border = false,

        -- Please see https://wiki.hypr.land/configuring/extra/tearing/ before you turn this on
        allow_tearing = false,
    },

    -- https://wiki.hypr.land/configuring/core/config-options/#decoration
    decoration = {
        rounding = theme.rounding,
        rounding_power = theme.rounding_power,

        shadow = {
            enabled = true,
            range = 2,
            render_power = 2,
            color = theme.shadow,
        },

        blur = {
            enabled = true,
            size = 8,
            passes = 3,
        },
    },

    -- https://wiki.hypr.land/configuring/core/config-options/#group
    group = {
        col = {
            border_active = active_border,
            border_inactive = theme.border_inactive,
            border_locked_active = 1,
            border_locked_inactive = 1,
        },

        groupbar = {
            font_size = 12,
            font_family = "monospace",
            font_weight_active = "ultraheavy",
            font_weight_inactive = "normal",

            indicator_height = 0,
            indicator_gap = 5,
            height = 22,
            gaps_in = 5,
            gaps_out = 0,

            text_color = "rgb(ffffff)",
            text_color_inactive = "rgba(ffffff90)",
            col = {
                active = "rgba(00000040)",
                inactive = "rgba(00000020)",
            },

            gradients = true,
            gradient_rounding = 0,
            gradient_round_only_edges = false,
        },
    },

    animations = {
        enabled = true,
    },

    -- See https://wiki.hypr.land/configuring/layouts/dwindle-layout/ for more
    -- the layout and where a new window opens are window-choices.lua's (Settings > Windows > Layout)
    dwindle = {
        preserve_split = true,
    },

    -- the widths SUPER+R steps through, as Settings > Windows > Layout describes them
    scrolling = {
        column_width = 0.5,
        explicit_column_widths = "0.333, 0.5, 0.667, 1.0",
    },

    -- See https://wiki.hypr.land/configuring/layouts/master-layout/ for more
    master = {
        new_status = "master",
    },

    -- https://wiki.hypr.land/configuring/core/config-options/#misc
    misc = {
        disable_hyprland_logo = true,
        disable_splash_rendering = true,
        focus_on_activate = true,
        anr_missed_pings = 3,
        bell_sound = "none",
        key_press_enables_dpms = true,
        -- a locker started after one died takes its lock over (mars-ui relocks after a crash)
        -- instead of leaving the "lock died" screen
        allow_session_lock_restore = true,
    },

    -- https://wiki.hypr.land/configuring/core/config-options/#cursor
    cursor = {
        hide_on_key_press = true,
    },
})

-- nouveau doesn't show the hardware pointer on many older NVIDIA cards, which leaves the
-- pointer invisible on their screens, so where a card runs on nouveau Hyprland draws the
-- pointer itself (on every screen: the setting is Hyprland-wide)
local function a_card_on_nouveau()
    for n = 0, 15 do
        local uevent = io.open("/sys/class/drm/card" .. n .. "/device/uevent")
        if uevent then
            local text = "\n" .. (uevent:read("*a") or "")
            uevent:close()
            if text:find("\nDRIVER=nouveau\n", 1, true) then
                return true
            end
        end
    end
    return false
end

if a_card_on_nouveau() then
    hl.config({ cursor = { no_hardware_cursors = 1 } })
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
hl.animation({ leaf = "windowsIn", enabled = true, speed = 4.1, bezier = "easeOutQuint", style = "popin 87%" })
hl.animation({ leaf = "windowsOut", enabled = true, speed = 1.6, bezier = "easeInCubic", style = "popin 87%" })
hl.animation({ leaf = "fadeIn", enabled = true, speed = 1.73, bezier = "almostLinear" })
hl.animation({ leaf = "fadeOut", enabled = true, speed = 1.46, bezier = "almostLinear" })
hl.animation({ leaf = "fade", enabled = true, speed = 3.03, bezier = "quick" })
hl.animation({ leaf = "layers", enabled = true, speed = 3.81, bezier = "easeOutQuint" })
hl.animation({ leaf = "layersIn", enabled = true, speed = 4, bezier = "easeOutQuint", style = "fade" })
hl.animation({ leaf = "layersOut", enabled = true, speed = 1.5, bezier = "easeInCubic", style = "fade" })
hl.animation({ leaf = "fadeLayersIn", enabled = true, speed = 1.79, bezier = "almostLinear" })
hl.animation({ leaf = "fadeLayersOut", enabled = true, speed = 1.39, bezier = "almostLinear" })
hl.animation({ leaf = "workspaces", enabled = true, speed = 2.6, bezier = "easeOutQuint", style = "slidefade 15%" })

-- mars-nightlight fades the night light itself, a step each frame; Hyprland's own fade would
-- restart on every step and lag behind it.
hl.config({ render = { ctm_animation = 0 } })

-- A fullscreen game's frames go straight to the display, skipping Hyprland's composite: only
-- for windows tagged as games (windows.lua), since other apps flicker with it on some drivers.
hl.config({ render = { direct_scanout = 2 } })
