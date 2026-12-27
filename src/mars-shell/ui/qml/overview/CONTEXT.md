# overview

The workspace overview (SUPER+Esc, four fingers up): its numbers are in Tokens (`overview*`). Core gives the model (`hypr.overview`), the
fingers (`hypr.rise`) and the acts (`hypr.focus_window`, `hypr.focus_workspace`,
`hypr.move_window`, `spawn.cmd` for the three-finger-down screenshot); the pictures are
`LiveCapture` (src/overview). `overview` is in `Shell.shown` from its first shown frame until
`finish()`, after the close: the wallpaper treats that span as covering the desktop
(qml/wallpaper/CONTEXT.md).

## Motion

- The zoom is one value, 0 (zoomed into a card: the screen) to 1 (the grid). Every card is
  placed through the camera (`OverviewStage.placed`), not by scaling a parent: a scaled parent
  would draw the zoomed card from a grid-sized texture.
- Timed eases, not springs, on purpose. Opening 260 ms
  ease-out quart, closing 240 ms ease-in-out cubic; let go mid-swipe, the rest of the way at
  that pace (at least 120 ms, ease-out). Fingers are chased at 25/s (`Zoom.follow`), stretched
  past the grid by a quarter, up to 1.12. `Zoom` is in src/motion.
- With Reduce motion on the grid fades in where it stands and the zoom's value is its opacity
  (`CoverPose`), same times and same fingers; grip and offset are 0. mars-pinch then draws no shrinking
  desktop, so the screen stays as it is until this window shows.
- The window shows once the screen capture arrived (or after 300 ms), and the zoom starts at
  its first frame, so the first frame is the screen exactly.
- The current card shows the screenshot until every window of it in view has a live frame
  (a window wholly off the screen never gets one); the bar's strip of the screenshot fades out
  as the zoom goes out (only the screen has a bar).
- A window dragged out of the current card drops the screenshot (`composed`), and so does
  re-reading the model after a move.

## Scrolling strips

A card shows what its screen shows: windows are clipped to it, and a workspace in the scrolling
layout gets a count badge on each side for the columns hidden past that edge (core's `hidden`).
Clicking a badge, a wheel notch over the card, one touchpad scroll (its momentum is ignored)
or Shift+Left/Right (H/L) scroll the real workspace one column (`hypr.scroll_strip`; focus
stays where it was, the overview holding the keyboard); the reply's model replaces the old one and the card's tiled windows slide
from where they were by `shift` on GLIDE. Steps asked while one is on its way are counted (up to
`overviewStripOwedMost`) and sent after it, a click on a window waits for it, and a reply from
an earlier opening is dropped (`session`). Only the focused monitor's current workspace scrolls
(nothing else is reached); other cards show their counts dimmed and a click there picks the
card. Rejected: rows showing the
whole strip, because Hyprland gives no picture of a window wholly off screen.

## The wallpaper steps back with the zoom, then hands over

The cards draw the desktop's own wallpaper picture (`RecolouredPicture` on the `wallpaper` topic's
file, the one the wallpaper layer decoded, qml/design/pictures/CONTEXT.md), each with a
`DepthPose` whose back is the zoom: the desktop steps back as it shrinks into the grid. Closing
(`closing`) freezes that pose (`depthZoom`, `depthShare`): the picked card grows still stepped
back, and `finish` sends the pose of the card filling the screen (`handedBack`) on `DepthHandoff`
for the wallpaper layer to settle from (qml/wallpaper/CONTEXT.md). Coming forward with the zoom
instead was lost under the zoom: a few percent of depth against a card growing threefold.
- The current card's screenshot holds the plain wallpaper, so under it the card stays plain. Once
  it is gone the card's back is the zoom times a share that comes in from 0 on `GLIDE`
  (`activeStepBackShare`): dropping the card onto a pushed picture would jump, and a step back
  spread over what was left of the zoom from where the cover went popped when that was little
  (a cover gone near the grid, or an Escape right after). A pinch from the desktop starts from
  the plugin's plain desktop the same way.
- The cards decode at the output's pixel mode (`OutputPixels`), the desktop layer's size, so
  they take its decoded picture (qml/design/pictures/CONTEXT.md).
- The bar's strip of the screenshot still fades over the pushed card; the strip is the bar's
  blur, where a shift of a few pixels doesn't read.

## Held while the fingers are down

