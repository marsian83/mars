# qml/design: motion, memory, gestures

Part of the design system notes; the index is CONTEXT.md.

## Memory (PanelSlot)

Main.qml puts every panel in a `PanelSlot { name; [warm]; [keepsWindow]; Panel {} }`; the slot is
what `main.panels[name]` holds.

- Cold panels (sound, calendar, bluetooth, power): items are made on the first open
  (1-7 ms) and let go once the panel has been closed for `Tokens.releaseMs` (60 s). What only a
  panel's items knew (a page, a field's text) starts fresh. A cold open costs 3-15 ms more
  than a warm one and each release saves 1-9 MB. 60 s keeps a burst of use warm; longer saves
  nothing worth having, shorter only churns.
- Warm panels (`warm: true`: osd, notifications, launcher) are made `Tokens.warmAfterMs` (1.5 s)
  after start and kept for life: the first two must hear core's events, the launcher is typed
  into right after its key. Emoji is warm too (its grid is built once).
- Kept windows (`keepsWindow: true`: launcher, osd, emoji): the window (GL context, render thread, scene
  graph) stays while closed, the surface goes. Window creation is most of an open's time: ~5 ms to
  mapped instead of ~25, for ~9.5 MB. The notification center keeps its items but not its window.
  Keeping every cold panel's window too would open each ~20 ms sooner for ~4.7 MB each; not chosen.
- After items are let go the JS heap is collected and malloc_trim gives it back. Making the warm
  panels is followed by one trim too: without it the startup heap (~20 MB) waited for the first
  window to close.
  `MARS_UI_ALL_COLD=1` and `MARS_UI_RELEASE_MS` test the policy.

## Elastic and gestures

Resistance is d * (1 - 1 / (x * 0.55 / d + 1)). A fling into an end bounces, capped at 6% of the
height; a wheel just stops. On a critically damped spring a kick of speed v peaks at v / (w e),
so Nudge, Elastic and Reorder size a kick with `Spring.speedPeakingAt(px)`, v = px * w * e
(w = sqrt(k)).

