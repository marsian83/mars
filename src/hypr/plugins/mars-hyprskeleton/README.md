# mars-hyprskeleton

A launch card: the moment an app is asked to open, a glass card with its icon holds the spot its
window will take, and the window fades in over it when it maps. On a tiled workspace (Tiling or
Scrolling) the card is a real layout slot, so the other windows make room at once; on a floating
one it is drawn where the window will float.

## In Scrolling

The card is a column of its own, right after the focused one, and the strip scrolls to show it.
The window takes over that column, at its `scrolling_width` rule if it has one. A window that
opens elsewhere on the strip glides into the column, and the card with it.

- Hyprland's own code for a new column reads the target's window, which a card doesn't have, so
  the plugin hooks `CScrollingAlgorithm::newTarget` and adds the card's column itself. With that
  hook missing (a Hyprland where it moved), Scrolling gets no cards.
- When the layout is switched under a card that holds the focus, the focus goes back only after
  the switch: the new scrolling layout already listens for focus changes before it knows its
  workspace, and one arriving then crashes Hyprland.

## Where a floating card goes

Read from the window rules for the app's class on the focused workspace:

- A float rule with a size: that size, at the move rule, else in the middle of the work area.
- A float rule without a size (every app on a desk that mars-float floats, and any other float
  rule without one): the size this class's window had the last time a card was claimed (kept in
  memory, 64 classes, gone on unload), else 60% x 65% of the work area. On a mars-float desk it
  goes where mars-float will put the window: the app's remembered spot from mars-float's
  `float-places` file, else the middle of the usable area, a step down and right of the newest
  window of the same app on the workspace, and further steps while it would hide a window (one rule
  for both: `../shared/mars_hypr/float_place.hpp`). Other launch cards count as windows, so apps
  opened together don't stack their cards. Elsewhere: the move rule, else the middle.
- When the window lands somewhere else, the card glides to the window's real box while it fades
  out (`mismatch` on the event socket).

A rule the plugin can't decide (title, content, xwayland, a tag another such rule may set), a
fullscreen, maximize, group, monitor or pseudo rule, a border, decorate or size-limit rule on a
floating window, or a float on another workspace refuses the card.

On a workspace with a maximized window only a floating card is shown: the window it waits for opens
on top, while a tiled one would open underneath. A fullscreen window refuses every card.

An app dropped from the dock onto a place (`place`, below) gets its card there at once instead: in the
half, quarter or whole screen that was offered, or in the size it would have had around the point it was
let go at, on the workspace it was let go on. The window opens there too, and tiled where that workspace tiles.
A half's card follows the half while the app starts, and dragging it out gives it its own size again.

## What a card is drawn over

A card in a tiled slot is drawn below every window. A floating card is drawn above its workspace's
windows, as the window it waits for will open on top. Once that window opens, the card is drawn
right below it and its border right above, so the two crossfade as one wherever the window is in
the stack.

Press or type in a window while a card is up and the card steps behind that window, over the rest:
what it waits for will open there too (next section). Clicking the part that still shows brings it
back in front.

Hyprland draws a workspace that a maximized window covers with a function of its own
(`renderWorkspaceWindowsFullscreen`), so both render functions are hooked.

## A window that opens after you moved on

A window that opens takes the keyboard only if nobody has gone on to something else since it was
asked for. If you have pressed or typed in another window meanwhile, it opens without the keyboard:
on a floating workspace behind the window in use, on a tiled one in its normal slot. It is
announced once as `urgent` on Hyprland's event socket, which the dock shows as a mark on its app,
and its own request for the focus is refused until you go to it or ask
for something outside the windows. A window that wants the whole
screen gets it when you go to it, not before.

