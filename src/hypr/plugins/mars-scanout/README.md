# mars-scanout

A fullscreen game's frame that its screen has refused once is not offered to it again.

Mars lets Hyprland hand a fullscreen game's frames straight to the screen (direct scanout,
`render:direct_scanout = 2` in `looknfeel.lua`). A screen can refuse them, most often on a laptop
where the game draws on the NVIDIA chip and the panel hangs off the AMD or Intel one. Hyprland
(0.57.2) then draws the frame itself, which is right, but it offers the next frame again. Each failed
attempt also puts the screen's format back in a way that counts as a change, so the frame drawn
after it sets the whole screen up again (a modeset) and waits for it: games ran at a half or a third
of the refresh rate, with the graphics chip idle.

## How it works

The display library (aquamarine) marks a frame buffer the screen refused
(`CDRMBufferUnimportable`) and turns it down from then on. The plugin hooks
`CMonitor::attemptDirectScanout` and, for a marked buffer, answers "no" before Hyprland touches the
screen's state. Every other frame goes on as before, so direct scanout stays on wherever it works:
nothing here looks at the vendor, the model or the number of chips.

- Each new buffer is still tried once. Games reuse a few, so that is a handful of modesets on
  entering fullscreen. A game that makes a new buffer for every frame is not helped.
- DisplayLink screens (evdi) could still show a marked frame by copying it. Hyprland draws it instead.
- If Hyprland changes the function, the plugin doesn't load and games behave as without it.

It has no options, and runs only while an app fills the screen.

To see it: on such a laptop with a game in fullscreen, `hyprctl monitors` says `directScanoutTo: 0`
and `directScanoutBlockedBy: null` with or without the plugin. The modesets are what changes: count
the kernel's atomic commits that allow one (`drm_mode_atomic_ioctl`, flag `0x400`).

Remove it once Hyprland stops offering refused buffers
([hyprwm/Hyprland#17145](https://github.com/hyprwm/Hyprland/issues/17145) is the same cause on
Apple laptops, closed without a fix).