A four-finger swipe goes up, so the screen must not sink under it. In a grid the slot of a
lower row is below the middle of the screen, and the straight way into it sinks. So while an
opening swipe is held, the camera is raised by `pinch::HELD_BACK` of the way the slot's centre
lies below the screen's: the card nearly shrinks in place instead of sinking, and the whole
grid is raised with it, the upper rows partly off the top. A slot above the middle is not
held back (the top row moves as before), and each row further down is held a little lower
than the one above it. Let go, `hold` (PAGE) brings the grid down into place while the zoom
finishes.

- Rejected: raising every lower row's card to the same height (6% of the screen above its
  middle): it drags too far up for the top row, the ceiling should come down with the row.

- Rejected: raising only the current card, the others on the straight camera. Held at the end
  of the swipe it sat on the card above its slot, then fell alone after the grid had settled
  and read as a bounce.

- Only an opening swipe holds. A closing swipe, the key and a click take the straight way:
  nothing is in hand there, and a grid raised before the card grows would go up under
  fingers going down.
- Rejected: one row of cards, or the screen lifted over a strip of small cards (both give up
  the grid's large cards).

## Fingers

`OverviewSwipe`: four fingers up opens following the fingers
(30 mm is the whole zoom), four down while open and still closes the same way. Three fingers
down with it closed is a screenshot past 10 mm (four down does one thing). Three up is Hyprland's (SUPER: full screen). Let go: a flick past 100 mm/s goes its way; otherwise open past 0.35,
close under 0.65.

`hypr.rise` is a stream (latest wins) and sends no separate begin: the first move seen of a swipe
stands for it. An `end` with no move seen before it is the snapshot
a new subscription gets, never a swipe to act on.

## Pointing

The pointer lies wherever it was when the overview opened, so the card under it means nothing
until the pointer is moved on purpose. `Overview.pointed` turns true once it is more than
`Tokens.overviewPointedPx` from where it was first seen after opening (`pointerRest`); fingers
landing for a gesture nudge it by a few pixels, less than that. Until then no card is
highlighted, and a spread goes back into the keyboard's pick or the workspace the overview was
opened from. A click acts where it lands either way.

## Pinch

`OverviewPinch`: four or five fingers pinched in shrink the desktop into the overview, a spread
with it open zooms into the card pointed at (below). The `mars-pinch` Hyprland plugin
(`src/hypr/plugins/mars-pinch`) reads the fingers and draws the start; core's `hypr.pinch`
topic says only when a gesture starts and lifts (`serial`, `kind`, `monitor`, `down`).
Everything else is in the plugin's shared memory, read through `PinchState` (src/overview).

- A new `serial` is a gesture, even one that arrives already lifted; the first value after
  subscribing is a snapshot and is acted on only while down. A pinch opens the overview on the
  topic's monitor; a spread counts only while the overview is interactive.
- Pinch mode (`Overview.pinching`): a `FrameTicker` reads the state once a frame and sets the
  camera (`jump`), the stage's grip and `offset` (the fingers' hold, added to every card by
  `placed`; zero outside pinch mode). Nothing runs per frame outside it. `OverviewPinch` is
  declared among `keyCatcher`'s children in `Overview.qml`, not as a property like `swipes`, so
  its ticker's parents reach an item and it gets the window's clock.
- Hand-off: the plugin stops drawing on the frame the overview's layer is on screen, so
  `reveal()` reads the state before showing, and the first frame already has the plugin's
  zoom. Both sides take `zoomAt`/`gripAt` at their own `CLOCK_MONOTONIC` now, so they agree.
- Endings follow the plugin's settle: opening or open leaves pinch mode at zoom 1 (the PAGE
  `hold` spring takes the grip on from where it is); closing finishes; a spread going in focuses
  the workspace once the plugin says it goes in and finishes at 0 (`closeTo`'s ease is not run);
  a spread let go of short stays open. A pinch let go of short before the overview showed
  finishes without showing. A newer gesture, in the state or as a new `serial` on the topic,
  ends pinch mode by the last phase read before the new one is handled, so a gesture whose end
  never came can't hold the overview.
- The grid, camera and settle maths are `mars_hypr/pinch.hpp`
  (`src/hypr/plugins/shared`), compiled into `CardGrid`, `PinchState` and the `PinchMath` singleton
  (the stage's camera, the label, open and close thresholds, ease lengths and stretch): the
  plugin and the shell must place every card identically, so no overview number or formula the
  plugin also uses is written in QML or `Tokens`. The plugin's card corner (`pinch::CORNER`) is still its own number, while the
  cards here take `Concentric.largest` from the theme.

