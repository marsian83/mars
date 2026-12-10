# dock

The dock of a floating desk: core's `dock` topic (apps, their windows on this desk, `shown`) and
its `dock.*` commands (`core/daemon/src/modules/dock`). The UI decides nothing about which apps
show or what a click does to a window; it only draws and asks.

- One layer surface on the focused output, made only while `shown` (`Dock`'s Instantiator), so a
  tiling or scrolling desk costs nothing but the topic. Its exclusive zone is the slab and the
  edge gap; the surface is taller (`Tokens.dockRoomAbove`) so the window popup and the right-click
  menu fit above the slab, and its input region is only the slab and the popup. While the menu is
  open the whole surface takes presses, so a press beside the menu closes it; a press above the
  surface reaches the window there and the menu stays.
- Icons arriving and leaving open and close their room with `Reveal`; a leaving app keeps its
  last data until its room is gone. Each slot carries its own gap (half on each side), so a slot
  at no width adds no gap and the row never jumps.
- The popup waits `dockPopupWaitMs` on the first hover, then follows the pointer between icons
  at once, and goes `dockPopupLeaveMs` after the pointer leaves both icon and popup. A click or a
  right-click quiets it until the pointer leaves that icon.
- Pictures are `LiveCapture` on each window's `stable_id`, started with the popup and stopped
  once it has faded (no screen capture: `start("")`). Until a window's first frame, and for a
  window that can't be captured, its tile shows the app's icon. A picture takes the window's
  `w`/`h` for its shape when core sends them.
- A launch bounce plays when a click asks for an app with no window here.
- Dev: `open dock-sample [few]` / `close dock-sample` at the dev front door show stand-in apps
  (`qml/dev/DockStandIn.qml`), since the rig has no Hyprland and core's topic never shows there.
