# mars-fling2snap

Pick up a floating window and it lifts a little. Let go slowly and it drops where it is.
Let go fast and it is thrown: it glides on a spring and stops where the throw carries it,
or, if the throw would carry it past a screen edge, parks against that edge. A throw never
resizes a window.

How it behaves:
- **Which drags.** Any move of a floating window: SUPER + left drag, an app's own title
  bar, a tab pulled off a group bar. Resizes, tiled windows (also a tiled window dragged
  out), fullscreen windows and windows on a workspace with a fullscreen window are left
  alone. A maximized window doesn't count: the windows over it lift and throw.
- **Resizes stop at the screen.** Resizing a floating window, by an edge or a key, stops each
  edge at the screen's usable area (inside the bar and the outer gaps). An edge already past
  it stays where it was.
- **A border grab resizes that edge.** Grabbing a floating window's border resizes only the
  edge under the pointer; the last stretch before a corner grabs the corner.
- **Lift.** While held, the window is drawn 2% larger about the point you grabbed, with a
  soft shadow under it in the theme's shadow colour and the window's own corners. Only the picture grows: the window's size, position and input stay
  the same, and at rest it is drawn exactly as Hyprland draws it.
- **Drop or throw.** The release speed is the pointer's speed over the last 70 ms before
  the button came up, so a pause before letting go reads as slow. Under `throw_speed`
  (500 px/s) the window drops where it is.
- **Glide.** A throw takes the window where `carry` of the release speed would take it
  (Settings > Windows "How far a throw carries": Short, Medium or Far, 0.18, 0.30 or 0.45 s). If that spot is on the screen, the window glides there and stays floating.
- **Park.** If the throw would carry it past an edge, the window parks against the edge
  it reaches first: on a side at the height where it got there, at a corner when it gets
  there near one (`corner`, 15% of the edge) or the throw also overshoots the other way,
  and at the top or bottom on the nearest of three stops (25%, 50%, 75% of the width).
- **Lines up with tiles.** The edges are the screen minus the bar and the workspace's
  outer gap, measured to the window's border, so a parked window sits where a tiled one
  would.
- **Stays parked.** A parked window follows when the space around it changes: the gaps
  toggle, the spacing in Settings, the bar, a monitor mode change, or the window's own
  size (it moves with the resize, on the same curve, so its edge stays put). It stops
  being parked when you drag it, something else moves it, you move it to another
  workspace, it goes tiled or fullscreen, or it closes.
- **Docking.** When its workspace moves to another monitor (moved by hand, or carried over
  when a screen goes away: the lid closed on a dock, a cable pulled), a parked window keeps
  its edge, stop or corner on the new monitor.
- **Catch.** Grab a window while it glides and it stops under the pointer.
- **One screen.** A throw never crosses to another monitor.

The glide is Hyprland's own move animation driven by a spring, so it shows up only where
window animations are on; with them off a throw lands at once. The glide and the lift move
on the system's throw spring, the same one the shell's motion uses (`THROW` in
`src/mars-shell/ui/feels.json`).

## Cost

Nothing per frame when no window is held, lifting or gliding. The pointer is sampled only
while a window is held. The glide is Hyprland's animation. Parked windows cost a short
check when Hyprland recomputes a workspace's work area and while a parked window resizes;
with nothing parked that check is skipped.

## Turning it off

Settings > Windows > Throw windows. That sets `plugin:mars_fling2snap:enabled`, and
`false` removes every hook and listener, lets go of any lift and glide, and forgets parked
windows.

## Settings

`enabled` and `carry` come from Settings (`window-choices.lua`); the rest from
`hypr/.config/hypr/mars-fling2snap.lua`:

| Option | Default | |
|---|---|---|
| `enabled` | `true` | everything on or off (set from Settings) |
| `carry` | `0.30` | s of release speed a throw carries the window (set from Settings) |
| `response` | the throw feel, `0.36` | spring response, s (left unset: the system's feel) |
| `damping` | the throw feel, `0.88` | spring damping ratio, 1 = no overshoot (left unset) |
| `throw_speed` | `500` | px/s; a slower release is a drop |
| `overshoot` | `24` | px, most a glide may pass its rest |
| `corner` | `0.15` | share of each edge's ends that sends a throw to the corner |
| `side` | `0.25` | top and bottom stops at `side`, 0.5 and 1 − `side` of the width |
| `lift` | `1.02` | scale while held |
| `reduced_motion` | `false` | a held window isn't lifted; `hypr/motion.lua` sets it while Reduce motion is on. A throw then lands at once, as windows' own animations are off |

## When something goes wrong

Every way into the plugin runs inside a guard. An error turns the plugin off until it is
loaded again, puts every window back to normal and shows a notification naming where it
failed; Hyprland keeps running.

Built and installed by `mars-hypr-plugins` (setup.sh) like the other plugins.
`make test` runs the resting-place tests; `../shared/rig` with this folder's `rig.lua`
tries it in a private Hyprland. Agents: `CONTEXT.md`.
