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
- `waiting` comes from Hyprland's `urgent>>ADDRESS`: mars-hyprskeleton posts it for a window that
  opened behind the one in use, and Hyprland for any app that asks for attention. Nothing in
  `j/clients` says it, so core keeps the addresses until the window gets the focus or closes, and
  forgets them when it restarts. With `focus_on_activate` the `urgent` line is followed by the
  focus, so an app that may come forward is never left marked.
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
- The file picker (`com.marslinux.picker`) is a dialog, not an app, so it stays out of the row.
  Minimized it is in it: the dock is the way back to it.
- A Proton game's class is `steam_app_<appid>`. The shortcut Steam makes when asked gives it an
  entry (`AppIndex`); without one its name and icon come from Steam's own files, read once per
  game since `appinfo.vdf` lists every app the account knows; an answer without an icon (Steam
  may still be writing it) is forgotten with the window. Such a game can't be pinned.
- A window whose class no entry claims is listed under its class, with no icon; it can't be
  pinned, since a pin must be something `spawn.app` can start.
- Minimize targets go to mars-float whole (`targets(text)` replaces its map), and only when the
  text differs from the last sent: the plugin holds the map between sends, and a reload empties
  it, so a plugin or config reload sends it again. A dev core in observe mode sends none (it
  would aim the live plugin), but still keeps `dock.slots`, since the ui sends them whatever the
  mode.
- A click on an app with no window here is a plain launch when the app has no window anywhere
  (launch gives a card to an app that was closed), and its new-window action
  (`spawn::new_window_action`) when it has windows on another desk, since launch gives a card
  to an open app only when the launch asks for a window. An open app without such an action
  (one window, raised where it is) gets no card. Which app a window on another desk belongs to
  is read as for the row (`entry_for` its class), from one `j/clients` at the click.
- A launch from the dock carries the icon's rect as `spawn.app`'s `from`, so the launch card
  grows out of the icon; it reaches launch through the unit's `app_scope::UnitLaunch`, or
  `ActivationLaunch` for a bus activation.
- `dock.aim` is answered inline, not in a task of its own: an icon dragged out, back and out again sends
  on, off, on, and they must reach the plugin in that order. `dock.open_where_let_go` never sends `aim`
  off: asking `aimed()` ends it.
- `place` is text only the plugins read. Core passes it through, as it does not know a half from a point.
- `dock.minimize`/`dock.activate`'s minimize waits for the plugin's answer and notes the window
  as minimized at once, and a click counts a window in the minimized list as minimized even
  while `j/clients` still shows it: the plugin hides it only when its shrink ends, so a second
  click during the shrink would otherwise minimize it again (a no-op) instead of bringing it back.
- A click on an app whose focused window is its only visible one here minimizes it; with several
  visible it keeps cycling, so a click never hides one window of several.
- `dock.pin`'s `index` counts the kept apps the dock shows, not the settings list: a pinned app
  no installed entry claims is not in the row, so the ui's place is turned into "before this
  app" (`Row::kept_at`) and the app goes in front of it in the list, whatever hidden pins sit
  between.
