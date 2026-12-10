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
- A tile's minimize and close buttons show on hover; minimize only for a window not minimized.
- A launch bounce plays when a click asks for an app with no window here.
- Dev: `open dock-sample [few]` / `close dock-sample` at the dev front door show stand-in apps
  (`qml/dev/DockStandIn.qml`), since the rig has no Hyprland and core's topic never shows there.