A Nudge scales its content, and a pointer handler inside it would shrink with it: a press near the
edge then ends outside the shrunken bounds and `ReleaseWithinBounds` drops the click. So a Nudge's
own tap and hover handlers set `parent: <nudge>.hits`, an unscaled item its full width and
`hitHeight` tall (RoundControl: the disc, not the caption). Handlers of a part inside it (the
wallpaper tile's heart) stay where they are. Swipe flies off to 1.05 of its width.

Touchpad scrolling is Elastic's, not Flickable's (Qt's moves the list 1:1 and stops dead when the
fingers lift; Wayland sends no momentum). `Coast` (src/design):
content moves 2.5 px per finger pixel (MAGIC_SCROLL_FACTOR), the fling speed is the travel of the
last 150 ms over its span (the lift counts as a zero step), the list then slows as e^(-2t) (0.998 per ms, a longer coast than GTK's e^(-4t)) and stops under 0.1 px/s, and a
fling caught by the next scroll adds to the next one (velocity accumulation, 0.33 / 1.0 /
6). A coast running into an end kicks the rubber band with its speed. The pull past an end stays
1:1 with the fingers. The ends include the Flickable's `topMargin` and
`bottomMargin` (Glide's too). A mouse wheel (no scroll phase) is still Flickable's.
- Elastic takes every phased event, ScrollBegin too (it catches a coast and stops a wheel's
  flick): a Flickable that saw a ScrollBegin but never its ScrollEnd stays in its scrolling phase
  and treats later wheel notches as a held drag. A stroke whose ScrollEnd never reaches Elastic
  (it went to whatever was under the pointer then) ends after `letGoMs` of silence.
- Elastic calls the Flickable's `movementStarted`/`movementEnded` itself, so a panel's
  `onMovementStarted` hears touchpad scrolls (which never move the Flickable on their own).
- When a stroke ends, Qt rounds contentY to a whole pixel, so a coast stops only for an outside
  move of a pixel or more.
- With Reduce motion on a coast slows four times as fast (e^(-8t)) and stops at an end without a
  bounce.
- Every later touchpad event is Elastic's, a zero one too: QtWayland rounds a slow stroke's delta
  to a pixelDelta of 0 but keeps its angleDelta, and Flickable reads that as a mouse wheel and
  starts a flick of its own, which moved the list under the fingers and cut the coast dead.
- Qt has no touchpad hold gesture: fingers resting on the pad don't stop a coast. Qt's
  Wayland plugin reports every pointer event as the `touchpad` device (it registers no mouse), so
  `acceptedDevices: PointerDevice.Mouse` alone never matches.

A list that loads more sets `reach` (px) and listens to `startReached` / `endReached`: they fire
while the list, or the place its coast will come to rest, is within `reach` of that end, so the
page is asked when a fling starts. A move the list must make itself (rows went in above what is
in view) goes through `moveKeepingSpeed(move)`, which carries a running coast along; any other
outside move stops it.

## Wheels

A `WheelHandler` is `blocking` by default: it accepts the point before `onWheel` runs, so
`event.accepted = false` passes nothing on. With Qt's default vertical `orientation`, an idle one
refuses every event with no vertical delta, which is what a sideways touchpad stroke sends. So a
WheelHandler only goes where it takes every event it is offered, with both orientations when
sideways strokes count (Pager, the viewer's strip). Something that takes some events and passes
the rest (Swipe: sideways strokes, Elastic: anything with a scroll phase) is a `MouseArea` with no
buttons, whose `wheel.accepted = false` does pass the event on and which takes no presses or
hovers. Qt hands each wheel event to the items under the pointer from the top down, children
before their parents, with no grab for the stroke, so a row's Swipe decides before the list it is
in: Swipe's area sits under its content. Qt 6.12 hands an item the event before its own children
with a negative z (eventTargetsAppend), so Elastic's area lives inside the contentItem at z -1,
spanning the view: rows first, then Elastic, then the Flickable gets what it passes (a mouse
wheel). As a child of the Flickable itself it came after it, and the Flickable took the strokes
1:1 with no coast. Swipe passes a stroke until its first 6 px pick an axis, and
lets it go at the next ScrollBegin if its ScrollEnd went elsewhere (the list moved another card
under the pointer).

## Pages under the fingers (Pager) and a zoomed picture (Zoomable)

`Pager`: two fingers sideways on a touchpad or a drag (8 px claim)
move pages 1:1, stretched past an end; let go past a quarter of the way or flicked at 400 px/s
(speed over the last 100 ms, none if held still 60 ms) it goes over on `PAGE`, else back. Once the
incoming page is 0.55 in, `stepped(by)` fires mid-move and the offset shifts a page, so the name,
count and caption change with the picture, not after it lands; `turn(by)` slides up to two ahead.
A stroke is decided once it has moved 8 px in all (the first event of a sideways swipe often leans
vertical, and deciding on it lost the whole swipe): sideways (and `fingersTurn`) pages, anything
else goes on as `scrolled` to the page, with the held pixels, where `Zoomable` zooms on a vertical
stroke (1.25 per 20 px) or pans once zoomed (from the first event on: without `fingersTurn` there
is nothing to decide). The end of a stroke passed on that way comes as `lifted()`, so a page that
scrolls through Elastic (a PDF) coasts from the lift: a lift seen only after `letGoMs` of silence
would measure no speed.
The Pager owns the only wheel there, on an item above the pages; it takes every event (see
"Wheels"). Its three pages (`PagerPage`, made from the stage's `page`) are kept by `keyOf` their
entry, so a step moves the neighbour's page, picture already drawn, into the middle and only the
far neighbour loads. Pages whose files change under them instead make the picture just swiped in
decode again, blank until it has. The shown one is named by `currentKey`, never by an index: an
index and a list change one after the other, and between the two the wrong page is current.
A mouse wheel has no scroll phase: tilted sideways it turns, rolled it zooms at the
pointer. Zoom keeps the point under the pointer (or pinch centre) still; a zoomed picture never
shows past its edges (`fitted` is its size at zoom 1). Side pages are disabled. With no Pager
above it (Quick Look), `Zoomable.ownsWheel` reads the wheel itself, zooming only with Ctrl (a
plain scroll pans a zoomed picture and otherwise passes on).


## A page opened out of an item (Expand)

`Expand` fills the content area (the sidebar is outside it and never moves) and opens an
`ExpandPage` out of a source item on one Spring `at` (0 the source, 1 open): FIT out, LEAVE
back, FADE as a crossfade with Reduce motion on. Every look is a function of `at`, so `open()`
or `stepBack()` mid-move turns it with its speed. The caller calls `prepare(item, parts, corner)`
on press (the page is made then, laid out at full size, hidden) and `open()` on release; the
motion starts on the frame after, so rects are measured once layouts are polished. A press that
never opens is dropped by `stepBack()`, which is also what Escape and the page's Back call.
With no source item (the page was asked for from outside the window, or its row has gone since) it
crossfades, as with Reduce motion on (`fades`).
- The page is one layer the size of the area, drawn through `expand.frag`: only the box,
  corner, the page's shift (from the source's y and `sideShare` of its x) and the ghost's size
  and opacity change per frame, all of them uniforms, so the layer is drawn once per move and
  nothing is reallocated while it grows. A clip-path, a resized layer or a moving item inside
  the layer would redraw the whole page every frame.
- Matched parts fly on their own: the source's `parts` and the page's `ExpandPage.parts` are
  lists in the same order (the Store's: icon, name, summary, button), and each pair whose two
  items both show is one `PartFlight` above the page. `measure()` (open, close, a hold)
  decides which pairs fly; while one flies, every change of `at` re-maps both items (`follow()`:
  rect and size), because the page's layout keeps moving after the start (the Store's data
  arrives late and widens or shifts the header). The pictures are live and `hideSource` while
  it flies, so the page's copy and the source's are hidden, the ghost is grabbed without them,
  and the landing is the real item where it is now. The two pictures
  ride one point, lerped on `at` from the source item to the page item, and one scale, lerped
  from the source's size to the page's: a text's font size as drawn, anything else its
  height. A text is pinned at its top left (its first glyph, so a summary wrapping onto a
  second line in the page still lines up), anything else at its centre (a button's label).
  The source's picture is on top and fades out with the ghost; the page's is under it, in by
  `toArrivesAt`, so the source item is exactly what lands at 0 and the page item at 1. A
  pair where either side is hidden or empty doesn't fly: its source item stays in the
  ghost, its page item in the page.
- A page part's companion (the caption under the Store's button) doesn't fly and would be
  crossed by the flying part: the page holds it back until it has landed (`AppPage.rested`
  into `AppHeader.landed`) and fades it in on `FADE`; with Reduce motion on it just shows.
- The ghost is the source grabbed once (`live: false`) without its flying parts, a second
  texture of the same shader, scaled uniformly to the box's width, so the mask rounds it too;
  gone by `ghostGoneAt`. The view behind fades out by `behindGoneAt`; no blur, no scrim.
  Overshoot is clipped by the area.
- The mask's corners are the superellipse `RoundedBox` draws, since what a page grows out of is
  one (a card's ground, a row's tint), and `corner` is the source's drawn corner (its
  `Concentric.largest` when it nests). A mask of another curve than the source's (it was
  circular while sources were `Rectangle`s) leaves a sliver at the corner where the page's header
  band shows until the landing puts the real card back, and the corner jumps.
- Two exits. `stepBack()` (Back, Escape, the fingers) flies the page home into its source, for
  a view behind that is still the one it opened from. `leave()` is for a view behind that
  changed (another place, a search typed): the new view shows at once and the page fades out
  over it on `FADE` where it is, mid-flight too, letting presses through to the new view; a
  press there starts the next page at once. Flying into a card that is no longer there would
  pretend to land somewhere.
- Back by fingers is `SidewaysStroke` (scroll/): decided on its first moving event, sideways
  only, and not over a Flickable inside that scrolls sideways (a screenshot strip keeps its own
  strokes); it sits above the page and passes every other stroke on. While held `at` is
  1 - pulled / (`pullShare` x width); let go past `closeShare` or flung over `flick` px/s it
  closes, else glides back, the finger's speed handed over either way. The page follows the
  fingers once per frame, where they were `shownBehindMs` (8 ms) before it, interpolated
  between the last two events: touchpad events don't arrive on the refresh, so writing each
  one as it came gave frames with two steps and frames with none. Disabling the stroke drops
  it with no let-go. The page jumps to its top when a close or a hold starts, so the parts fly
  to where the header is.
- A source destroyed while the page is open (a list delegate let go) leaves its last rects: the
  page and its parts close to where they were, with no ghost and no source pictures.

## A cover that travels or fades (CoverPose)

The overview's zoom, the lock's veil and the Lens card are each drawn from one progress. `CoverPose`
turns it into where things are drawn (`at`) and how much of it shows (`opacity`). With Reduce motion
off that is the progress itself and 1; with it on the cover is always at its end place and the
progress, fingers included, is its opacity.
- Only at exactly 1 does it cover: what is behind may stop being drawn there and not before.
- While it `fading` the cover is one layer, so what overlaps in it doesn't show through. The layer is
  the cover's own size, made on the first frame between 0 and 1 and freed at either end.

## Fades and marks

- `FlashWash` (Accessibility's flash for a notification, drawn by `ScreenFlash`) is one wash up to
  `screenFlashAlpha`, with a darker edge so White shows on a white screen too, and away in half a second,
  never a pulse, the same with Reduce motion on. `FlashScreens` makes its windows for it and its own timer
  takes them away, whatever became of the fade. Nothing draws over a lock surface, so the lock has its own.
- The camera's shutter flash (`viewfinderFlashAlpha`) is softer with Reduce motion on.
- `Fade` is opacity on a `FADE` spring (~150 ms to 98 %, no overshoot), not a fixed ease: it
  sits beside spring cards (the picker's browser under its `FIT` card), keeps its speed when
  reversed, and starts at its `current` state. Dims of the same thing (DeviceHead's out of
  reach, WallpaperTile's arrival) use the same feel.
  `resizesCard` marks one whose card changes size with it: Reduce motion gives the card its new size at
  once, so such a `Fade` cuts, or the old content would show outside the card while it fades.
- `RoundCheck.springs` false sets the mark at once. The file browser binds it to `tapping`, so
  only a tap pops a check; a key-driven range is selection moving (DESIGN-RULES: keyboard moves
  instantly).

## Shake and Settle

- `Shake.kick` is the wobble's start speed: a card uses `shakeKick`, a line of text `shakeKickText`
  (the card's kick throws a one-line input too far). With Reduce motion on
  nothing shakes: a red edge comes and goes on what was refused (`around`, with its `corner`). The lock names none: its line says it.
- `Settle` is a result landing in place: `play()` drops it `drop` px and dims it, then it rises on
  `GLIDE` and fades in on `FADE`; `rises: false` is a fade in from nothing (a Keypad's new keys).

## Parallax

A picture's depth is posed by a `DepthPose`: `offset` sideways (in picture widths; the shader
zooms 1 + 2.2 x |offset| per axis) and `back`, how far it has stepped back (0 the plain picture,
1 all the way, -1 as far the other way), which the shader gets as `push = back x stepBackGrowth`
(0.06), back clamped to -1..1 (the overview's zoom stretches past 1 under a pinch, and a push much
larger runs out of the shader's 32 layers and tears): above 0 near things spread out from the
centre, as if the picture came toward you; below 0 they draw in, as if it fell away. A negative
push reads past the picture's edges, where the shader mirrors it. `moves` is the one gate (a map whose verdict is `ready`,
`Tokens.depthMapUrl`, and Reduce motion off). At rest offset and back are exactly 0 (`plain`),
or `Parallax.restDepth`, and nothing redraws.
- Each picture decodes its own map (`depthMapSource`, set with its source). A picture swaps its
  map, and switches the depth effect on or off, only while its pose is `plain` (or the picture
  isn't drawn), where map or no map draw the same: a map that lands mid-motion (a cold cache,
  a new wallpaper under the open overview) waits for the next plain moment instead of popping
  the push in, a crossfade's outgoing picture keeps its map, and a map worked out for the
  picture already shown never flattens it mid-motion.

`Parallax` is the desktop wallpaper's pose, one per output: two springs, `across` in units of the
full reach (1.5 % of the picture's width) and `forward` (back). Content moves against the travel
(a later workspace slides the near things left, as the windows go).

`restDepth` is the `back` every motion returns to: 0, or -0.5 while the launcher is up. Changing it
eases `forward` there on `SLIDE` without becoming the owning motion, since a nudge only steers
`across` and a swipe shares `forward`'s rest: the two run at once. Under a step back or a settle it only
changes where the settle ends.

One motion owns it at a time, by rank: fingers or a step back, then the settle, then a nudge.
- Step back: `stepBack()` jumps it all the way back, hidden under what covers the desktop.
  Settle: `settle()` brings it forward to `restDepth` in one glide, the way left being
  (1 - t)^3 (1 + 3t) over 1.2 s, which starts and ends with no speed.
- Nudge: out against the travel and back, (t / p)^2 ((1 - t) / (1 - p))^4 with its peak at
  p = 1/3, 0.6 of the reach, 1 s; also no speed at either end (a speed kick started it with a
  jolt), and a new nudge starts its path again. A nudge landing while a swipe, a step back or a settle owns it is part of that motion,
  so it never kicks a second time.
- The paths steer the springs' targets (`TRACK`); a swipe retargets them (`TRACK`, against the
  page's `shift`) and, let go, goes back to 0 (`forward` to `restDepth`) on `SLIDE` (mars-swipe's spring) from the
  speed it had. The owner is cleared only when both springs have settled, so a swipe's own
  workspace change, which comes a few ms after `end`, is still its. They settle within half a
  pixel (`Spring.precision` in their own units), not the default 1e-3, whose tail redrew the
  wallpaper for most of a second more.
- What starts each motion is the wallpaper layer's to decide (qml/wallpaper/CONTEXT.md).

The overview's cards draw the wallpaper themselves, each with a pose whose back follows the
camera's zoom, so the desktop steps back as it zooms out and comes forward only as a card is zoomed
into, plain at exactly the frame the overview hands the screen back (qml/overview/CONTEXT.md).
