-- See https://wiki.hypr.land/configuring/core/rules/window-rules/ for more
-- Apps can't maximize themselves, except in the Floating layout: window-choices.lua turns
-- this off there by its name
hl.window_rule({ name = "mars-no-maximize", match = { class = ".*" }, suppress_event = "maximize" })
-- The Floating layout (Settings > Windows > Layout): Hyprland has none, so every window floats.
-- Declared once, here, with its effect; window-choices.lua declares it again with only the
-- match and enabled.
hl.window_rule({
    name = "mars-floating-layout",
    match = { class = ".*", workspace = "s[false]" },
    enabled = false,
    float = true,
})

-- Opacity comes from Settings > Windows > Glass (decoration.active_opacity and
-- inactive_opacity, window-choices.lua). A rule below that must stay solid says "override".

-- Games: fully opaque, so their frames go to the screen untouched (render:direct_scanout in
-- looknfeel.lua) instead of being blended with what is behind. Tagged as games, so variable
-- refresh (vrr = 3) switches on: XWayland games can't say what they are themselves.
hl.window_rule({ match = { class = "^steam_app_.*$" }, opacity = "1 override 1 override 1 override", content = "game" })

-- Fix some dragging issues with XWayland
hl.window_rule({
    match = { class = "^$", title = "^$", float = true, xwayland = true, fullscreen = false, pin = false },
    no_focus = true,
})

-- App-specific tweaks
-- lookupfor existing ones