- **When it was asked for:** the moment its card was reserved. Without a card: the later of its
  process's start and the last press or key outside every window (a Super shortcut, the bar, the
  dock, the launcher). A process started from a window, as a command in a terminal is, counts from the
  last key or press in that window if that was earlier: `sleep 5; app` starts its app long after it
  was asked for. Windows that share a process (several terminals of one instance) can't be told
  apart there, so the last touch of any of them counts. If you last clicked in another window that
  came from the same one (a game's own launcher), the click may be what started it, so its own start
  counts again. For a process that already has a window you used, or has run for over a minute
  (an app that lives in the tray, a terminal's server), also the last press, Enter, Escape, Ctrl or
  Alt shortcut inside a window.
- **Going on to something else:** a press in a window after that, or a key typed more than a second
  after it, so an app that opens at once gets the keyboard even while the last word is being
  finished. Modifiers and media keys don't count, nor does typing in the launcher or the lock
  screen.
- **Always gets the keyboard:** a window of the process in use, one started from the window you came
  back to, one that names its window as its parent, one that
  opens when nothing has the focus or the window you used is gone, and one whose window rule sets
  `no_initial_focus` itself (`false` for the file pickers, which open from another process).
- Rules can't express this: they know nothing about time. So the plugin hooks
  `readStaticRules`, the last step before Hyprland decides who gets the focus.

`rig/waiting` (`make rig-test`) plays all of it in private headless Hyprlands.

## Focus and the pointer

A card on the focused workspace takes the keyboard, as its window would: what is typed goes nowhere,
not to the window used before. It gives the focus up when another window is focused, and takes it
back when it is clicked, or pointed at where focus follows the pointer. A pointer that Hyprland
moves itself, as when switching to a window behind the card, does not count.

A floating card lies over other windows, so it takes the pointer too: nothing under it is hovered,
clicked, scrolled, dragged or resized through it. Bars, panels and pinned windows are above it and
work as usual. Hyprland asks one function which window is at a spot (`windowAt`); it is hooked while
a card is up and answers none under a floating one. Over a maximized window that is not enough, as
Hyprland then falls back to that window, so there the pointer's motion is taken as well. A file
dragged over a card there still drops on that window.

## Moving and resizing a card

A floating card answers to the binds that move and resize windows, so a launch can be put in its
place before its window is there. The card follows the pointer one to one, a resize goes from the
nearest corner (or `general:resize_corner`), and a card that is still growing out of the dock is
taken over from where it is drawn. It stays at least 200 x 160, room for its icon and caption, and
can hang off an edge or go to another monitor, where its window then opens too. A workspace where
its window would tile, or that a fullscreen window covers, doesn't take it: let go over one, the card
goes back into its own screen.

- The plugin hooks `Config::Actions::mouse`, the one function every such bind ends in, so it works
  with whatever keys and buttons are bound. As for a window, any button or key ends the drag. With
  the hook missing, cards can't be dragged and the rest works as before.
- The window takes the card's place from its first frame: its top left corner, and its size if the
  card was resized (within the app's own limits; the app is told at its first configure). A card
  that was only moved leaves the size as it would have been.
- If the window opens while the button is down, Hyprland's own drag takes over with the window, held
  at the same spot, and the fading card stays with it.
- The window carries the tag `mars-placed-by-hand` while it opens, from before Hyprland's
  `window.open` event until after `window.openLate`, so another plugin that places windows can tell.
- When the usable area changes (a bar appears), a card placed by hand keeps its place unless less
  than 24 px of it would still show.
- On a workspace mars-float floats, a card let go with its top behind the bar or the dock moves back
  into reach, as the window would.
- A card in a tiled slot can be resized, which moves the split or the column's edge. It can't be
  picked up: Hyprland's drag refuses a target without a window. Its resize refuses one too, but only
  checks that there is a window, so the slot names a tiled window beside it for the length of that call;
  with none there, there is nothing to resize against.
- A filled card (below) that is dragged takes its own size again, held at the same spot.
- Edge snapping and `binds:drag_threshold` don't apply to a card.

## Fill, minimize and close

A floating card can be told what its window will be told anyway, and the window opens that way.

- **Window buttons.** On a workspace mars-float floats, holding Super shows the same buttons on a card as
  on a window (`../shared/mars_hypr/window_buttons/`), with the same limits: none on a fullscreen or very
  small one.
- **Keys.** While a card has the keyboard, the close-window, maximize and fullscreen binds act on it.
  Hyprland's functions for them need a window, so `closeWindow` and `fullscreenWindow` are hooked while a
  card holds the focus. `SUPER+M` and `ALT+F4` do more than call one of those, so they ask `minimize()` and
  `close()` here first (`bindings/tiling.lua`).
- **Fill.** The card grows over the usable area, or the whole screen for fullscreen, and back to its own
  box when asked again. The window opens where it would have without that and is filled before its first
  frame, so that is where restoring it puts it back. Hyprland ignores a fullscreen rule on a window that
  opens without the keyboard, so this is done at `window.openLate`; a window that opens behind the
  one in use is filled when you go to it.
- **Minimize.** The card shrinks into the dock icon it was started from, or fades toward the bottom of
  the screen when there was none, and the keyboard goes back. The app goes on loading, its window opens
  without the keyboard and is minimized at once, by the event a taskbar's minimize request
  causes, which mars-float answers. Starting the app again before that (its dock icon, the launcher) brings the
  card back instead: core asks `bring_back`.
- **Close.** Ends the launch: `cancelled` on the event socket, and core stops the app.
- Core gives a launch up after 12 s without a window. The card goes then, and what was asked of it.

## Lua

`hl.plugin.mars_hyprskeleton.reserve(token, workspace, icon_path, name, mars, class, scope, show_after_ms, from, place)`
answers `true`, or `false, why`. Only `token` is required.

| Argument | |
|---|---|
| `token` | the launch's name, used by the other calls and in events |
| `workspace` | a workspace name; nil for the focused one |
| `icon_path` | PNG/SVG/JPEG/WebP/AVIF/JXL; nil or unreadable draws the name's first letter |
| `name` | the app's name, for that letter |
| `mars` | true for the shell's own windows: no caption |
| `class` | the app id the window will have; places the card by the window rules. Nil: a tiled slot |
| `scope` | the launch's systemd scope; a window whose process is in it is claimed too |
| `show_after_ms` | wait this long before the card shows; the window claimed first shows none |
| `from` | `"x,y,w,h"` in global logical coordinates (the dock icon that was clicked): the card grows out of it into its box, fading in, instead of scaling up in place. With `plugin:mars_hyprskeleton:reduced_motion`, which `hypr/motion.lua` sets while Reduce motion is on, every card only fades in and out at its place |
| `place` | `KIND x,y,w,h WORKSPACE`, mars-float's `aimed()` (`../shared/mars_hypr/open_place.hpp`): where it was let go. Overrides `workspace` and `show_after_ms` |

- `claim_next(token, class_regex)`: the next window whose class matches takes the card.
- `set_caption(token, text)`: a line under the icon; `""` clears it.
- `release(token)`: drops the card.
- `close()`, `minimize()`: closes or minimizes the card that has the keyboard; answers whether it did.
- `bring_back(token)`: brings a minimized card back with the keyboard; false when it isn't minimized.
- `list()`: the live reservations and cards, one per line.

Events on Hyprland's event socket, `hyprskeleton>>`: `reserved`, `moved`, `mismatch`, `claimed`,
`released`, `cancelled`. A card dragged by hand sends `moved` once, when it is let go, and
one that is filled or restored at once.

## Cost

With no card the render, commit, new-column, pointer and mouse-bind hooks are off, and the frame
listener is on only while a card moves. The listener that follows the pointer exists only while a card
is held, and the window buttons only while a card is up; their shaders compile the first time they show. The rule hook is always on and runs when a new window's rules are read; the key and button
listeners are too, and note a time and a window. Nothing runs on a timer.
