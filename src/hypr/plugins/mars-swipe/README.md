# mars-swipe

Makes the three-finger workspace swipe follow the fingers and hand off to physics on
release, instead of jumping into a fixed animation, and keeps every workspace slide
from tearing.

What changes compared to plain Hyprland:
- **The page stays under the fingers.** Hyprland moves the page by libinput's gesture
  deltas, which are accelerated: a fast swipe runs far ahead of the fingers. The plugin
  reads the touchpad itself (its `/dev/input/event*` node, read-only, shared with libinput)
  and moves the page by how far the fingers really travelled: `page_mm` of travel is one
  workspace, at any speed, updated at the pad's own report rate. Release speeds come from
  the same kernel timestamps. Reading the node needs the user in group `input`; without
  it (or on a pad without multitouch slots) it falls back to Hyprland's deltas.
- **Letting go keeps the speed.** Hyprland starts its normal workspace animation from
  wherever the page is, ignoring how fast the fingers moved (a slow drag let go at 40%
  used to leap away at ~18,000 px/s). Here both workspaces settle with a spring that
  starts at the fingers' own speed, so there is no seam at release.
- **Where it lands is decided by where it is heading.** The speed over the last ~70 ms
  before lifting is projected forward (`projection` seconds). It switches if that point
  is past half a page on the side you dragged toward, or if you flicked toward it at
  100 mm/s or faster (1.2 pages/s on the fallback deltas). Flicking back toward where you started cancels. Fingers that
  rested ~80 ms before lifting count as still.
- **No swing past where it lands.** A hard flick back toward home would carry the page past
  it, showing empty space on the far side. The release speed toward the goal is trimmed so
  the speed adds at most 0.17% of the screen past home (0.33% on a switch, 3 and 6 px on a
  1800 px screen) to what the spring does anyway.
- **Rubber band at the ends.** Where Hyprland used to stop dead (no workspace that way and
  none to create, or past a full page) the page follows with growing resistance and
  springs back on release.
- **Catch it mid-flight.** Starting a new swipe while a page is still settling picks it up
  where it is on screen, so swipe-swipe moves two workspaces without a jump.

- **No torn strip while a workspace slides.** Hyprland's workspace animation redraws only
  the boxes of the windows that move, and that left a strip of the
  previous frame on screen (fixed with `debug:damage_tracking 0`). While a workspace on a monitor is sliding or fading, or a
  swipe is in progress there, the plugin marks that whole monitor for redrawing just before
  each frame. This covers keyboard switches too, and holds with `enabled = false`.

- **Tells the shell where the page is.** Each frame Hyprland draws during a swipe it posts
  `marsswipe>>move,SESSION,MONITOR,FROM,TO,SHIFT` on Hyprland's event socket: `SHIFT` is how
  far the page has moved in pages, positive toward the next workspace and past 1 while
  stretched; `TO` the workspace sliding in, `FROM` while none exists yet (a new one, or a
  stretch at an end). `marsswipe>>end,MONITOR` comes the first frame the swipe is
  over, however it ended (landed, cancelled, config reloaded, plugin unloaded).
  The shell's wallpaper and bar follow these, so they move with the page, stretch included.
  Also with `enabled = false`, from Hyprland's own page.

Keyboard switches, the touchscreen edge swipe and everything else keep Hyprland's own
animation. The spring is Hyprland's own (`spring:mars_swipe`): the plugin only gives the
two workspaces a private copy of their animation settings with the curve swapped, starts
it with the finger speed, and puts the shared settings back when it ends.

What it costs: nothing while idle (three function hooks on the trackpad workspace
gesture and a check of the workspaces before each frame Hyprland draws anyway, no timers; after the first swipe the touchpad node stays open but unwatched, so
it never wakes the compositor). During a swipe, a little arithmetic per touchpad frame
(~145 a second on this pad).

How the touchpad is found: at each swipe start, the touchpads Hyprland has (libinput's
sysname, e.g. `event7`), checked for multitouch slots with a resolution in units/mm. The
first one with two or more fingers down is used. The fingers' tracked positions are read
back with `EVIOCGMTSLOTS` at the start and after a `SYN_DROPPED`, so the page starts
exactly where the fingers are. Each frame moves the page by the mean motion of the fingers
that were down in both frames (the fastest N, where N is the gesture's finger count, so a
resting thumb doesn't slow it), which means a finger landing or lifting never jumps it.
The direction and `workspace_swipe_invert` are applied exactly as Hyprland applies them to
its deltas (libinput doesn't apply natural scrolling to gestures, so neither does this).

## Options

`hypr/.config/hypr/mars-swipe.lua` loads it. Its options sit under `plugin:mars_swipe:` (set one in `~/.config/hypr/user.lua`); the spring's two default to the shell's `SLIDE` feel in `src/mars-shell/ui/feels.json`, so the wallpaper's depth settles with the windows:

| option | default | meaning |
|---|---|---|
| `enabled` | `true` | `false` gives Hyprland's own swipe back, exactly |
| `response` | `0.32` | spring period in seconds; lower settles faster |
| `damping_ratio` | `0.83` | 1 never overshoots; 0.83 gives a hard flick a ~20 px bounce, 0.9 one too small to see |
| `projection` | `0.15` | seconds of release speed added before deciding to switch |
| `stretch` | `0.05` | farthest the rubber band pulls past an end, as a share of the screen |
| `page_mm` | `32` | finger travel in mm that moves one whole workspace (times the gesture's `scale`) |

While it is on, `gestures:workspace_swipe_cancel_ratio` and
`workspace_swipe_min_speed_to_force` no longer matter for the trackpad swipe.
`workspace_swipe_distance`, `_invert`, `_create_new`, `_direction_lock` still do
(`workspace_swipe_distance` only as the unit for the fallback deltas; `page_mm` sets the
gain when the touchpad is read directly).

The defaults are the tuned values (a normal stroke here is 15-28 mm, so 32 mm per
workspace takes a typical swipe ~75% of the way). Changing an option with
`hyprctl eval 'hl.config(...)'` shows up in `hyprctl getoption` but does not reach the
running plugin; to try a value, change the default in `main.cpp` and reload the plugin.

Known: a rubber band released while still moving outward carries on ~45 px further past
the edge before it returns (only the speed toward the goal is capped).

The plugin refuses to load into a Hyprland it was not built for. After an update `setup.sh`
rebuilds it, or `mars-plugins-repair` does at the next login.
