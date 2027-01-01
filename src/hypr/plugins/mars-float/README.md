# mars-float

Floating workspaces. Choose Floating in Settings > Windows and every window floats where it
was tiled; new windows open where their app last sat; an app's minimize button works; holding
Super shows buttons to close, fill or minimize the window under the pointer.
Choose Tiling or Scrolling again and the windows it floated tile again.

How it behaves:
- **Into Floating.** Every tiled window on the workspace floats exactly where it was tiled,
  kept inside the screen (Scrolling columns off the screen come to the middle, each a step
  down and right of the last). All the spots are read before any window floats, since
  floating one lays out the rest again. The window in use stays on top (the newly floated
  ones would otherwise cover it, Settings among them). A maximized or fullscreen window stays
  filled, and floats where it was tiled once it is restored.
- **Out of Floating.** Only the windows Floating floated tile again: they carry the tag
  `mars-float-floated`. A window floating on its own account (a dialog, an app with a float
  rule of its own, one floated with SUPER+T) and a pinned window stay as they are.
- **New windows.** A window opening on a floating workspace (window-choices.lua's rule
  `mars-floating-layout` floats it) goes, in this order of preference, to where its app
  last sat, else to the middle at its own size; a second window of the same app opens a
  step (32 px) down and right of the newest one. The spot is set before its first frame,
  so nothing jumps. Where the newest one is maximized or fullscreen, the step is from where the
  app's windows go, not from the corner of the screen.
- **Never on top of another.** A window that would hide another one, of any app, takes more of
  those steps until every window that could be seen still shows an edge (24 px on screen), sliding
  along the edge of the screen it meets; out of room, it steps up and left from its spot instead.
  A small window over a big one hides nothing and stays put. Where no spot keeps them all showing
  (a very big window, a full workspace) it hides as few as it can, the ones furthest back first.
  Minimized windows, those hidden under a maximized one and other workspaces don't count.
- **Left alone.** Dialogs, windows with a parent, fixed-size windows and apps with their
  own float, size, move or center rule open where they ask to. The app chooses its size, the
  first window on an empty workspace too: it is never given a tile's.
- **Going to a window brings it to the front**, whichever way it was reached: a click, a key, the
  dock, alt-tab. Pointing at it does not.
- **Over a maximized or fullscreen window.** A window opened or used after it sits over it.
  Clicking the maximized or fullscreen window, or going to it by a key, the dock or alt-tab,
  puts it back in front of them; its own dialogs stay over it, and so does a window that dims
  the rest (the file picker). Pointing at it is not enough, though that gives it the keyboard
  where focus follows the pointer. A window sent to its workspace goes over it too.
- **Several maximized or fullscreen windows.** Filling a window leaves the ones already filled
  as they are, behind it, any number of them, maximized and fullscreen mixed. Going to one brings
  it to the front as it was, and the bar shows or hides with it: leave a fullscreen video for a
  maximized app and the bar is back, return and the video is still fullscreen. Restoring the one
  in front puts it back at its old size on top of the next one down; closing or minimizing it
  shows that one. Only the front one is drawn. The next one down stays in sight while the one in
  front grows, so the wallpaper never shows between them. An app that fills its window while
  another one is in use doesn't cover the one in use. A filled window sent to a floating workspace
  that has one goes in front of it, both filled. On tiled and special workspaces, and when a
  workspace leaves Floating, one window at most is filled, as Hyprland has it: the front one stays.
- **Carried in and out.** A tiled window moved onto a floating workspace floats and is
  placed like a new one; one Floating floated, moved onto a tiled workspace, tiles again.
  Special workspaces (the scratchpad) are left out.
- **Remembers.** Where each app's window sits, as an offset into the screen's usable area
  (the screen minus the bar) and a size, stored when a move or resize ends and when the
  window closes, unless it still sits where it was only stepped to; read back clamped into the
  screen it opens on, or left out when it would cover all of that screen's usable area (maximize
  is for that). The file is
  `$XDG_STATE_HOME/mars/float-places` (`~/.local/state/mars/float-places`), one line per
  app (`X Y W H CLASS`) after a `v2` line, the 256 most recent, written to a temporary file and
  renamed. A file without that line loses its spots at the area's very corner, once: first
  windows used to open there as big as the screen. It is
  read when a workspace starts floating, never while windows move.
- **Kept on screen.** When a monitor is unplugged, gets smaller or changes scale, and when a
  window is sent to a smaller monitor, a window that would lose part of itself is pulled in whole,
  made smaller only if it is bigger than the room there is, and stepped aside like a new one so two
  don't land on each other. Once there is room again it goes back to exactly where it was and the
  size it had, unless it was moved or resized meanwhile. Windows that lose nothing stay put, and
  so does what someone left hanging off an edge. A minimized, maximized or fullscreen window is
  pulled in when it comes back. The dock taking its room moves no window, except one
  already pulled in that it would cover and one still where it was tiled, which ends above it. A spot a window was pulled to is not remembered for its app.
