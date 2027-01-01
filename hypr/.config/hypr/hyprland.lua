-- Mars's Hyprland settings (Hyprland 0.57+ reads only Lua; hypridle keeps its .conf), installed
-- in share/mars/hypr under MARS_PREFIX. Hyprland loads them from ~/.config/hypr/hyprland.lua,
-- which only requires this file (written once per user when missing); the rest of ~/.config/hypr is the machine's and the user's, and updates never touch it.
-- Each part lives in its own file next to this one. source() runs a file the way
-- hyprlang's source= did: a broken file lands in the error bar, and the rest still loads.
-- It goes through require, not dofile: Hyprland reloads on save only the files it saw required.

mars_hypr_dir = debug.getinfo(1, "S").source:match("^@(.*/)")
-- where Mars is installed: the prefix the session names, else the one these settings were loaded
-- from (PREFIX/share/mars/hypr), else /usr
mars_prefix = os.getenv("MARS_PREFIX") or ""
if mars_prefix == "" then
    mars_prefix = mars_hypr_dir:match("^(/.+)/share/mars/hypr/$") or "/usr"
end
mars_plugin_dir = mars_prefix .. "/lib/mars/plugins/"
mars_libexec_dir = mars_prefix .. "/lib/mars/libexec/"
local config_home = os.getenv("XDG_CONFIG_HOME") or ""
if config_home == "" then
    config_home = os.getenv("HOME") .. "/.config"
end
mars_user_dir = config_home .. "/hypr/"
-- A machine set up before the prefix loads these through ~/.local/share/mars/config/hypr (a link
-- into its checkout), or, older still, through links in ~/.config/hypr to each file of the
-- checkout, until setup.sh and mars-first-login move it: plugins and helpers where it has them.
-- The helpers' commands run through sh, which finds the checkout behind the older links.
if mars_hypr_dir == os.getenv("HOME") .. "/.local/share/mars/config/hypr/" then
    mars_plugin_dir = os.getenv("HOME") .. "/.local/share/mars/plugins/"
    mars_libexec_dir = mars_hypr_dir .. "../../../mars/.local/share/mars/libexec/"
elseif mars_hypr_dir == mars_user_dir then
    mars_plugin_dir = os.getenv("HOME") .. "/.local/share/mars/plugins/"
    mars_libexec_dir = '"$(dirname "$(readlink -f \'' .. mars_user_dir .. 'hyprland.lua\')")"/../../../mars/.local/share/mars/libexec/'
end
local LOOKS_AGAIN_MS = 500
local errors, missing = {}, {}

