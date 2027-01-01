# dock

The dock of a floating desk: core's `dock` topic (apps, their windows on this desk, `shown`) and
its `dock.*` commands (`core/daemon/src/modules/dock`). The UI decides nothing about which apps
show or what a click does to a window; it only draws and asks.

- The slab is one layer surface on the focused output, made when a desk floats (`Dock`'s
  Instantiator) and let go once no desk floats and its slab has slid away (a tuck or a hide on a
  floating desk keeps it), mapped only while `wanted` or its slab is still on the way out, so a tiling or scrolling desk draws nothing. Hiding drops the exclusive zone at once and
  slides the slab down on its own spring (`drop`), then unmaps; showing maps and slides it up.
  Hyprland doesn't animate the layer (`no_anim`): its slide blurs behind the whole surface, the
  shadow's room too, which showed as a wide pane while the dock left. It is only as tall as the slab, the edge gap and the shadow's room above it
  (exclusive zone: slab and edge), and its input region is the slab. It spans the output's width
  (transparent outside the slab): anchored to the bottom only, a width that follows the slab
  would be a size round trip with the compositor on every frame of an icon's `Reveal`, and the
  compositor centres the new size before the client draws it, so the old picture shows shifted
  for a frame. The width costs nothing that matters: frames are drawn only while the slab moves,
  the blur region is the slab's, and presses outside it pass through.
- `covered` hides the slab but not its surface while the window switcher draws the dock in its place
  (qml/switcher/CONTEXT.md): the exclusive zone stays, so no window moves.
- The window popup and the right-click menu are `Popover`s of their own, mapped only while open,
  so the popup's live pictures never redraw or re-blur the slab. The popup (`dock-popup`) is
  `floating` with no keyboard, full width and `dockRoomAbove` above the dock, reaching down over
  the slab so its card's shadow falls on it; only its card takes the pointer. Both full-width
  surfaces share x, so an icon's centre in the slab is the popup's aim. The menu is `MenuLayer`
  (`dock-menu`): like every other menu it takes the keys and a press anywhere outside it only
  closes it.
- `dock.slots {rects: {app id: [x, y, w, h]}}` tells core where each icon is, in global logical
  px (the output's place from `hypr.monitors`, the surface sitting at the output's bottom). It
  is sent once the slab is at rest (every slot's `Reveal` settled, a reorder, a new size or
  output) and only when the map changed, and again each time the dock shows.
- Core sends the whole `apps` list on every change (a title, a focus, a resize), so nothing is
  built from it directly: slots and pictures are `ListModel` rows kept by app id and window
  address and edited in place, and marks are a count with each mark reading its window. Only an
  app arriving or leaving moves anything.
- Icons arriving and leaving open and close their room with `Reveal`; a leaving app keeps its
  last data until its room is gone. Each slot carries its own gap (half on each side), so a slot
  at no width adds no gap and the row never jumps.
- The popup waits `dockPopupWaitMs` on the first hover, then follows the pointer between icons
  at once, and goes `dockPopupLeaveMs` after the pointer leaves both icon and popup. A click or a
  right-click quiets it until the pointer leaves that icon. Moving between icons, the popup glides
  to the new icon and its card springs to the new size instead of jumping. An app with no window
  shows its name in that same card rather than in a `Tip`, which closes and opens again at each
  widget; as a name the card takes no pointer and no pictures are captured.
- Pictures are `LiveCapture` on each window's `stable_id`, started with the popup and stopped
  once it has faded (no screen capture: `start("")`); a window shown later is added to the same
  capture, never restarting it, and a window the popup no longer shows (closed, or another app's
  popup now) is dropped from it (`unwatch`), so moving along the row never piles up captures. A minimized window is hidden and may never be drawn into a
  capture, so it is never asked for: its tile keeps the last frame it showed this time, or
  the icon. Until a window's first frame, and for a window that can't be captured, its tile
  shows the app's icon. A picture takes the window's
  `w`/`h` for its shape when core sends them.
- Pointing at an icon grows it from its base, and the others dim and slide a little toward it, less
  the further off they are (`Tokens.dockPullPx`); window marks stay put. A faint light on the slab's
  edge (`DockEdgeLight`) glides to the pointed icon: one small quad, so it costs nothing beyond the
  frames the icons already draw, and it isn't drawn at all once it has faded. A click ends it all
  until the pointer leaves that icon. An app whose popup is up
  stays the pointed one while the pointer is in the popup. It is all drawn inside `DockIcon`, whose
  own rect never moves, so hit areas, `dock.slots` and the menu's place hold still.
