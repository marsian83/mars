# dock

The dock's half in core (INTERFACE 3.1y2). The plugin's side: `src/hypr/plugins/mars-float/README.md`.

- Hyprland lists `j/clients` in the order the windows were made; that order is "oldest first".
- A minimized window is mapped and `hidden` in `j/clients`. Only mars-float and groups hide
  windows, and a minimized window is never grouped, so a hidden window outside a group
  (`grouped` empty) is minimized and a hidden one in a group (a back tab) is not shown. This is
  read from the same `j/clients` answer as everything else: the plugin's
  `marsfloat>>minimized` line can arrive after an answer that already shows the window hidden,
  and judging by the line made an unpinned app drop out of the row and come back last.
  The plugin's list (oldest first, kept current from the lines) only says which one was
  minimized last.
- Hyprland posts most events twice (`workspace` and `workspacev2`...); only the v2 line (or the
  only one) is heard. `windowtitlev2` carries the title, so a title change edits the row in
  place without reading Hyprland again; window moves and resizes post nothing.
- Reads are paced: a change after a quiet spell is read at once, the rest of a burst at most
  once per `READS_APART` (20 ms), so a click shows in the next frame and a title storm or a desk
  switch's several lines cost one read. A row equal to the last one published is not sent.
- Each desk keeps its own arrival order, so going to another floating desk and back doesn't
  reorder the apps that aren't pinned.
- An `hl.config` at run time (Settings > Windows choosing Floating, through window-choices.lua)
  posts no `configreloaded`, so the option is read again whenever the `windows` topic changes.
- A window comes back from minimized on any focus that names it, so `dock.focus` is
  `hypr.focus_window`.
- Not shown (a tiled workspace), window lines cost nothing: only workspace and monitor lines
  are read, and the apps keep their last value so the dock can fade out with its icons.
- A window whose class no entry claims is listed under its class, with no icon; it can't be
  pinned, since a pin must be something `spawn.app` can start.
- Minimize targets go to mars-float whole (`targets(text)` replaces its map), and only when the
  text differs from the last sent: the plugin holds the map between sends, and a reload empties
  it, so a plugin or config reload sends it again. A dev core in observe mode sends none (it
  would aim the live plugin), but still keeps `dock.slots`, since the ui sends them whatever the
  mode.
- A dock launch is always a new window (the entry's `new-window` action when it has one): the
  app may be open on another desk, and launch gives a card only to a launch that asks for a
  window. An app without such an action (one window, raised where it is) gets no card.
- A launch from the dock carries the icon's rect as `spawn.app`'s `from`, so the launch card
  grows out of the icon; it reaches launch through the unit's `app_scope::UnitLaunch`, or
  `ActivationLaunch` for a bus activation.
- A click on an app whose focused window is its only visible one here minimizes it; with several
  visible it keeps cycling, so a click never hides one window of several.
