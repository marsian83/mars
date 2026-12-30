# qml/bar

`Bar` is the layer surface; `BarFace` is everything drawn in it, so the Settings preview shows
the same bar. Bar keeps what belongs to a live output: the lock state, three-finger swipes and
registering panel anchors.

## Items, groups and places

- `BarItems` defines every item once, under its id (a `DelegateChoice` per id): notifications
  (the logo), calendar, media, workspaces, privacy, recording, inbox, fileops, devices, vpn, wifi,
  sound, bluetooth, cpu, power. An item owns its topics, so an id left out of the layout costs
  nothing: no object, no subscription. `of(id)` hands out one item's component, for a place that
  is not a view (Settings > Bar's pieces), and nothing for an extension's id (Settings draws its
  stand-in). Any other id is an extension's (`ext.ID`): the last choice, `ExtensionBarItem`,
  loads the QML file the `ext` topic names for that `surface` (its `bar.file`), and draws nothing
  for an id it doesn't know, or for an extension that is off (the row's `on`; DesktopParts makes
  no panel or card of one either). Settings > Bar then draws its stand-in, as for any item not
  showing, so its place is kept for when it's on again.
- The layout is core's: the `bar` topic's `places` (`left`, `middle`, `right`, each a list of
  groups, each group a list of ids), made from its `workspaces` and `logo` picks and its `items`
  (the start and end item runs). The UI keeps none of its own, so until the topic arrives the bar
  is empty.
- `BarPlaces` is the bar as it is drawn, whatever its pieces are: the faces and a `BarLayout`
  (C++, `src/design`) holding one piece per id, both on one band `barHeight` tall. `BarFace` gives it `BarItems`;
  Settings > Bar gives it a chip around each item. Both are therefore laid out by one rule.
- Pieces are flat and keyed: one `KeyOrder` of every id, one Repeater, each piece a direct child
  of the layout, which is told which id it is (`adopt`). Groups and places are only where a piece
  is put, not items of their own, so an item that changes group or place is the same object: its
  subscriptions, its reveal and its panel anchor carry on, and it can glide there. `Topic.data` is
  a new map on every publish, so the layout compares the places it is given and does nothing for
  an equal one.
