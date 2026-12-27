# mars-press (experimental)

Left or right clicking a window, or tapping it on the touchscreen, presses it in
a little: the content under the cursor or finger bends inward slightly, then eases back out, in about 0.3 s. Only pixels
inside the dent circle are touched. The rest of the window is copied exactly, so
it stays sharp.

It's a Hyprland plugin. On a click it remembers the window and the click point. For
the next ~0.3 s, right after Hyprland draws that window each frame, the plugin adds a
small render step that copies the frame and redraws only the circle under the click,
bent inward. Nothing else in the frame is touched. Inside the dent, pixels are read
with a sharp bicubic (Catmull-Rom) filter, clamped so text doesn't get halos.
Plain bilinear filtering visibly blurred text there.

What it costs:
- **Idle:** one listener on mouse buttons and one on touch-down. Nothing runs per frame, and there are
  no timers or polling. The plugin is about 100 KB.
- **During a press (~0.3 s):** each finished frame marks the dent area as needing
  a redraw, so Hyprland draws exactly one more frame, in step with the screen's
  refresh. Each frame does two small draws over the dent's box only. When the press
  ends, the plugin stops listening to frames.
- **GPU memory:** the shader (a few KB) stays compiled after the first click. The
  frame copy uses Hyprland's shared scratch buffer, which its own blur already uses.
- **Not supported:** rotated or flipped monitors. The dent would land in the wrong
  place there, so they're skipped.

Do not use Hyprland's window transformers for this: they re-blur the background over
the whole screen while active, which darkens everything by about 4%.

The compositor can't tell a button from empty space, so every left/right click on a
window does it. Clicks while SUPER is held (moving or resizing windows) and clicks on
fullscreen windows (games, videos) are skipped; set `skip_fullscreen = false` to dent those too.
Maximized windows do dent.

## Turning it off

Settings > Pointer > Press in where you click. It saves `press = false` under `[windows]` in
`~/.config/mars/settings.toml` (per machine) and applies at once;
`hypr/.config/hypr/window-choices.lua` sets the plugin's `enabled` from that key at every
config load.

## Tuning

Edit `hypr/.config/hypr/mars-press.lua`, or try values live:

    hyprctl eval 'hl.config({ plugin = { mars_press = { dent = 0.04 } } })'       # subtler (default 0.06)
    hyprctl eval 'hl.config({ plugin = { mars_press = { radius = 220 } } })'      # wider bend (default 160)
    hyprctl eval 'hl.config({ plugin = { mars_press = { shade = 0.03 } } })'      # darken the dent a little (default 0)
    hyprctl eval 'hl.config({ plugin = { mars_press = { speed = 1.4 } } })'       # snappier
    hyprctl eval 'hl.config({ plugin = { mars_press = { touch = false } } })'     # clicks only, not taps
    hyprctl eval 'hl.config({ plugin = { mars_press = { enabled = false } } })'   # off until the next reload

`reduced_motion` turns the dent off while Reduce motion is on; `hypr/motion.lua` sets it.

Debugging: `debug_hold = 0.8` freezes the effect at 80% strength, and
`hyprctl eval 'hl.plugin.mars_press.poke()'` presses the window under the cursor.

## After a Hyprland update

An out-of-date build refuses to load; it doesn't crash Hyprland. `setup.sh` rebuilds it,
and so does `mars-plugins-repair` at the next login when the update skipped `setup.sh`.
Until that login the running Hyprland keeps its old copy loaded.

To swap in a new build without logging out, `hyprctl reload` isn't enough because
Hyprland keeps the already-loaded copy. Run:

    make -C src/hypr/plugins/mars-press install PREFIX="$MARS_PREFIX"
    hyprctl plugin unload "$MARS_PREFIX/lib/mars/plugins/mars-press.so"
    hyprctl plugin load "$MARS_PREFIX/lib/mars/plugins/mars-press.so"

## Everything it touches (to remove it)

New files:
- `src/hypr/plugins/mars-press/` (this folder)
- `hypr/.config/hypr/mars-press.lua`
- `$MARS_PREFIX/lib/mars/plugins/mars-press.so` (the built plugin; `/usr/lib/mars/plugins` from
  a package)

Lines added to existing files:
- `hypr/.config/hypr/hyprland.lua`: the `-- experimental: windows dent ...` comment and
  `source("mars-press")`
- `setup.sh`: the `# mars-press Hyprland plugin ...` comment and the
  `build "mars-press failed to build" make -s -C src/hypr/plugins/mars-press install` line under it
- `packages.txt`: mars-press is named in the comment over the build tools (the tools stay:
  mars-caret and the overview's capture helper need them too)
- `.gitignore`: `# built by src/hypr/plugins/mars-press/Makefile` and the two `mars-press.so` lines under it

The Settings switch lives in Settings > Pointer, while its setting is a Windows one
(`windows.set {press}`) that has other choices too, so remove only the press parts (or it shows as "isn't loaded"):
- `hypr/.config/hypr/window-choices.lua`: the `if hl.plugin.mars_press` block at the end
- `src/mars-shell/core/daemon/src/modules/windows.rs`: `PRESS` in `SWITCHES`, `PRESS_OPTION`
  and the `press` part of the state; `PRESS` and `press` in `WindowsSetting`
  (`modules/theme/settings_file.rs`); the `press` lines of `windows` in `core/INTERFACE.md`
- `src/mars-shell/ui/qml/settings/look/PointerPage.qml`: the "Press in where you click" row and
  its `press*` properties; the press words of "Pointer" in `ui/qml/settings/CONTEXT.md`

To remove it, delete those lines and new files, then run `hyprctl reload` (Hyprland
unloads the plugin).
