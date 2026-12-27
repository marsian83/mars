# mars-shake

Shake the pointer and the cursor grows so you can find it. Keep shaking and it keeps
growing, up to `max_scale`; stop and it settles back to its size.

How it behaves:
- **A shake, not a fast move.** Pointer motion is cut into strokes wherever it turns back
  (more than 120°). Four quick strokes in a row, each at least 40 px long, under 260 ms and
  faster than 700 px/s, finished within 0.9 s, are a shake. One slow stroke or a pause
  of 120 ms starts the count over. Flicking to a target and back, sweeping wide and slow, or
  jittering by a few pixels never counts. A brisk shake grows the cursor after ~0.3 s.
- **Grows in place.** The cursor scales around its hotspot, so the point it clicks never
  moves. The first shake takes it 45% of the way to `max_scale`; every quick stroke after
  that adds 12% more (faster strokes add more), with a spring that overshoots a little.
- **Sharp at every size.** It draws the theme's own picture of the current shape at the
  size the cursor is at that moment, instead of stretching the small image. A hyprcursor
  theme's SVG drawing (the one Hyprland already holds, `getRawShapeData`) is drawn with
  librsvg at sides 1.41x apart (16, 23, 32, 45, 64, 91, 128 px...), each the first time the
  cursor needs it and only the frame on screen, so a picture is never shrunk by more than
  1.41x. A theme's PNG or Xcursor pictures are used at their own sizes (Adwaita goes up to
  96 px), the smallest at least as big as the cursor. Animated shapes (the busy spinner)
  keep animating.
- **Stays while you shake.** Once it is big, every quick stroke grows it more right away,
  and any back-and-forth stroke (20 px, under 450 ms) keeps it big, so a sloppy stroke
  mid-shake doesn't start the shrink. Shaking again while it shrinks catches it.
- **Settles back.** `hold` seconds after the last back-and-forth stroke it shrinks back
  with a spring that doesn't overshoot. A click shrinks it right away: you have found it.
- **Never in the way.** Nothing happens while a button is held (drawing, dragging,
  selecting), while an app has locked or confined the pointer (games), while the cursor
  is hidden, or over a fullscreen window (`skip_fullscreen`). Only motion from a real
  mouse or touchpad counts: warps (`hyprctl` cursor moves, focus changes) never do.

## When something goes wrong

Every way into the plugin (pointer motion, clicks, each frame, the hold timer, the draw hook)
runs inside a guard. An error there turns the plugin off until it is loaded again, puts the
cursor back to Hyprland's own, and shows a notification naming where it failed; Hyprland
keeps running. A picture the GPU can't take falls back to the shown cursor scaled. A shrink
that hasn't settled 2 s after it started is ended on the spot, so the software cursor never
outlives the effect, and a screen plugged in while the cursor is big keeps Hyprland's
cursor until the next shake.

Cost: when nothing is shaking, the plugin only looks at each pointer motion event (a few
arithmetic steps). While the cursor is big, Hyprland draws it in software (it is too big for
the cursor plane) and the plugin redraws only the area around it; on the way back it hands
the cursor plane back at its normal size. The theme pictures are read when a shake is
about to trigger and dropped when the cursor is back to normal; a drawn side is held to
16 MB for all its frames (the 54-frame spinner stops at 278 px, a still arrow at 2048).

## Settings

`hypr/.config/hypr/mars-shake.lua`:

| Option | Default | |
|---|---|---|
| `enabled` | `true` | `mars-shake on`/`off`/`toggle` sets it and remembers it |
| `skip_fullscreen` | `true` | never grow over a fullscreen window; over a maximized one it does |
| `max_scale` | `4` | the largest it grows, times its size |
| `hold` | `0.7` | seconds it stays big after the shaking stops |
| `reduced_motion` | `false` | the cursor takes each new size at once; `hypr/motion.lua` sets it while Reduce motion is on |

## Limits

- A cursor that an app draws itself (a cursor surface, not a named shape) is scaled
  from its one image, so it gets soft when big.
- Past a theme's largest picture (96 px for Adwaita: 4x on a 1x screen, 2.5x at scale
  1.6) that picture is stretched. SVG drawings have no such limit below the 16 MB one.
- Captures (grim, screen sharing) show Hyprland's own cursor, not the grown one.

## Files

- `detect.cpp`: strokes and the shake test.
- `grow.cpp`: the size spring, the hold timer, the software-cursor lock and damage.
- `look.cpp`: which picture to draw and where; `xcursor.cpp` reads an Xcursor theme and
  `drawing.cpp` draws a hyprcursor theme's SVG or decodes its PNG (each apart from
  Hyprland's headers, whose `Time` clashes with Xlib's and whose names clash with glib's).
- `main.cpp`: config, input listeners, and the hook on
  `CPointerManager::renderSoftwareCursorsFor` that draws the big cursor.

Built and installed by `mars-hypr-plugins` (setup.sh) like the other plugins.