- An app whose window opened behind the one in use (core's `waiting`) flashes once
  (`DockIcon.flash`) and then looks like any open app: whoever opened it only needs to hear that
  it is there, so nothing stays lit. `Dock` keeps which windows it has flashed for (`flashedFor`, by
  `stable_id`: an address is used again), because the slab goes away with the last floating
  workspace: a list sent again, a click elsewhere or a trip to another workspace flashes nothing.
  A window is only counted while the slab is `inView` (up, not covered, no drag), so what opened
  while the dock was hidden flashes once it is back. A second window of an app still flashing adds
  nothing.
- A tile's minimize and close buttons show on hover; minimize only for a window not minimized.
- A launch bounce plays when a click asks for an app with no window here.
- Dev: `open dock-sample [few]`, `open dock-sample behind APP` (a window of APP opens behind) and
  `close dock-sample` at the dev front door show stand-in apps
  (`qml/dev/DockStandIn.qml`), since the rig has no Hyprland and core's topic never shows there.

## Dragging icons

`DockDrag` holds one drag at a time; `DockSlab` measures and moves, `DockSlot` carries the
handler, `DockLift` draws the lifted icon (`DockCopy`) and `DockLiftElsewhere` draws it on the other screens.

- A slot's `DragHandler` starts after the system's drag distance, so a tap, a right-click and the
  popup work as before. A drag hushes the popup, suspends the pointed icon's swell, dim and pull
  (`pointedApp` is empty while `DockDrag.active`) and keeps the popup closed. A drag that ends in
  an ungrab (`CancelGrabExclusive`) lands home like a drop that changed nothing.
- The lifted icon is a copy on a surface of its own (`dock-lift`, the whole screen, no input), mapped
  only while a drag from the row is on: the dock's own surface is only as tall as the slab, and
  making it taller for a drag would be a size round trip with the compositor at the first frame of
  every drag. The slot's own icon stays in place until the copy's first frame (`copyDrawn`), then
  hides. The pointer grab of the press keeps the handler fed outside the dock surface, also on another
  screen. The copy's place is the icon's place in the dock's surface at the press plus the pointer's travel since
  (the grab offset is kept), written with `jump()`: not its place in the slab, which shifts under
  the pointer when the row grows or shrinks mid-drag. On let-go two springs (`ARRIVE`) carry it
  to `landingAt`, which follows the slot while the row still lays out, and the copy drops the
  pointed size so the hand-back doesn't jump. The drag ends when copy and springs rest.
- The copy draws `DockDrag.app`, the dragged app as core last listed it.
- Only kept apps (`pinned`) have an order. `gap` is the index among the other live icons where
  the dragged one would sit, from where the copy's centre passes the others' resting centres. A
  kept icon's gap stops after the last kept one; a running un-kept icon gets a gap before a kept
  one or right after the last, which keeps it there, and anywhere else its gap is its own place,
  so the row stays still. `home` is the gap that changes nothing, so the first running icon after
  the kept ones is kept only by dropping it further left or from its menu.
- Others make room by sliding (`DockSlot.shift` on `GLIDE`, a `Translate`), never by relayout:
  the carried icon's room stays where it was and each icon after it closes up by `room`, each one
  at or after the gap opens `room`.
- Let-go in the row: a changed gap reorders the model at once (`droppedOrder` is the shown order until
  core's answer to the last `dock.pin {app, index}` arrives, then core's list rules again, which
  is also the way back when core refuses; an earlier drop's answer leaves the newer order be) and
  the copy lands on the new place. `sync` keeps every icon drawn where it was across a reorder
  (`keepPlaces`), so a move, ours or core's, glides. The index is among the kept icons shown, which
  core maps to the settings list.
- `dock.slots` is not sent while `DockDrag.active` (`iconsAtRest` is null) and goes out once
  everything rests (`resting` includes the slide spring).
- An app leaving the list mid-drag ends the drag; so do the dock hiding, changing screens or its window
  changing. A list republished mid-drag re-measures (`followList`), and the gap is found again from
  where the pointer is as the row lays out (`followRow`). Once the icon has been out of the dock, lists
  wait until it is let go (below).

## Pulling an icon out

- Past `dockPullOut` from the slab the drag is `placing`: the gap goes home, the copy says "Open here"
  and core is told to aim (`dock.aim`). It ends within `dockPullBack`, so the edge of the two doesn't
  flicker. A pull-out never takes the app off the dock; that is only in the right-click menu.
- The outline, the halves and what is under the pointer are mars-float's
  (`src/hypr/plugins/mars-float/CONTEXT.md`, "Aiming a dock icon"): the shell only says when.
- Let-go asks `dock.open_where_let_go`. The copy stays where it is until core answers: opened, it fades
  as the app's launch card grows out of it (`from` is the copy's box); not opened, it flies home.
- Escape reaches the plugin, not the dock, which takes no keyboard: `dock.events`' `dock.drag_called_off`
  sends the copy home with the button still down.
- Core answers as soon as the place is taken, before the app has started: an app on the bus can take
  seconds to answer, and the copy would lie over its card that long.
- Moving the pointer to another screen makes that one the focused output, and its workspace may not
  float, both of which would take the dock away mid-drag. So the dock's output (`DockSurface`) and
  its state (`Dock`) hold still from the first time the icon leaves the dock (`leftDock`). An icon brought
  back and dropped in the row lets go of both at once, or the row would show core's old order first.
- The copy is drawn once per screen, each surface at the same global place, so it can lie across two.
  The surfaces on the other screens exist only from the first time an icon leaves the dock to the drag's end.
  Their model is text, so a list of screens sent again with the same names doesn't rebuild them: a surface
  closing mid-drag can cost the drag its button (mars-float's CONTEXT.md).
- "Open here" shows only on the screen the icon's middle is on.
