# dock

The dock's half in core (INTERFACE 3.1y2). The plugin's side: `src/hypr/plugins/mars-float/README.md`.

- Hyprland lists `j/clients` in the order the windows were made; that order is "oldest first".
- A minimized window is mapped and `hidden` in `j/clients`. The plugin's list and its
  `marsfloat>>minimized` lines say which hidden windows are minimized; any other hidden window
  (a group's back tab) is not shown. The list is oldest first, so "the one minimized last" is
  the last of it, kept current from the lines.
- An `hl.config` at run time (Settings > Windows choosing Floating, through window-choices.lua)
  posts no `configreloaded`, so the option is read again whenever the `windows` topic changes.
- A window comes back from minimized on any focus that names it, so `dock.focus` is
  `hypr.focus_window`.
- Not shown (a tiled workspace), window lines cost nothing: only workspace and monitor lines
  are read, and the apps keep their last value so the dock can fade out with its icons.
- A window whose class no entry claims is listed under its class, with no icon; it can't be
  pinned, since a pin must be something `spawn.app` can start.
