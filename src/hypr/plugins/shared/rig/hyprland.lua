local slow = tonumber(os.getenv("RIG_SLOW") or "1")
local theme = dofile(os.getenv("HOME") .. "/.config/mars/theme/hypr.lua")

hl.monitor({ output = "HEADLESS-1", mode = (os.getenv("RIG_MODE") or "1920x1080") .. "@60", position = "0x0", scale = os.getenv("RIG_SCALE") or "1" })
hl.monitor({ output = "HEADLESS-2", mode = "1920x1080@60", position = "1920x0", scale = "1" })
hl.monitor({ output = "", disabled = true })
hl.config({
    general = {
        gaps_in = 5, gaps_out = 20, border_size = 2, layout = "dwindle",
        col = {
            active_border = { colors = { theme.fg, theme.border_glow }, angle = 45 },
            inactive_border = theme.border_inactive,
        },
    },
    decoration = { rounding = 12, blur = { enabled = true, size = 8, passes = 2 } },
    animations = { enabled = os.getenv("RIG_ANIM") ~= "0" },
    dwindle = { preserve_split = true, force_split = 2 },
    misc = { disable_hyprland_logo = true, disable_splash_rendering = true, background_color = "rgba(1E2326FF)" },
    cursor = { inactive_timeout = 1 },
    debug = { disable_logs = false, enable_stdout_logs = true },
})
hl.curve("easeOutQuint", { type = "bezier", points = { { 0.23, 1 }, { 0.32, 1 } } })
hl.curve("easeInCubic", { type = "bezier", points = { { 0.32, 0 }, { 0.67, 0 } } })
hl.curve("almostLinear", { type = "bezier", points = { { 0.5, 0.5 }, { 0.75, 1 } } })
hl.curve("quick", { type = "bezier", points = { { 0.15, 0 }, { 0.1, 1 } } })
hl.animation({ leaf = "global", enabled = true, speed = 10 * slow, bezier = "default" })
hl.animation({ leaf = "border", enabled = true, speed = 5.39 * slow, bezier = "easeOutQuint" })
hl.animation({ leaf = "windows", enabled = true, speed = 4.79 * slow, bezier = "easeOutQuint" })
hl.animation({ leaf = "windowsIn", enabled = true, speed = 4.1 * slow, bezier = "easeOutQuint", style = "popin 87%" })
hl.animation({ leaf = "windowsOut", enabled = true, speed = 1.6 * slow, bezier = "easeInCubic", style = "popin 87%" })
hl.animation({ leaf = "fadeIn", enabled = true, speed = 1.73 * slow, bezier = "almostLinear" })
hl.animation({ leaf = "fadeOut", enabled = true, speed = 1.46 * slow, bezier = "almostLinear" })
hl.animation({ leaf = "fade", enabled = true, speed = 3.03 * slow, bezier = "quick" })
hl.animation({ leaf = "workspaces", enabled = true, speed = 2.6 * slow, bezier = "easeOutQuint", style = "slidefade 15%" })
hl.window_rule({ name = "floaty", match = { class = "floaty" }, float = true, size = "400 300" })
hl.window_rule({ name = "nomax", match = { class = ".*" }, suppress_event = os.getenv("RIG_FULLSCREEN") == "1" and "maximize" or "maximize fullscreen" })
for path in (os.getenv("RIG_LUA") or ""):gmatch("[^:]+") do
    dofile(path)
end
