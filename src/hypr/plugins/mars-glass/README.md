# mars-glass

Settings > Windows > Glass > Clear, and Bar & Panels > Glass. Where Hyprland draws blur behind a
window or a layer surface, this plugin draws that blurred backdrop through a lens instead:

- **Bend.** A band up to 44 px wide inside the rounded edge is a convex glass bevel: a ray
  straight down refracts through it (glass IOR 1.5), so the backdrop is pulled in from beyond
  the edge, hardly at all deep inside and most at the rim, with the red and blue pulled slightly
  apart. Toward the rim the band shows the backdrop unblurred, so the bend reads as sharp
  content compressed into the edge; the interior keeps the blur.
- **Darken.** The backdrop's brightness is squeezed into a lower range and its colour raised,
  so the glass gets darker without turning grey.
- **Rim.** A thin, crisp light along the rounded edge, bright at the top left, faint at the
  bottom right, dimmer on windows without focus.

A surface that asks for blur in a region (ext-background-effect, as the shell's bar and panels
do) gets the lens once per card of that region, each with the card's own box and rounded corners,
instead of once over the whole, mostly invisible surface.

The blur itself stays Hyprland's (`decoration:blur:size`, `passes`), for windows and panels alike.

## Options

| Option | Type | Does |
|---|---|---|
| `plugin:mars_glass:bend` | int 0-100 | windows: pull at the rim, 0.8 logical px per unit; 0 is none |
| `plugin:mars_glass:rim` | bool | windows: the rim light |
| `plugin:mars_glass:darken` | int 0-60 | windows: range `d/100 * 0.04` to `1 - d/100`, saturation `1 + d/100 * 0.9` |
| `plugin:mars_glass:panel_bend` | int 0-100 | the same for layer surfaces (bar, panels) |
| `plugin:mars_glass:panel_rim` | bool | the same for layer surfaces |
| `plugin:mars_glass:panel_darken` | int 0-60 | the same for layer surfaces |

All read each frame. With every option of both sets off the plugin has no hook in at all, so
the blur is Hyprland's, pixel for pixel, at no cost; turning one on hooks in at the next config
refresh (a reload or a run-time `hl.config`).

`window-choices.lua` sets them when `hl.get_loaded_plugins()` lists mars-glass, so the plugin
must be loaded before that file runs. `hl.plugin.mars_glass.status()` returns `{drawing}`: whether
the hooks are in (mars-core's `lens_draws`); the plugin posts `marsstatus>>mars-glass` when it
changes.
`hl.plugin.mars_glass.look()` returns `{bend, rim, darken, panel_bend, panel_rim, panel_darken,
active, hooked, shader}`: the options as clamped and in effect, whether any is on, whether the hooks
are in, and whether the lens shader compiled (always true while loaded: a shader that fails to
compile fails the load).

## Build, load, remove

```sh
make install     # $(PREFIX)/lib/mars/plugins/mars-glass.so (PREFIX /usr unless given); mars-hypr-plugins does this on setup
```

To remove: unload it (`hl.plugin.unload`), delete this folder and its two lines in `.gitignore`.
Nothing else in the repo depends on it; `window-choices.lua` only sets its options when it is
loaded.