- **The top stays in reach.** A window let go with its top behind the bar comes down to just under
  it, and one let go with its top behind the dock comes up until 40 px of it show. Hanging off a
  side or the bottom is fine, and so is a top that shows on a monitor above.
- **Halves and quarters.** Drag a window to the left or right edge of the screen and an outline grows
  out of it over that half; let go and the window fills it. The top or bottom quarter of the edge
  gives that corner's quarter, and up into the bar maximizes. The outline waits for the pointer to
  slow down, so crossing to another screen asks for nothing; moving away or Escape takes it back.
  Windows in halves and quarters keep the gaps tiles have and share their lines: pulling the gap
  between two (or a border of either) resizes both. They follow the bar, the dock, the gaps and the
  screen, stay a half when sent to another workspace or screen, and dragged out get their own size
  back. That size, not the half, is what the app's next window gets.
- **Choosing a place with the keys.** Hold SUPER+SHIFT and press the arrows: outlines show what would
  happen, and letting go does it. Left and Right choose a half, and again a two-thirds and a
  third; Up and Down a quarter, then all of it or the window's own place. Tab goes through the other
  windows for the other half, last used first, naming both. Moving a window from one half
  or quarter onto another that is taken swaps the two. Escape, a click or any other key changes nothing.
- **Minimize.** An app's minimize request (the Wayland `set_minimized`, an X11 iconify, a
  taskbar through `wlr-foreign-toplevel`) hides a floating window on a floating workspace (not one in a group):
  it stays open but is not drawn and takes no input, and focus goes to the window used
  before it. Focusing it in any way that names it (a focus binding, alt-tab, a taskbar or
  `hyprctl dispatch` focus, an app asking for attention with `focus_on_activate`) brings it
  back; switching workspaces does not. It also comes back when its workspace stops
  floating, when it is moved to a tiled workspace, and when the plugin is unloaded. On
  tiled workspaces a minimize request does nothing, as before. Each change is posted on
  Hyprland's event socket as `marsfloat>>minimized,ADDRESS,1` (or `,0`). A maximized or
  fullscreen window comes back as it was, and a fullscreen app is not told in between: a browser
  playing a fullscreen video is still playing it fullscreen. If the app leaves fullscreen while it
  is minimized, it comes back as it was before that, normal or maximized. A fullscreen app that
  minimizes itself while another window is in use is left alone (some games do that whenever they
  lose the keyboard).
- **Window buttons.** Hold Super for 0.2 s and the window under the pointer shows minimize,
  fill (or restore) and close in its top-right corner; they follow the pointer from window to
  window. A shade under them is dark on a dark app and light on a light one. Letting go of
  Super, any other key, or a click anywhere else hides them; a click already held down on a
  button keeps them until the mouse is let go. A window that can't be minimized shows two buttons;
  fullscreen windows, windows under 180x80, those with a menu open over the corner and those on
  tiled workspaces show none, and nothing shows while the screen is locked.

Minimizing animates on the shell's springs: the window shrinks into its app's icon in the dock
while it fades, and takes no input from the moment it starts; with no icon known for it, it
shrinks a little toward the bottom middle of its screen instead. Bringing it back plays the same
path in reverse, landing without overshoot. Either one can be caught midway by the other
and turns around from where the window is. The app is never told about a new size: only the
drawing is scaled. With `animations:enabled = false`, or the `windowsOut` / `windowsIn`
animation turned off, windows hide and come back at once. So does a window minimized as it
opens, before anything of it was drawn: it never flashes up.

- **An app from the dock into a place.** While the shell drags an icon out of the dock, the pointer asks
  the edges for the same halves, quarters and whole screen, with the same outline. The app then opens in
  that place, or around the pointer when none was shown.

## Lua

- `hl.plugin.mars_float.minimize("0xADDRESS")` minimizes that window, as its app's own button
  would, and answers whether it is now minimized; with no address, the focused window. SUPER+M
  calls it (bindings/tiling.lua), and the shell's dock does through core.
