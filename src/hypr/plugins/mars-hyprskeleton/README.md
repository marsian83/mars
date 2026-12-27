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

## What a card is drawn over

A card in a tiled slot is drawn below every window. A floating card is drawn above its workspace's
windows, as the window it waits for will open on top. Once that window opens, the card is drawn
right below it and its border right above, so the two crossfade as one wherever the window is in
the stack.

Hyprland draws a workspace that a maximized window covers with a function of its own
(`renderWorkspaceWindowsFullscreen`), so both render functions are hooked.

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

## Lua

`hl.plugin.mars_hyprskeleton.reserve(token, workspace, icon_path, name, mars, class, scope, show_after_ms, from)`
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

- `claim_next(token, class_regex)`: the next window whose class matches takes the card.
- `set_caption(token, text)`: a line under the icon; `""` clears it.
- `release(token)`: drops the card.
- `list()`: the live reservations and cards, one per line.

Events on Hyprland's event socket, `hyprskeleton>>`: `reserved`, `moved`, `mismatch`, `claimed`,
`released`, `cancelled`.

## Cost

With no card nothing runs: the render, commit, rule, new-column and pointer hooks are on only while a card
or a reservation exists, and the frame listener only while a card moves.
