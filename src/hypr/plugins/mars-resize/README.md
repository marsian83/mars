# mars-resize

When a window changes size (a tile reflows, a window opens or closes beside it, SUPER + -),
Hyprland tells its app the final size and moves the box there over ~0.5 s. In between it
draws whatever buffer the app has at that buffer's own size: the old frame cropped, then the
new one with an empty strip beside it, then the new layout pops in.

With this plugin:
- **It waits for the app.** Every window resized in one layout change holds still, as a group,
  until each app has drawn its new layout (at most `wait` ms, 150 by default). Some apps
  first draw the old content at the new size; that frame doesn't count. When the change
  opens or closes a window, nothing waits: the others make room as it arrives or leaves.
- **It moves with one frame.** The box then moves to its new size showing the app's latest
  frame scaled to the box: one image at the window's own opacity, so blur stays as it is. A
  key repeat that resizes it again shows the next layout the same way.
- **It never cuts content.** Where a frame has a band of one flat colour across its whole
  height (an empty editor area, say), that band alone is narrowed or widened and the rest
  stays sharp. Anything else is scaled.

Left alone: windows opening, dragging with the mouse, X11 apps, windows on hidden workspaces,
rotated monitors, and any window whose animation is off.

## How it works

One hook on Hyprland's window `setBox`. When a box changes size, the plugin:
1. Draws the window's current frame into a buffer, before the app hears of the new size.
2. Holds the window's move and size animations with a copy of their config that never
   advances, so the goal and the size Hyprland sends the app stay Hyprland's own.
3. Adds a window transformer (Hyprland 0.57's window transform hook) that hides the app's
   surfaces and draws the plugin's frame in their place. Screen sharing or capturing that one
   window still shows the app's own surfaces.
4. Before each frame, draws the app's surfaces again if any of them committed. A frame at a
   new size counts once it differs from the one on screen (a downscaled copy of both is
   compared), or once it has looked the same for 50 ms: a terminal's text barely reflows, and
   nothing in the pixels tells that from an app showing its old content at the new size. A
   window seen doing the latter (its next frame at that size differs) gets 250 ms from then
   on. Then the group is released and the animations run.
5. When the box has settled and the app has drawn its final size, it takes the transformer
   off and frees everything.

## What it costs

- **Idle:** the `setBox` hook: per call, a check that it is a window that can animate, and a
  size comparison; a flag set when a window opens or closes. No timers or buffers.
- **While a window resizes (~0.5 s):**
  - per app commit: one offscreen draw of its surfaces, plus, when the size changed or a flat
    band has to be found again, a downscaled readback of at most 640x400;
  - per frame: nothing more, or one shader pass while a flat band moves;
  - measured in a nested session at 1.67 scale: 0.3-1.3 ms of compositor time per frame;
  - memory: one monitor-sized buffer per resizing window, one shared, one more for a moving
    band (about 21 MB each at 2880x1800), freed when the last window settles.

## Settings

In `hypr/.config/hypr/mars-resize.lua`:
- `enabled` (true): false leaves resizing to Hyprland.
- `bands` (true): narrow or widen a flat band instead of scaling, where a frame has one.
- `wait` (150): the longest hold for an app's new layout, in ms, counted from the first
  resize of a layout change (key repeats don't extend it, so a held key never freezes the
  window). A window let go before its app has drawn moves with its old frame scaled until the
  new layout comes.
- `debug` (false): a `marsresize>>STEP,APP,DETAIL` line on socket2 for each step of each
  resize (`morph`, `retarget`, `arrived`, `moving`, `band`, `settled` with its cost)
  (`nc -U $XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket2.sock | grep marsresize`).

## Earlier versions

- Crossfading the old frame into the new one: a double image, and it flickered.
- Sending the app every size the box passed through: apps can't lay out that fast.
- Both frames stretched and crossfaded over the whole move: a sharp and a stretched copy of
  the same text on top of each other, and SUPER + - blinked (two translucent layers hid the
  blur behind them).
- Cutting the frame at its quietest band, with the other frame filling gaps: the cuts went
  through words and the gaps showed the other layout.

## Remove it

1. Delete `source("mars-resize")` and its comment from `hypr/.config/hypr/hyprland.lua`.
2. Delete `hypr/.config/hypr/mars-resize.lua` and this folder.
3. Delete the two `mars-resize.so` lines from `.gitignore`.
4. `hyprctl plugin unload $MARS_PREFIX/lib/mars/plugins/mars-resize.so`, then delete that file.
