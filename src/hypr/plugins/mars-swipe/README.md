# mars-swipe

Makes the three-finger workspace swipe follow the fingers and hand off to physics on
release, instead of jumping into a fixed animation, and keeps every workspace slide
from tearing.

What changes compared to plain Hyprland:
- **The page stays under the fingers.** Hyprland moves the page by libinput's gesture
  deltas, which are accelerated: a fast swipe runs far ahead of the fingers. The plugin
  asks the kernel where the fingers are, on the touchpad Hyprland already has open, and moves
  the page by how far they really travelled: `page_mm` of travel is one workspace, at any
  speed, updated at the pad's own report rate. The user needs no access to `/dev/input`. On a
  pad without multitouch slots it falls back to Hyprland's deltas.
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
- **In a scrolling workspace it scrolls the columns first.** On a workspace using Hyprland's
  `scrolling` layout, with two or more columns along the swipe's axis, a swipe toward
  columns hidden off screen moves the strip of columns instead of the page, under the
  fingers by the same reading (`page_mm` moves the strip one screen width). Letting go
  projects the release speed `projection` seconds ahead and lands on the nearest column
  there (Hyprland's own `scrolling` snap, with `scrolling:focus_fit_method`), and focuses
  it, the columns gliding there on Hyprland's `windowsMove` animation (from rest, not at the
  fingers' speed); a flick at the page's flick speed moves at least one column, and landing
  on the focused column or on the column shown at the start, or a cancelled swipe, puts the strip back where it was and leaves focus alone. Past
  the first or last column the strip pulls with the same rubber band; where Hyprland keeps the
  strip from starting before its first column (`focus_fit_method` other than centre), the
  workspace itself is moved by the stretch and springs back on release (a swipe isn't taken
  for the strip while the workspace is still moving). Which one a swipe
  drives is decided once, when Hyprland starts it (it waits for the first few units of travel, so the direction is
  known): if the strip already shows its end on that side, it is the workspace swipe,
  exactly as on a tiling workspace; otherwise the strip, for the whole swipe. So reaching
  the last column takes one swipe and moving to the next workspace another. A page still
  settling, a full-screen window, an open special workspace, a strip that fits on screen or
  a single column, or scrolling turned off (`togglescrollinhibit`), all leave it the workspace
  swipe; whether the strip shows its end is judged where it is drawn, mid-glide too. The
  pointer is not warped. A swipe started while the columns are still gliding picks them up
  where they are drawn.

- **With Reduce motion on, the page fades instead of sliding.** Both workspaces stay in place and
  one turns into the other under the fingers, by the same reading (`page_mm` is the whole way) and
  with the same rule for which one wins. The bar and the wallpaper don't change at all. Let go, the rest of the fade finishes straight, never past its end, and can
  be caught again from what is shown. Toward a side with nothing there, and past a full page, nothing
  happens. Around a full-screen window the bar shows for the whole swipe, as it does without Reduce
  motion. While a special workspace is open on top, the change comes when the fingers lift. In a
  scrolling workspace the strip still follows the fingers, without the rubber band, and goes
  straight to its column. How it is drawn: `CONTEXT.md`.
- **No torn strip while a workspace slides.** Hyprland's workspace animation redraws only
  the boxes of the windows that move, and that left a strip of the
  previous frame on screen (fixed with `debug:damage_tracking 0`). While a workspace on a monitor is sliding or fading, or a
  swipe is in progress there, the plugin marks that whole monitor for redrawing just before
  each frame. This covers keyboard switches too, and holds with `enabled = false`.

- **Tells the shell where the page is.** Each frame Hyprland draws during a swipe it posts
  `marsswipe>>move,SESSION,MONITOR,FROM,TO,SHIFT` on Hyprland's event socket: `SHIFT` is how
  far the page has moved in pages (how far the fade has come, with Reduce motion), positive toward
  the next workspace and past 1 while stretched; `TO` the workspace sliding in, `FROM` while none exists yet (a new one, or a
  stretch at an end). `marsswipe>>end,MONITOR` comes the first frame the swipe is
  over, however it ended (landed, cancelled, config reloaded, plugin unloaded).
  The shell's wallpaper and bar follow these, so they move with the page, stretch included.
  Also with `enabled = false`, from Hyprland's own page. A swipe that scrolls a strip never
  starts Hyprland's workspace swipe, so it posts no lines.

- **Tells the shell about fingers moving up or down.** Three or four fingers that moved 3 mm, more
  up or down than sideways, are posted as `marsrise>>move,SERIAL,FINGERS,SUPER,MM` per touchpad
  frame (mm up since Hyprland began the swipe, down negative; `SUPER` 1 when it was held then) and
  `marsrise>>end,SERIAL,FINGERS,SUPER,MM,MM_PER_S` at the lift, with the speed of the last 80 ms.
  The overview, the screenshot swipe and the lock swipe follow these.
  Where Hyprland's deltas stand in for the finger positions, one unit is 0.095 mm: libinput counts
  in 1/1000 inch and scales a touchpad by 0.9 * 0.2968.
- **Tells the shell when the touchpad is touched.** `marstouch>>down` comes at the first contact
  after a pause, and then once a second while the touchpad stays in use. mars-core lifts the
  processor's speed hint on it. Both also with `enabled = false`.
- **Tells when a two-finger scroll is let go.** `marsscroll>>lifted` comes when the fingers leave
  the touchpad, and not while they rest. An app only sees that the scrolling stopped. Zen's pull
  to reload goes by it (`share/mars/browser/features/pull-to-reload.sys.mjs`). Also with
  `enabled = false`.

Keyboard switches, the touchscreen edge swipe and everything else keep Hyprland's own
animation. The spring is Hyprland's own (`spring:mars_swipe`): the plugin only gives the
two workspaces a private copy of their animation settings with the curve swapped, starts
it with the finger speed, and puts the shared settings back when it ends.

What it costs: nothing while idle (three function hooks on the trackpad workspace gesture and a
check of the workspaces before each frame Hyprland draws anyway). The touchpad is watched for one
contact, then left alone for a second, so using it wakes the compositor for nothing more than
once a second, and no timer runs once the fingers are gone. During a swipe, a little arithmetic
per touchpad frame (~145 a second on this pad); scrolling a strip also lays out that workspace's
windows each frame, as Hyprland does when it scrolls one. The fade draws a second workspace and one
full-screen copy per frame while it runs, and keeps nothing afterwards.

How the touchpad is found: at each swipe start, the touchpads Hyprland has (libinput's
sysname, e.g. `event7`), checked for multitouch slots with a resolution in units/mm. The
first one with two or more fingers down is used. Until then, and for the first contact, it is the
first touchpad found at load or, while none is open, on pointer motion (at most every 5 s): a
touchpad switched off, unplugged or lost to another console comes back that way.

The file is the one libinput opened, found in `/proc/self/fd` and duplicated. Both share one queue
of events, so the plugin only asks (`EVIOCGMTSLOTS`, where each finger is) and never calls
`read()`, which would take events from Hyprland, nor `EVIOCGKEY`, which empties the queue of key
events. libinput reads the queue in the same loop, which ends the wake-up. logind takes the file
back on a switch to another console or an unplug: the duplicate hangs up and is closed. Each frame moves the page by the mean motion of the fingers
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
| `reduced_motion` | `false` | the fade above; `hypr/motion.lua` sets it while Reduce motion is on. Read when a swipe begins, so changing it mid-swipe waits for the next one |

While it is on, `gestures:workspace_swipe_cancel_ratio` and
`workspace_swipe_min_speed_to_force` no longer matter for the trackpad swipe.
`workspace_swipe_distance`, `_invert`, `_create_new`, `_direction_lock` still do
(`workspace_swipe_distance` only as the unit for the fallback deltas; `page_mm` sets the
gain when the touchpad is read directly).

The defaults are the tuned values (a normal stroke here is 15-28 mm, so 32 mm per
workspace takes a typical swipe ~75% of the way). To try a value, set it in the running session:
`hyprctl eval 'hl.config({plugin={mars_swipe={page_mm=40}}})'`; the next swipe uses it.

Known: a rubber band released while still moving outward carries on ~45 px further past
the edge before it returns (only the speed toward the goal is capped).

The plugin refuses to load into a Hyprland it was not built for. After an update `setup.sh`
rebuilds it, or `mars-hypr-plugins after-update` does before the next login.