-- the Firefox family: pages stay solid in front (Zen's sidebar is see-through by its own pref)
hl.window_rule({
    match = { class = "^(zen|firefox|firefox-developer-edition|librewolf|floorp|waterfox)$" },
    opacity = "1 override 1",
})

-- video sites no opacty
-- hl.window_rule({ match = { initial_title = "((?i)(?:[a-z0-9-]+\\.)*youtube\\.com_/|app\\.zoom\\.us_/wc/home)" }, opacity = "1.0 1.0" })



-- Remove 1px border around screenshots (slurp's selection layer)
hl.layer_rule({ match = { namespace = "selection" }, no_anim = true })
-- A top layer that maps while something is fullscreen stays behind it, like the ones that
-- were there before (on by default, the bar showed over a fullscreen app whenever setup.sh
-- restarted mars-shell). The bar is the only top layer.
hl.config({ layers = { allow_new_top_layers_over_existing_fullscreen = false } })

-- The emoji picker's click-outside catcher is an overlay, so it still works over something
-- fullscreen; order 1 keeps it under the picker's card (higher sits lower).
hl.layer_rule({ match = { namespace = "mars-emoji-catcher" }, no_anim = true, order = 1 })
hl.layer_rule({ match = { namespace = "mars-lens" }, no_anim = true })
hl.layer_rule({ match = { namespace = "mars-share" }, no_anim = true })
hl.layer_rule({ match = { namespace = "mars-overview" }, no_anim = true })
-- the lock's veil must be whole on its first frame: unlocking shows it straight away
hl.layer_rule({ match = { namespace = "mars-lockveil" }, no_anim = true })
hl.layer_rule({ match = { namespace = "mars-flash" }, no_anim = true })
-- the bar slides out of the top edge when SUPER+SHIFT+SPACE hides or shows it; Hyprland moves
-- the last frame, so the shell draws nothing extra
hl.layer_rule({ match = { namespace = "mars-bar" }, animation = "slide top" })
-- the dock slides its slab out itself before it unmaps: Hyprland's own slide would blur behind
-- the whole surface, the slab's shadow room included
hl.layer_rule({ match = { namespace = "mars-dock" }, no_anim = true })
-- the icon lifted out of the dock is drawn from the first frame of a drag
hl.layer_rule({ match = { namespace = "mars-dock-lift" }, no_anim = true })
-- the shell's wallpaper crossfades on its own spring
hl.layer_rule({ match = { namespace = "mars-wallpaper" }, no_anim = true })
-- mars-shell's layers (its panels, the toasts, the lightbox, the frost under a sheet):
-- Hyprland fades each in and out whole, which takes the compositor's blur behind their
-- glass with it; the cards themselves spring in and out on their own.
for _, layer in ipairs({ "mars-session", "mars-power", "mars-clipboard", "mars-emoji", "mars-wifi",
    "mars-bluetooth", "mars-sound", "mars-vpn", "mars-osd", "mars-dictate", "mars-media", "mars-notifications",
    "mars-toasts", "mars-polkit", "mars-setup", "mars-launcher", "mars-lightbox", "mars-calendar",
    "mars-frost", "mars-inbox", "mars-inbox-call", "mars-welcome", "mars-welcome-aside", "mars-privacy", "mars-privacy-corner" }) do
    hl.layer_rule({ match = { namespace = layer }, animation = "fade" })
end
hl.layer_rule({ match = { namespace = "^mars-ext\\..+" }, animation = "fade" })

-- Float LocalSend and fzf file picker
hl.window_rule({ match = { class = "(Share|localsend)" }, float = true, center = true })

-- Dictation, the Inbox and the file picker: windows of mars-shell's own process, each with its own class.
hl.window_rule({ match = { class = "^com\\.marslinux\\.dictation$" }, float = true, center = true, size = { 600, 720 } })
-- The Inbox: chats at the left, a conversation at the right.
hl.window_rule({ match = { class = "^com\\.marslinux\\.inbox$" }, float = true, center = true, size = { 1100, 760 } })
-- The file picker: the shell draws the card, its shadow and its blur, and the box is bigger than
-- the card, so Hyprland's border, rounding and shadow stay off. The client picks the size.
-- It maps as "File Picker" and only then takes the app's title: the first rule must match the
-- current title so the first configure is floating; the second keeps the looks after the rename.
hl.window_rule({
    match = { class = "^com\\.marslinux\\.picker$", title = "^File Picker$" },
    float = true, center = true,
})
hl.window_rule({
    match = { class = "^com\\.marslinux\\.picker$", initial_title = "^File Picker$" },
    float = true, center = true, border_size = 0, rounding = 0, no_shadow = true,
    dim_around = true, animation = "popin 100%", opacity = "1 override 1 override",
})

-- Settings: its own process, closed = gone; it sizes itself to fit the output.
hl.window_rule({ match = { class = "^com\\.marslinux\\.settings$" }, float = true, center = true })

-- Calculator: its own process, closed = gone; it sizes itself from the last size used.
hl.window_rule({ match = { class = "^com\\.marslinux\\.calculator$" }, float = true, center = true })

-- Viewer: one window per folder, shaped to the picture or page it opened on.
hl.window_rule({ match = { class = "^com\\.marslinux\\.viewer(\\.next-dev)?$" }, float = true, center = true })

-- Picture-in-picture overlays
hl.window_rule({ match = { title = "(Picture.?in.?[Pp]icture)" }, tag = "+pip" })
hl.window_rule({
    match = { tag = "pip" },
    float = true,
    pin = true,
    size = { 600, 320 },
    keep_aspect_ratio = true,
    no_anim = true,
    opacity = "1 override 1 override",
    move = { "monitor_w-window_w-40", "monitor_h*0.04" },
})

-- Float Steam
hl.window_rule({ match = { class = "steam" }, float = true })
hl.window_rule({ match = { class = "steam", title = "Steam" }, center = true, size = { 1100, 700 } })
hl.window_rule({ match = { class = "steam", title = "Friends List" }, size = { 460, 800 } })

-- Floating windows
-- hl.window_rule({ match = { float = true }, animation = "slide" })
hl.window_rule({ match = { tag = "floating-window" }, float = true, center = true, size = { 800, 600 } })

hl.window_rule({ match = { class = "org.pulseaudio.pavucontrol" }, tag = "+floating-window" })
hl.window_rule({ match = { class = "^xdg-desktop-portal-gtk$" }, tag = "+floating-window" })

-- mars-shell's own app windows draw their glass themselves, so the text stays solid
hl.window_rule({ match = { class = "^com\\.marslinux\\..*$" }, opacity = "1 override 1 override" })

-- The terminal's glass: window-choices.lua gives it its match and fade. Before the always-solid
-- rule, so that one wins for an always-solid terminal.
hl.window_rule({ name = "mars-terminal-glass", match = { class = "^$" }, enabled = false })
-- Fullscreen (not maximized), the terminal is drawn solid: its own alpha is ignored, so the
-- see-through background it draws for the glass shows as its colour, a little darker
hl.window_rule({
    match = { class = "^com\\.mitchellh\\.ghostty$", fullscreen_state_internal = 2 },
    force_rgbx = true,
})

-- Always solid: the apps listed in Settings > Windows > Glass. Declared once, here, with its
-- effect; window-choices.lua declares it again with only the match and enabled. Last in the
-- file: a named rule keeps its first place, and a later rule wins over an earlier one.
hl.window_rule({
    name = "mars-always-solid",
    match = { class = "^$" },
    enabled = false,
    opacity = "1 override 1 override 1 override",
})

-- Scroll nicely in the terminal
hl.window_rule({ match = { initial_title = "Ghostty" }, scroll_touchpad = 0.8 })

-- Scroll nicely in the vscod
hl.window_rule({ match = { initial_title = "VSCodium" }, scroll_touchpad = 1.25 })
hl.window_rule({ match = { initial_class = "code-oss" }, scroll_touchpad = 1.25 })
hl.window_rule({ match = { initial_class = "Code" }, scroll_touchpad = 1.25 })
hl.window_rule({ match = { initial_class = "com.microsoft.VSCode" }, scroll_touchpad = 1.25 }) -- 1.146+
