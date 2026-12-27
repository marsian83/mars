# mars-zoom

Super + Ctrl + Plus and Minus zoom the screen the pointer is on, once `zoom_keys` is on in
settings.toml's `[accessibility]`.

The pinch zoom (Super + two fingers) changes a screen's own level and leaves `cursor:zoom_factor` as it
was, and nothing in Lua or `hyprctl` can read that level. So keys that set the option jump: after a
pinch to 3x, Plus would lead to 1.25x. `hl.plugin.mars_zoom.zoom("in" | "out" | "off")` steps from the
level the screen has. "off" brings every screen back to 1x.

- Each step is 1.25x, from 1x to 10x, the most the option allows. The pinch goes to 100x: "in" leaves a
  deeper level alone, "out" comes back to 10x.
- A held key takes a step every 90 ms at most, however fast keys repeat for typing: 1x to 10x is
  eleven steps, a second.
- It is loaded like every other plugin, the keys on or off, so turning them on needs no reload. It hooks
  nothing and does nothing until a key asks it to.
- Hyprland 0.57 keeps a zoom's old place when the next one ends at the very same level without a glide
  (Reduce motion, or animations off). There every other zoom of a screen starts a hair (0.001) above the step.
  Newer Hyprland looks for the pointer again itself, so `KEEPS_OLD_PLACE` in `zoom.cpp` is only true
  for 0.57 and can go when 0.57 does.
- The keys: `hypr/.config/hypr/bindings/zoom.lua`. They also work on the lock screen, which is zoomed
  like everything else: someone who locks while zoomed has to be able to zoom out.

`make test` checks the steps, `make rig-test` the plugin in a private headless Hyprland.
`tests/hypr-zoom/run` checks which keys are bound when.

What Hyprland itself does with a zoom: only the screen the pointer is on is shown zoomed, screenshots
get the zoomed picture, and reading its settings again puts every screen back to 1x.