- `hl.plugin.mars_float.minimized()` answers the minimized windows' addresses, one per line.
- `hl.plugin.mars_float.floats()` answers whether the workspace in use is a floating one.
  bindings/tiling.lua asks it: there SUPER+` maximizes and restores, since a window tiled there is
  floated again at once, and SUPER+SHIFT+arrows choose a half or a quarter.
- `hl.plugin.mars_float.choose("left")` (`right`, `up`, `down`) is one press of an arrow in the chooser.
  While modifiers are held it only shows the outline, and letting one go applies it; with none held it
  applies at once.
- `hl.plugin.mars_float.targets("0xADDRESS x,y,w,h\n...")` replaces where each window minimizes
  to: its app's dock icon, in global logical coordinates, one window per line. An empty string
  clears them. The shell calls it whenever the dock's layout changes; answers true.
- `hl.plugin.mars_float.aim(true)` starts following the pointer for something that isn't a window yet, a
  dragged dock icon; `aim(false)` stops. Escape stops it too and posts `marsfloat>>aim,off`. With `edges`
  off it still answers where the pointer let go, without outlines.
- `hl.plugin.mars_float.aimed()` ends it and answers where the button was let go, once, as
  `KIND x,y,w,h WORKSPACE` (`../shared/mars_hypr/open_place.hpp`); empty when nothing was let go or the
  screen there shows a fullscreen window.
- `hl.plugin.mars_float.put("0xADDRESS", "KIND x,y,w,h WORKSPACE")` moves an open window to such a place,
  bringing it back if it is minimized; answers whether it could.

## Cost

With `workspaces` empty (Tiling and Scrolling), nothing: no hooks, no window or input
listeners, no remembered spots in memory. One listener stays, on Hyprland's config refresh
(a reload or an `hl.config` at run time), and compares the option with the last value. While some workspace floats it listens to window open, close,
move, fullscreen, focus and minimize events, to monitors changing, workspaces changing monitor and the dock opening, to mouse buttons, pointer motion and keys (one
check each while Super is up), and holds one listener per window for its minimize requests. Nothing runs per frame
and nothing polls, except once a second while the chooser is open, whether its keys are still
held, and while a window is minimizing or coming back: then two render
listeners draw it, and they go away when the last such window settles. The window buttons add
one render listener while they show, and the outlines two while they do. Their shaders compile the
first time Super is held or an outline shows.

Four of Hyprland's fullscreen functions are hooked while some workspace floats, and unhooked with
the listeners. With no filled window or one, they count and call the original. With more, asking
which is in front walks the window list from the top, without allocating. While a window grows over
another filled one, a timer looks every 30 ms whether it has got there, for 2 s at most.

## Settings

Set by `window-choices.lua` from Settings > Windows (the loader is
`hypr/.config/hypr/mars-float.lua`):

| Option | Default | |
|---|---|---|
| `workspaces` | `""` | which workspaces float: empty for none, `*` for every one but special workspaces, else a comma list of workspace names (`1,3,web`) |
| `edges` | `true` | a window dragged to a screen edge takes a half, a quarter or, at the top, all of the screen |
| `accent`, `bg`, `fg` | | the outline's colour, and its names' background and text: the theme's, set by `mars-float.lua` and again by `mars-theme` when the theme changes |
| `reduced_motion` | `false` | a window fades where it is when it is minimized or comes back, without shrinking or moving, and outlines fade in place; `hypr/motion.lua` sets it while Reduce motion is on |

## When something goes wrong

Every way into the plugin runs inside a guard. An error turns the plugin off until it is
loaded again, brings back every minimized window and shows a notification naming where it
failed; Hyprland keeps running. Unloading leaves the windows where they are (floating ones
stay floating) and brings back minimized ones, at once, a window mid-animation included. Either way
only the front one of several filled windows on a workspace stays filled. If Hyprland's fullscreen
functions can't be hooked, a notification says so and filling a window restores the last one, as
in Hyprland itself; the rest works.

## Files

- `modes.cpp`: the state machine: each workspace Tiled or Floating, changed in `transition()`.
- `windows.cpp`: floating in place, tiling again, settling a window that arrived or left
  fullscreen, remembering a spot.
- `screens.cpp`: keeping windows on screen when their monitor shrinks, goes or comes back.
- `placement.cpp`: where a new window goes (the rule itself is `../shared/mars_hypr/float_place.hpp`,
  shared with mars-hyprskeleton's launch card), and which windows float on their own account.
- `expected.cpp`: a window counted as floating before its app is asked for a size.
- `stacking.cpp`: which windows sit over a maximized or fullscreen one.
- `filled.cpp`: several filled windows on one workspace: the hooks that keep them filled, and what
  follows when another one comes to the front.
- `part.hpp`: halves and quarters as plain geometry, and what each arrow does. No Hyprland in it;
  `make test` checks it.
- `halves.cpp`: which windows are in a half or a quarter, and keeping them there.
- `edge_wish.cpp`: what the pointer asks for at a screen edge, and the outline that shows it.
- `edge_drag.cpp`: a window dragged to an edge or out of its half.
- `aim.cpp`: the same for something that isn't a window yet.
- `put_in_place.cpp`: an open window sent to such a place.
- `held_layer.cpp`: a drag out of the dock on an empty workspace.
- `chooser.cpp`: SUPER+SHIFT+arrows.
- `keys.hpp`: which key a key event is.
- `outline.cpp`: the one or two outlines and their names.
- `places.cpp`: the remembered spots and their file.
- `minimize.cpp`: hiding, bringing back, and where focus goes.
- `motion.cpp`: the minimize animation and the dock icons it aims at.
- `drawing.cpp`: what the minimize animation and the window buttons share to draw.
- `window_buttons.cpp`: which windows show window buttons and what each button does. The buttons
  themselves are `../shared/mars_hypr/window_buttons/`, shared with mars-hyprskeleton's launch cards.
- `listen.cpp`: the listeners, on only while something floats, and the work put off until
  Hyprland has finished a change.
- `main.cpp`: the option, turning on and off, `PLUGIN_*`.

Built and installed by `mars-hypr-plugins` (setup.sh) like the other plugins. Agents:
`CONTEXT.md`.