- The rule (`BarLayout`): left starts at `side`, right ends there, middle centres its content (its
  groups less their islands' end room) and is pushed aside by the other two, a `spacing` from
  them. Groups in one place keep `spacing` between them, drawn or not, so two undrawn groups read
  as one row. In a group the gap between two neighbours is `spacing` but never more than the
  narrower of the two, so an item sliding open from nothing (a `Reveal`) brings its gap in with it
  and takes it out again; a plain row adds the whole gap in the frame an item gets its first pixel,
  which shows as a pill's end popping. A hidden or empty item takes no room, and a group or place
  with none showing is not there. An item asks for more room before it with
  `BarLayout.extraBefore` (the battery; an extension's item through its `roomBefore`): it closes the same way and is left out when the
  item is first in its group, so no item keeps a margin outside itself.
- Text size grows the bar at every step: everything in it (height, islands, fills, text, glyphs,
  logo, cup, rings) follows the saved size, never the preview, so the exclusive zone
  changes once, on release, and the text never outgrows the bar mid-drag. Shell's `panelAt`
  takes the bar's height from the bar window, so a click anywhere on a taller icon counts. When the three places don't fit the width (a 1280 px
  screen at Largest with many items), middle keeps its `spacing` after left and runs into the
  right place (they overlap); nothing is hidden or elided. Check at 1280 and 1366 px wide, at
  Larger and Largest.
- A piece that stops showing while it glides is put at rest, so it does not come back mid-flight.
- When the places change, every piece that was showing glides from where it is to its new slot
  (`feel`, no overshoot: a long flight would leave the bar). A size change (an item opening, the
  bar's width) moves pieces at once: a glide there would trail the thing that pushes it. The
  layout moves its own children's `x`, which no positioner re-lays (it watches sizes only).
- An item slides open out from under its neighbour on the side its place is pinned to. The layout
  lists the ids in the right place (`BarLayout.ends`); whoever makes a `BarItems` hands it that
  list, and an item asks `BarItems.atEnd(id)` for its `slideRight`. It is not an attached value
  of the piece: in Settings the item sits inside a chip, which is the piece.
- A group's island takes the fills at its ends: a piece's fill is its whole width at
  `fillHeight` unless it states one (`BarLayout.fill`: the workspaces, whose highlight is not a
  module's height and starts in from an end slot).
- A panel anchor is the item that says so (`BarItems.anchorPlaced`), once, on creation. `BarFace`
  keeps them by panel and hands each to Bar (`Shell.registerIcon`) with the end it is at, again
  whenever `ends` changes, since an item now outlives a move to the other end. The end is where
  the item's panel falls while the item is hidden. Non-panel items (workspaces, recording, cpu)
  register nothing: `Shell.panelAt` would open a panel by that name.
- `BarFace.itemOf(id)` reads the layout's `items` (id to item, told when one is adopted or
  goes). `strip` and the preview's `centreOf` use it.
- `BarStandIns` names every id for people and gives the ones the bar shows only sometimes a dim
  stand-in (`BarStandIn`: a glyph, words, or the name). Settings > Bar draws it in the room of an
  item that is not showing, so that item can still be moved. An extension's id is named by its
  manifest's name (the `ext` topic); any other id missing from it is named by its id.

## Look and behaviour

- The look is the `bar` topic's `shape` (full, floating, islands) and `solid` (full and solid
  while core has no such topic). Every shape is drawn from one list of faces, `BarLayout.faces`
  (`BarFaces`, `src/design/CONTEXT.md`), each row a `BarGround`. Full is one face over the band,
  square, with no hairline and no rim, since it runs from screen edge to screen edge and has no
  card edge to draw. Floating is one face set in by the windows' outer gap (`hyprGapsOut`) at the
  top, left and right, with the corner a window's border draws (`barCorner`), the hairline and the rim; the band moves
  down by that gap (one `y`, the pieces are not laid out again) and the bar's surface and
  exclusive zone grow by it (`room`). Islands is a face under each group at the box the layout
  gives it: the panels' glass as a pill, with its hairline and rim and no shadow, which the
  bar's surface would cut off. A face is the panels' glass at `glassAlpha`, or at 1 with no
  blur while `solid`, so islands can be solid too. A shape change glides; the first one known
  (the topic arriving, a new screen) is drawn at once. At rest an island takes its new box at
  once while the pieces glide, since a width is not animated. A piece is not
  inside its island's item, so the layout makes each piece a `Concentric` container with the
  island's bounds (`src/design/CONTEXT.md`). A drawn island has one rule for whatever it holds: the room above and below the content's fills (`fillHeight`:
  a module's hover fill, the workspaces' highlight) is the room it keeps at its ends, from
  the first fill's start to the last fill's end, so a fill at an end takes the pill's curve. A row's fills run its
  whole width. The strip reports its own: an end workspace keeps room beside it for its hover
  pill, which the highlight doesn't use, so the strip's fill starts further in while an end
  workspace is the active one. The middle place centres its content, not its pills, so the
  labels stay put when an end of the strip's pill moves. That rule needs a module to have no
  margin of its own outside its fill (the row's spacing is the gap between modules), and a module with text, the
  clock included, keeps one padding inside its fill (`barTextInset`), so whichever item ends up
  at an end sits the same. It is about the room above and below the text's capitals, since a
  fill at a pill's end is curved and text closer to it than that looks pushed against the edge. An island with
  nothing in it isn't drawn. Pills keep `controlGap` between them when the workspaces are pushed
  aside. A solid square face is a plain fill and not the glass face at full strength: the face's
  edge is softened over a logical pixel, which at a fractional scale leaves the surface's last
  row partly see-through. The blur is the compositor's and asked only by the live bar
  (`blurred`): in the Settings preview the face sits inside an app window, where the wallpaper
  under it is a picture the compositor can't blur.
- The bar reads topics' data, not their readiness: while core restarts the last state stays drawn
  (INTERFACE 2.8), and a topic core doesn't publish yet is empty, which hides its part.
- Any mouse button on the clock opens the calendar, and any button on the recording pill stops
  the recording (no hand cursor there).
- The media title's wheel takes every step: down is next, up previous.
- The CPU tooltip is asked of core as the pointer comes (`power.cpu_now`).
- Workspaces in the middle sit centred and are pushed aside if the ends would overlap them.
- Three-finger swipes move the workspace pill only on the swiped monitor's bar (`hypr.swipe`).
- Workspaces: one pill under the active label (`PillEdges`). Its front edge
  leads (`LEAD`) and its back edge trails (`TRAIL`), so it stretches while it goes and gathers
  when it arrives; the active slot widens by `workspaceActiveExtra` and the slot it left narrows (`GLIDE`).
  The label's colour turns exactly where the pill is (`pill.frag`).
- The slots' places are worked out once for the whole strip (`rects`), each time a spring moves, and every
  label reads its own. A label's width is measured when the workspaces are read and when a font changes,
  not in between: measured in every frame, it was most of what a switch cost.
  Measuring again hands `list` a new array, which everything here follows. A counter that a binding only
  mentions (`frame; return layout()`) is not followed: compiled QML leaves out a line that does nothing.
- Positions are kept relative to the strip's centre. The strip is centred in the bar, so a slot
  coming or going re-centres it; the pill stays where it is on screen while it heads for its new
  place.
- A three-finger swipe moves the pill with the fingers on `TRACK`, and the pill keeps an active
  slot's width while it slides between the two slots' centres. A page stretched past its
  neighbour holds the pill on that slot.
  When the fingers lift it goes to the active row of `hypr.bar`, never to where the swipe was
  heading.
- With Reduce motion on the pill stays where it is and a second one fades in on the slot the swipe
  heads for, as the page's progress says (`MarkHandover`). Let go, it finishes on `RIGID`, with the
  windows. The active slot's width changes only once the workspace has.
- The file jobs icon (`FileJobsModule`) exists only while `fileops.summary` counts a job or one is
  asking: a `RingedGlyph` with the overall fraction, orange while a job waits for an answer. Its
  panel is `panels/fileops/FileJobs`, which follows `fileops.jobs` only while in use.
- While Stay Awake is on (`power.awake`), the battery's glyph becomes a still `CoffeeCup` (see
  `src/design/CONTEXT.md`); the tooltip adds when Stay Awake ends.