-- a file with a mistake in it only adds to Hyprland's own list of errors; what fails here wasn't found
local function run(path)
    local ok, err = pcall(require, path)
    if not ok then
        errors[#errors + 1] = tostring(err)
        missing[#missing + 1] = path .. ".lua"
    end
end

function source(name)
    run(mars_hypr_dir .. name)
end

-- a file of the user's, if there is one
local function source_users(name)
    local file = io.open(mars_user_dir .. name .. ".lua")
    if file then
        file:close()
        run(mars_user_dir .. name)
    end
end

-- Asks Hyprland for one of Mars's plugins, only when it is built. Hyprland tries a plugin once, when
-- the settings first ask for it: asked for before its file is there (an update brings the settings
-- before setup.sh builds the plugin), it stays away through every later reload.
function mars_load_plugin(name)
    local path = mars_plugin_dir .. name .. ".so"
    local built = io.open(path, "r")
    if not built then
        return false
    end
    built:close()
    hl.plugin.load(path)
    return true
end

-- Hyprland keeps a submap across a reload, but not that Alt+Tab was open: here and not in switcher.lua,
-- so the keys come back even when that file doesn't load
if hl.get_current_submap() == "mars-switcher" then
    hl.dispatch(hl.dsp.submap("reset"))
end

-- auto-HDR off
source("hdr")
-- the machine's screens: Settings > Arrangement writes it; without one, each screen at its
-- preferred mode
source_users("monitors")
source("input")
source("input-feel")
-- what the Copilot key sends and what it is for, for the dictation binds and mars-copilot
source("copilot-key")
-- before the bindings: lets the launcher find a binding by what it does, and run it
source("shortcuts")
-- Alt+Tab's windows, before the bindings that step through them
source("switcher")
source("bindings")

source("envs")
source("looknfeel")
source("motion")

source("windows")
-- video players that float over everything, in the video's shape
source("picture-in-picture")
source("pop-ups")

source("autostart")

-- experimental: windows dent where you click (src/hypr/plugins/mars-press)
source("mars-press")
-- tells the shell when a drag starts and ends, for the Devices shelf (src/hypr/plugins/mars-drag)
source("mars-drag")
-- the cursor glides to where focus changes move it (src/hypr/plugins/mars-glide)
source("mars-glide")
-- a glass card holds the spot where a launched app will open (src/hypr/plugins/mars-hyprskeleton)
source("mars-hyprskeleton")
-- the three-finger workspace swipe follows the fingers and settles with a spring (src/hypr/plugins/mars-swipe)
source("mars-swipe")
-- a resized window waits for its app's new layout, then moves with it as one image (src/hypr/plugins/mars-resize)
source("mars-resize")
-- shake the pointer and the cursor grows so you can find it (src/hypr/plugins/mars-shake)
source("mars-shake")
-- throw a floating window: it glides, and parks at the edge it is thrown at (src/hypr/plugins/mars-fling2snap)
source("mars-fling2snap")
-- pinch four or five fingers and the desktop shrinks into the overview (src/hypr/plugins/mars-pinch)
source("mars-pinch")
-- blurred backdrops drawn as lens glass for Settings > Windows > Glass (src/hypr/plugins/mars-glass)
source("mars-glass")
-- floating workspaces: windows float in place, open where their app last sat, minimize (src/hypr/plugins/mars-float)
source("mars-float")
-- Settings > Windows (spacing, focus, the dent): last, so its choices win
source("window-choices")
-- hyprctl marscaret: where the text caret is, for mars-emoji (src/hypr/plugins/mars-caret)
source("mars-caret")
-- tells the shell who starts and stops capturing the screen, for the bar's privacy indicator (src/hypr/plugins/mars-capture)
source("mars-capture")
-- tells core that a key or button was pressed, never which, for key and click sounds (src/hypr/plugins/mars-clicks)
source("mars-clicks")
-- text Hyprland draws itself follows the fonts when they change (src/hypr/plugins/mars-fonts)
source("mars-fonts")
-- the zoom keys go on from where the screen is (src/hypr/plugins/mars-zoom)
source("mars-zoom")
-- a fullscreen game keeps its frame rate when the screen refuses its frames (src/hypr/plugins/mars-scanout)
source("mars-scanout")

-------------------
--- PERMISSIONS ---
-------------------

-- See https://wiki.hypr.land/configuring/core/advanced-configuration/permissions/
-- Please note permission changes here require a Hyprland restart and are not applied on-the-fly
-- for security reasons

-- hl.config({ ecosystem = { enforce_permissions = true } })

-- hl.permission({ binary = "/usr/(bin|local/bin)/grim", type = "screencopy", mode = "allow" })
-- hl.permission({ binary = "/usr/(lib|libexec|lib64)/xdg-desktop-portal-hyprland", type = "screencopy", mode = "allow" })
-- hl.permission({ binary = "/usr/(bin|local/bin)/hyprpm", type = "plugin", mode = "allow" })


-- last: the user's own lines, so they win
source_users("user")

-- Runs one of the files above again (a Settings change in mars-core, new colours from
-- mars-theme and setup.sh: hyprctl eval). A reload would too, but it also applies the monitors
-- again, and the screens can blink. user.lua isn't run again: its binds and hl.on handlers
-- would be added a second time.
function mars_run_again(file)
    dofile(mars_hypr_dir .. file)
end

-- Reduce motion and Reduce transparency win over a person's own animations and opacity, wherever
-- they set them: in user.lua, or below the line that loads this file. So what they change goes on
-- once more when everything has loaded.
if mars_motion_reduced or mars_solid_again then
    hl.on("config.reloaded", function()
        if mars_motion_reduced then
            mars_run_again("motion.lua")
        end
        if mars_solid_again then
            mars_solid_again()
        end
    end)
end

-- An update takes a file away before it writes the new one, and Hyprland loads the settings again right
-- then. It only watches the files it found, so without this what that file does stays gone.
if #missing > 0 then
    local waiting
    waiting = hl.timer(function()
        for _, path in ipairs(missing) do
            local file = io.open(path)
            if file then
                file:close()
                waiting:set_enabled(false)
                hl.dispatch(hl.dsp.reload_config())
                return
            end
        end
    end, { timeout = LOOKS_AGAIN_MS, type = "repeat" })
end

if #errors > 0 then
    error(table.concat(errors, "\n"), 0)
end
