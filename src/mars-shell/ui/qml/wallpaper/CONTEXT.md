# qml/wallpaper

The desktop picture, drawn by the shell (a swaybg restart on every change
blinked the screen). One `Wallpaper` layer surface per output on the Background layer, ignoring
exclusive zones, keyboard none and input-transparent, so desktop clicks reach the compositor.
Hyprland must not animate it: `hl.layer_rule({ match = { namespace = "^mars-wallpaper$" }, no_anim = true })`.

- The picture is `WallpaperPicture` (qml/design), the same part the Settings preview shows, so
  both always show the same file the same way: `Tokens.wallpaperUrl`, which is `wallpaper.file`
  when core publishes it, else the `~/.config/mars/theme/wallpaper` link with a query made of the
  topic's fields. Prefer the file: core publishes the new state before `theme.apply` moves the
  link, so a load keyed on the state can read the link while it still names the old picture.
- A new picture is decoded off the GUI thread at the output's pixel size, cropped to cover, and crossfaded in on `wallpaperFeel` only once it is ready; the old one is
  then dropped, so one texture is kept at rest and two only while fading. A change during a fade
  waits for the fade and loads only the newest. The surface is shown only once its first picture
  is ready, so an output never shows a frame of nothing.
- One decode per picture and pixel size is shared (`RecolouredPicture.shared`, Qt's pixmap
  cache) by this layer, the output's two lock faces and the overview's cards. All of them size it
  from the output's pixel mode on `hypr.monitors` (`OutputPixels`, turned for a rotated output),
  not from their window's scale: a window learns its output's fractional scale only once it is
  mapped there, so a size worked out from it differed between windows made at different times,
  and so did the cache key. Nothing is decoded until that row has arrived. It can't go stale: core names every new
  picture's file anew, and the fallback link's url carries the topic's fields.

## Parallax

The layer moves its picture by depth (`Parallax`, qml/design/MOTION.md) and routes it the
triggers; each output's layer moves on its own.
- A workspace switch is its own output's `active_ws` changing on `hypr.monitors`, the direction
  by number (Hyprland slides by id the same way). The first row seen only sets where it is.
- A swipe is `hypr.swipe` on this output (`WorkspaceSwipe`, shared with the bar): where the
  mars-swipe plugin has the page, so the picture follows the page itself, past its neighbour
  when the page is stretched and back the same way. Any `end` lets go, whichever output it was
  following on.
- The desktop is covered while `Shell.shown` has `overview` or the session lock is held (asked
  for or locked). While covered a workspace change only moves `shownWorkspace` and a swipe is
  ignored: the cover owns the switch.
- The lock steps the picture back only at `SessionLock.Locked`: until Hyprland sends `locked` it
  keeps drawing the desktop (ui/src/shell/CONTEXT.md), so stepping back at the ask showed the
  jump, and a refused lock never reaches `Locked`, so it never steps back or settles. It settles
  forward on every output when the stage leaves `Locked`, as the veils start uncovering: the
  first moment the desktop is drawn again (under the lock no frames come).
- While the launcher is up the picture sits at `restDepth` -0.5 (the opposite way from a step
  back) on every output, unless the desktop is covered. It is a binding, not a motion started and
  ended by the launcher: swipes, nudges and a settle all return to it, so none of them can lose it.
- The overview's cards draw the wallpaper with their own pose: they step back with its zoom and
  hold that pose while a picked card grows (qml/overview/CONTEXT.md). This layer rests (jumps
  plain, hidden) the moment the overview shows, so nothing still moving under it surfaces later.
  As the overview finishes it sends its last card pose on `DepthHandoff`, before `Shell.shown`
  drops it; this layer jumps to that pose (unseen, the card covers it) and settles once the
  overview is gone. A settle tied to the card's zoom alone was lost under the zoom itself.
- While the session lock is held the lock owns the pose: a hand-off then is ignored and the
  overview going away settles nothing, so unlock still settles from the lock's step back.
- `covered()` reads `SessionLock.held` and is called, not bound: a switch can land in the same
  stage change that takes `lock` out of `Shell.shown`, in no set order.
- The cover rule lives here, not in `Parallax`: which surfaces cover the desktop and which
  outputs move when it goes are this layer's routing, like its other triggers; `Parallax`
  knows only motions. The overview and the lock know nothing of it.
- Workspace switches (`hypr.monitors`) and `hypr.swipe` are followed only while a depth map is
  in use, so a flat or missing map costs nothing. (`hypr.monitors` itself is always held: the
  shell reads the focused output from it, and `OutputPixels` the decode size.)
