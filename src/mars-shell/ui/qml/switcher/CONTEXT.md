# switcher

What Alt+Tab shows while Alt is held. When it opens, which window is picked and when it ends are
decided in `hypr/.config/hypr/switcher.lua`; core's `switcher` topic (INTERFACE 3.1y3) says so, and
the pointer answers through `switcher.point`, `switcher.pick` and `switcher.cancel`. The design
(`dock`, `orbit`, `pictures`) is the Alt + Tab setting on the Windows page; only the chosen one is loaded.
With `none` the Lua sends nothing, so this never opens.

- The surface takes no keyboard: the keys are Hyprland's submap, and a layer that took focus would
  take it from the very window a quick tap goes back to.
- `Switcher` keeps one row per window by address and only ever drops rows while open, so a title that
  changes under it moves nothing. It draws on the output that was focused when it opened.
- Springs arrive at once until the surface is mapped, so each design starts from its first
  arrangement; `presented` (the first frame) is what sets the dock's icons moving. A close and an
  open heard in the same turn keep the window, which then has no first frame again: `drawnIn` knows it.
- Hyprland fades the layer (`mars-switcher-<design>` in switcher.lua), going out from a picture of its
  own, so closing drops the captures and the stills right away. Only the dock design comes in without
  that fade: its first frame is a copy of the dock, so the real one can go at once and nothing blinks.
  Its shade and its preview fade in here instead (`light`).
- The pointer counts only once it has really moved: the switcher opens under wherever it rested, and
  that must not change the choice. In Orbit it only brightens a window, since picking there turns
  the whole ring under the pointer.

## Pictures

`SwitcherStills` holds the one `LiveCapture`. Only the picked window stays watched; every other window
is watched until its first frame, copied to a still of at most `switcherStillPx`, and let go, a few
at a time with the picked one first. A choice has to rest for `switcherRestMs` before it goes live, so
running through the row never starts a capture per step; the window it leaves gets a new still
first. A still lets go of the window's own buffer once it is taken (its `LivePicture` has no key), or
each would hold a full-size frame. So a still makes one copy per request: a second one, or the copy
`ShaderEffectSource` makes by itself when it gets a source, would run after the buffer is gone and
store a blank. A window with no frame after `switcherStillWaitMs` lets the next ones go ahead but stays
watched: on a busy machine its frame is only late, and one wholly off the screen gives none and keeps
its icon. A minimized window is never asked for.

The stills live in a 1 px, all but clear item: a texture is only copied for an item in the scene, and
the designs show them in more than one place.

## Designs

- Dock: the dock's own slab is hidden (`Dock.covered`) and drawn again here, starting from its width
  and its icons' places, so it seems to stretch. The real one keeps its room and its surface; hiding
  the surface would move every tiled window. With Reduce motion the preview has its new size at once,
  so its picture changes at once too (`resizesCard`): a wider one still fading would stick out of it.
- Orbit: a window's width and height are animated, not a scale: round.frag's edge is made for the
  size it is drawn at and goes jagged when scaled. Its pictures are `solid`: without a card behind
  them the ring shows through windows that are glass. With Reduce motion the ring stands still: every
  window has a place of its own there, and only the picked one leaves it, for the middle.
- Pictures: `TileRows` (src/design) lays them out. Tiles get smaller to a least height before a second row starts, and smaller again once
  the rows are taller than the screen.
