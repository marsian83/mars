# mars-pinch

Pinch four or five fingers in on the touchpad and the desktop shrinks, under your fingers,
into its card in the workspace overview. Spread them with the overview open and the card
pointed at grows back into the screen: the one under the pointer once it has been moved, until
then the one the overview was opened from.

How it behaves:
- **Starts on the first touchpad frame.** The plugin draws the start itself, from the live
  frame, so nothing waits for the shell's screen capture (up to 300 ms). The desktop shrinks
  around where the fingers came down (the pointer) and follows the pinch's centre as it moves;
  for the first fifth of the zoom it stays there, then it is taken home into its card's place in
  the grid, faster near the end (`slotWeight` in `mars_hypr/pinch.hpp`). The space
  around it is the desktop blurred, under the theme's background at 55%.
- **The shell takes over in one frame.** On the compositor frame where the shell's
  `mars-overview` layer first shows, the plugin stops drawing; the shell's first frame already
  has the current card at the same rectangle, because both place it with the same functions
  (`src/hypr/plugins/shared/mars_hypr/pinch.hpp`) from the same numbers.
- **How far.** The pinch scale falling by `reach` (0.45: fingers closing to 55% of their spread)
  is the whole zoom. Past it the zoom goes on against resistance, at most 12% further, and
  comes back when let go.
- **Letting go.** It opens if the pinch was closing faster than 3 zooms a second, or had reached
  35% of the way and wasn't opening back faster than that; otherwise it goes back to the screen.
  The speed is the zoom's over the last 70 ms. A pinch libinput cancels goes back. Opening takes
  up to 260 ms and going back up to 240 ms (ease-out quart, shorter the less there is to go).
- **Spreading in.** With the overview open, spreading four or five fingers zooms into the card
  pointed at (the shell picks and draws it; the plugin only reads the fingers). Let go past 35% of
  the way, or spread out fast, and that workspace opens; otherwise the overview stays.
- **Only four and five fingers.** Two- and three-finger pinches reach apps and Hyprland as
  before. Four- and five-finger ones never do while it is on. The four-finger swipe up still
  opens the overview the old way.

## Hand-off

The plugin keeps the gesture's state in `$XDG_RUNTIME_DIR/mars-pinch.state` (4 KiB, mapped by
both sides; a seqlock, so neither ever waits for the other) and rewrites it on every change: the
phase, the zoom, where the fingers came down and where they are now, when they let go and how
long the settle takes. The shell reads it once per frame, only while a pinch drives the
overview. Times are the monotonic clock in both processes, so both compute the same settle at
the same moment.

Two socket2 events per gesture wake the shell to start and stop reading:
`marspinch>>begin,SERIAL,MONITOR` (a pinch in started), `marspinch>>spread,SERIAL,MONITOR` (a
spread with the overview open) and `marspinch>>end,SERIAL` (fingers lifted). Every gesture
gets its `end`: a four- or five-finger pinch that begins while the last one is still held ends
that one first, as a cancel, and a pinch begin with fewer fingers never touches one in progress.

If the overview hasn't shown 1.5 s after the opening settled, the plugin takes the desktop back
to the screen itself.

## Screen captures

Captures never see the shrinking picture. Each drawn frame is copied into a buffer of the
plugin's before the shrunk desktop goes over it, and Hyprland's copy of the frame for capture
(`CHyprOpenGLImpl::saveBufferForMirror`, which output captures, screen sharing and the shell's
own screen shot read) is taken from that buffer instead. So the shell's overview cards show the
real desktop even when it captures mid-pinch.

Not covered: on an HDR output Hyprland writes the capture copy as a second target of every draw
(`needsUnmodifiedCopy`), not with that copy, and there a capture taken mid-pinch would show the
shrinking desktop. Unused in SDR (10-bit SDR included).

## Settings

`hypr/.config/hypr/mars-pinch.lua` loads it and sets these under `plugin:mars_pinch:`:

| Option | Default | |
|---|---|---|
| `enabled` | `true` | `mars-pinch on`/`off` sets it and remembers it |
| `reach` | `0.45` | how far the pinch scale falls for the whole zoom, `mars-pinch reach N` |
| `dim` | theme background at 55% | the colour over the blurred desktop around the card |
| `reduced_motion` | `false` | draws neither the card nor the backdrop. The events, the number and the times stay, and the shell fades the overview in by them; `hypr/motion.lua` sets it while Reduce motion is on |

The options are read when a pinch starts, so `hyprctl eval` changes apply to the next one.

## Cost

At rest: three listeners on Hyprland's pinch events (a finger count check each), a hook on the
capture copy that does nothing unless a pinch is drawing, and one disarmed timer (the 1.5 s
hand-off wait). No buffers are held. While a pinch is drawing, the monitor is redrawn on each
touchpad frame while the fingers move and on every frame while it settles; when nothing moves
(fingers held still, or open and waiting for the shell) only the frames something else asks
for are drawn, each one whole. A drawn frame costs one copy of the frame, Hyprland's blur of the
screen and one textured rectangle. The copy's buffer is the size of the monitor (about 20 MB of
video memory on a 2880x1800 screen) and is freed once the pinch stops drawing. Until the zoom
or the fingers move, nothing is drawn over the frame.

## When something goes wrong

Every way into the plugin (the three pinch events, each frame, the drawing, the hand-off
wait) runs inside a guard. An error turns the plugin off until it is loaded again, gives the
screen back and tells the shell the pinch is over, and shows a notification naming where it
failed; the rest of the gesture is still kept from apps. Hyprland keeps running.

A monitor unplugged mid-pinch ends the gesture the same way, without turning anything off.

## Limits

- The bar is drawn as part of the desktop, so it shrinks with it; the shell fades its own out.
- A fullscreen app scanned out directly (games) isn't redrawn by the compositor, so nothing is
  drawn until the overview shows.
- Not tried on a rotated monitor.

## Files

- `gesture.cpp`: taking the pinch, the zoom from the pinch scale, where it settles when let go,
  the settle over time, the hand-off wait, the socket2 events.
- `draw.cpp`: drawing each frame (the copy, the blurred backdrop, the card), the hand-off check
  and the hook on `CHyprOpenGLImpl::saveBufferForMirror`.
- `spaces.cpp`: the monitor's cards in the shell's order, and whether `mars-overview` is on it.
- `state.cpp`: the shared-memory file.
- `main.cpp`: config, the hook and the pinch listeners.

Built and installed by `mars-hypr-plugins` (setup.sh) like the other plugins.
