# src/motion

Springs, envelopes and the per-window frame clock. `tests/springcheck` holds the maths to a
reference stepper, curve by curve.

## Spring maths (must stay exact)

- `springmath.h`/`.cpp` have no Qt, so tests/springcheck builds them alone.
- Unit mass; `(response, damping)` become `k = (2π / response)²` and `c = 2 · damping · 2π /
  response` (`stiffness()`).
- Semi-implicit Euler in `int(dt / 0.004)` sub-steps (at least one).
- Settled at `|target - value| < precision` and `|speed| < 10 x precision`; then value is
  target, speed 0. `precision` is 1e-3 unless a `Spring` sets its own, in its value's units
  (the wallpaper's parallax: half a pixel).
- `Envelope` is one-pole, rising with time constant `attack` and sinking
  with `release` (a feel's x and y), settled within 1e-3.

## Frame rules

- `dt` is the time since the last frame, capped at 50 ms; the first frame of a run counts as
  1/60 s.
- A window's clock doesn't run until its first frame (of each show) has been swapped: under the
  threaded loop the first frame of a new or reshown window takes 15-30 ms to render (context,
  glyphs, textures), and counting that would skip the start of every entrance. The surfaces
  attach a clock at creation so it sees that first swap.
- A window's `FrameClock` ticks in `afterAnimating` (GUI thread, before the scene is synced to
  the render thread), so what moves there is in that frame. It asks for frames only while
  something on it moves; nothing ticks at rest.
- A window drawn offscreen (the lock screen's canvas, `FrameClock::kDrawnOffscreen` set) is never
  visible yet presents every frame it draws, so it counts as presenting.
- When the window stops presenting (hidden, output gone) no frames come: springs jump to their
  end and say `settled` (a hidden panel settles); a `FrameTicker` waits for frames to come
  back. A spring started on a window that isn't presenting arrives at once.
- A `FrameTicker` with an `interval` (ms) ticks at most that often: it leaves the clock after
  each tick and a timer puts it back, so the window draws only for those ticks, and `dt` is the
  time since its own last tick. A tick that changes an item draws two frames, since the change is
  made inside a frame and asks for the next one; where that costs too much, step from a `Timer` timed
  from the clock (`FlowTile`). An interval is for slow loops where every vsync would draw sub-pixel
  changes (the lens's wash drifts about 0.3 px a frame at 120 Hz).
- A spring runs on the window of its nearest item parent. With none (a spring held by a plain
  object, whose parents are a `LayerSurface` and up, none of them items) it has no clock and
  jumps straight to its target, so such an object declares its springs inside an item it owns.
- A `Presence` adds its `FrameTicker` after its springs, so its end rules see the springs'
  values of the same frame (the clock runs items in the order they were added).

## Reduce motion

`Motion.reduced` is the one value, false until core's `accessibility` topic says otherwise
(`src/shell/reducemotion`, followed once in main() for every window of the process) or the installer
is started with `--reduced-motion`. C++ asks it; QML reads it as `Tokens.reducedMotion`. It is the
process's, not an engine's, so the saved look's second engine follows it too.

With it on, a `Spring`:
- on `Feels.fade` runs as always: that feel means opacity, and a fade is not movement;
- marked `essential` goes to its target at damping 1 and never past it: for what isn't movement but
  is drawn on another feel (progress, a tint), and for what the fingers just let go of. A speed
  that would carry it past is cut to the fastest one that still stops there, `2π / response` times
  the way left. mars-swipe cuts its own the same way, so the windows and the bar's pill land together;
- of any other kind is at its target on the next frame.

That one frame is a whole run (`running` true, the value, `running` false, `settled` once), not the
jump a hidden window makes: what moves a list only while its spring is `running` (`Glide`) still
moves it, and a target followed by a speed settles once. The frame that shows it is the first one
drawn after the change, since the clock ticks before the scene is synced. The switch is asked on
every step, so turning it on ends what is moving on the next frame.

## Feels

- The numbers live only in `ui/feels.json`, compiled in as `:/feels.json`. `Feels` declares a
  property per name (the `MARS_FEEL` / `MARS_ENVELOPE` lines) so QML compiles against them;
  `Feels::load()` in main() reads each once, so a name missing from the file stops the ui at
  start instead of giving a zero spring.
- Adding a feel: one line in feels.json with its `means`, and its `MARS_FEEL` line.
- `leaveLimitMs`: Presence's leave ends by then even when no frames come (output off, screen
  locked). `pressScale`: how far a pressed control sinks. `tripShrink`: how much smaller a
  Presence flying home ends.
- The macros are the one exception to "no macros of our own": the alternative is three
  hand-written lines per feel that must match feels.json's names.

## Liquid

`liquidmath` moves a flat sheet of thick liquid under a hand and gives back how far each point was
carried; `Liquid` (src/design) shows it to a shader. It has no Qt, so `tests/liquidcheck` builds
it alone.

- It runs on the CPU, on 53 x 28 cells: about 0.04 ms a step (Core Ultra 7 258V). The brush is
  wide and the motion dies fast, so a finer grid looks the same; 35 x 18 moved visibly
  differently. On the GPU it took 25 passes and 1.8 MB of textures, and couldn't tell when to stop.
- Two pressure sweeps are part of the feel, not a shortcut: solved fully, the liquid can't give
  under the hand and folds another way.
- Everything is in rates per second, so 60 Hz and 120 Hz feel alike. A long frame is cut into
  steps of 1/60 s at most.

## Throw

`Throw` compiles in mars-fling2snap's throw maths (`src/hypr/plugins/shared/mars_hypr`: release
speed, aim, overshoot cap), so a thrown card and a thrown window land and move by one rule. Those
headers are hidden-visibility (Hyprland plugins share one process), so `Throw`, which holds one
by value, is `Q_DECL_HIDDEN` too; GCC warns about a class more visible than its field.
