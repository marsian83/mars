# qml/design/surfaces: what the code can't show

## Floating surfaces

- Glass is every floating surface; its shadow needs SHADOW_ROOM around it in its window.
- GlassFace is the material, one shader pass instead of stacked items. The fg hairline is drawn
  over the tint in the same pass, so the backdrop never shows under a translucent border. Menus and
  tips use it opaque (`ground: 1`): they sit inside other windows, where nothing blurs behind them.
  A `blurred` face marks its own blur region, so mars-glass draws its backdrop; while the panels'
  glass lights rims there (`glassEdgeFromLens`) it leaves its hairline out, as app windows do, so
  the plugin's lit edge is not covered by a flat ring. That keys on core's `lens_draws` (the
  plugin is drawing), not on it being installed: a plugin that fell back to plain blur keeps the
  hairline and the shell's own rim. `boxX`/`boxWidth` draw the box from elsewhere than the item's
  own rect, so the item shows a straight-cut part of a wider face (the bar's tiles,
  `src/design/CONTEXT.md`, "BarFaces"); `materialEdgeAlpha` and `materialRim` are the material's
  own values, for a face that scales them.
- Popover `inUse` is open or still leaving. What fills the card (a panel's topics, a clock it
  follows) keys on it, not `isOpen`: `isOpen` turns false as the leave starts, and a topic
  dropped then empties its rows, so the card collapsed in place instead of leaving whole. `ui.shown` still follows `isOpen`.
- Popover `contentReady`: a panel names the topics that size its card (`sinks.ready && ...`), and
  open waits for them (one core round trip), or for `appearWaitMs` at most, before the first
  frame, so the card doesn't grow as its lists land. Keeping those topics subscribed while
  closed would cost core work for every panel nobody opens. `ui.shown` is set at open, not at
  the first frame, so core starts what it does only while a panel shows (Now Playing's lyrics)
  during that wait.
- Size an item from its own condition, never from `visible` (`height: hasNext ? h : 0`, not
  `visible ? h : 0`). `visible` is false while any ancestor is hidden, and Presence hides its
  content until the first frame of its fade, so such an item would lay out at 0 and pop in.
- Popover `placing`: a panel that must ask where it opens (the emoji picker) calls `placed()`
  in `opening`; the window shows then, or after `appearWaitMs`.
- Popover placing follows the screen: on a new size a hung card hangs again and any other takes
  `resized` to place itself. A card placed only in `opening` stayed where the old screen had it.
- Popover: a left press on another bar icon closes this panel and opens that one; on its own icon
  it only closes. One hung panel shows at a time: opening one (`HungPanels.opened`) closes the
  others whatever asked for it, since the press only reaches a panel whose surface is already
  mapped, and a second bar click before that, a key or a launcher row never does. A panel off the
  bar (`floating`) stays, and so does what is under a picker that doesn't hang (emoji, clipboard,
  launcher): it pastes into the field below. A press on any other output counts like one here
  (`pressedOutside`), a bar icon there included: while open it puts a click catcher on each,
  since its keyboard is exclusive and a press there would never reach it. A `floating` panel has
  none, so it stays. With its icon not showing (the bar hidden, or the item hidden: nothing
  playing, no battery) the card falls to the top corner of its item's side, `end` from
  `Shell.iconSpan`: the side follows the user's layout, and the panel's `atEnd` (its `corner`
  and hold) follows it. A panel with no item in the bar falls to the right. `seenUntilGone`:
  the panel stays in `ui.shown` until
  its leave ends, for data core drops when it goes (clipboard history).
- Sheet and Frost: the frost is its own layer, drawn once; the sheet comes after its first frame
  or a fallback timer. Hyprland fades both layers on the way out (animate_leave False). Sheet
  closes on a press outside its card and hands keys out as `keyPressed`, as Popover. An `open`
  while it is open keeps it up and sends `openedAgain(args)` in place of `opening`, for a sheet
  whose question follows the newest ask (the call ask's `tel:` link).
  `Tokens.layerFadeMs` is Hyprland's fade of a layer: what must not be drawn under a fading
  sheet waits that long. `keyboard` is exclusive unless the sheet must leave other windows and
  prompts typeable (the Welcome: on demand, taken once when it shows). `away` sends the card and
  the frost off while the sheet stays open (a Try in the Welcome): the card trips toward
  `awayTo` (an offset from its centre; null fades it in place) and the layer unmaps; `away`
  false brings both back. Closing settles the card (`Presence.settle` ends a trip under way), so
  the next open enters from the middle, not from where a trip was headed.
- `systemModal` (every system-modal prompt: the password and keyring sheet, the tripwire's): no
  press outside closes it (`backdropCloses` follows it), and every other output gets a frost of
  its own, shown with the sheet's, so the question covers every screen while its card and the
  keyboard stay on the one it opened on. Those frosts take presses: the sheet's own layer
  already takes every press on its screen, so the other screens match it. An ordinary frost
  lets presses through.
- `OtherScreens` is the one way to lay something over every output but one that takes presses:
  a Popover's catchers (a press there closes it, `pressedOutside`) and a system-modal Sheet's
  frosts (`frosted`, drawn with `FrostFace`, the frost's own look). It leaves out `here` (the
  surface's own `screenName`, fixed once its window exists, not the focused output, so a focus
  change doesn't double one screen and bare another) and follows `Shell.outputs` live through a
  `KeyOrder`, so plugging a screen in or out makes or drops only that screen's layer and the
  others don't blink.
- Lightbox: the fixed point mapping the hero's rect b onto the source's rect s is
  o = (s - r b) / (1 - r), r = s.width / b.width, so Presence can grow it out of a point.
  A key other than Escape, Return, Enter and Space is handed to `keyPressed` (and still swallowed).
  Closing unmaps it with its frost, so they fade together (the card's leave outlasted the frost).
  `bright` asks core's display.boost; core restores the backlight unless it changed meanwhile.
  Growing out of a source only works from a layer surface: an app window can't learn where it
  sits on the output, so there `hero` stays unset and it grows from the centre. `showing`
  stays true until the fade ends.
- FocusAway: `left()` when Hyprland's active window changes to one that isn't the shell's
  (`hypr.active.pid` against `Shell.pid`): another window clicked, a workspace switched. Layer
  surfaces taking the keyboard don't change the active window, so a shell layer never trips it.
- Detach: off the bar its bottom edge stays where it was left, so what opens inside grows it
  upward, never past the bar; only the card takes the pointer (keyboard on demand, top layer).
  With "Throw windows" on (the `windows` topic), a let-go is a throw by mars-fling2snap's own
  rules (`Throw`, from `src/hypr/plugins/shared/mars_hypr`) inside the bar-free area inset by
  `Tokens.gap`: one spring along the straight path to the rest, as Hyprland moves a thrown
  window, not one per axis. A press catches it where it is drawn.
- AppWindow: Hyprland draws its corners, border, shadow and blur, and sizes it by title through
  window rules. Its ground is GlassFace at `windowGlassAlpha` with no hairline (Hyprland's border is
  the edge); pictures and text on it stay solid, which Hyprland's whole-window opacity can't do.
  `windowGlassAlpha` and its rim follow the `windows` topic's `glass` (Settings > Windows >
  Glass): core's `ground` maps the focused-window opacity onto it, Frosted's 93 to 85.
  It follows Hyprland's `opaque` prop through `hypr.active` (SUPER+Backspace makes the ground
  solid too): it takes the value while focused and keeps it after, as only the focused window's
  prop is toggled (docs/adr/0005). Inner parts of an app window paint no full-bleed ground, or
  the glass is lost. Closing it only hides it. `open` on one already open brings it forward, and Hyprland's
  `focus_on_activate` takes the user to it across workspaces; SUPER+C is
  `open messages` for that, never `toggle`.
- AppWindow moves by its top `Tokens.windowMoveBand` px, wherever nothing there wants the press,
  and a double-click there maximizes it in the Floating layout (`src/shell/CONTEXT.md`,
  MovableWindow). A right click there opens Minimize, Maximize and Close, in Floating only, as
  the buttons held Super shows are (mars-float). A click that opens something there waits out the double-click in Floating, and only
  there (Files' path bar). An app draws no title bar for any of it. A `cardOnly` window has no band: its card is
  smaller than the window and moves itself.
- AppWindow `cardOnly`: no full-window glass; the content draws its own Glass, Shadow and
  BlurArea, and Hyprland blurs only those (AppSurface `blurAreasOnly`). Such a window never
  changes its own size after mapping: its card grows inside the fixed box (the file picker),
  because Hyprland's resize stretches the old buffer and a min/max change re-centres it.
- BarCard is a card that comes down under a bar item without taking the keyboard (an
  extension's notice). Its window spans the output's top, so only the card takes clicks
  (`setInputItems`); the rest of the strip passes them through to what is under it. It aims at
  the item's icon (an extension's `iconSpan`, or the bar item named by `item`: the Bluetooth
  nearby card); before the bar has drawn that icon it sits at the bar's end the
  item belongs to. While it is down a named card is in `ui.shown` under its `name`, like every
  other surface (an extension's card has no name and stays out): the core answers a pairing question only while a surface that can show it is up.

## Cards fit their content

Popover and Sheet cards (the Presence's `fitsCard`) take a new size on `FIT` instead of jumping:
the Glass's box and its content are laid out at the new size at once, and only what is drawn
(shadow, blur region, face, `backdrop`) follows the springs, held at `holdAt` (a hung panel's top,
a floating one's bottom, a sheet's top; a hung panel whose width changes is hung again and
held at the point that stayed). While it moves the content is clipped to the drawn card less its
padding, which stays inside the rounded corners; at rest nothing is clipped (focus rings and
swiped cards may leave the content box). `fitFeel` (default `FIT`) is the springs' feel: a card
going back to a smaller size it had (the picker's save box) takes `LEAVE`. `settled` fires when the
springs come to rest: a card that should spring only for one change (the picker's grow and
collapse) turns `fitsContent` on for it and off on `settled`, and otherwise follows its size
directly. A slot with a `source` (an extension's panel, DesktopParts makes one per `ext` panel)
makes its component from that file instead of `component`, and gives the panel the slot's
`name`. `PanelSlot.released` fires after the slot let go of its object (Main opens the next
queued pick from it: a fresh window, no remembered size). The layer surfaces don't change. A
floating Detach card's input region is its laid-out box, so for the ~0.3 s of a resize it
differs from the drawn card.
- A sheet stays where it opened (centred for the size it had then) and grows downward, moving up
  only as far as the screen's bottom makes it: centring on every new size moved the content the
  user was reading by half of each change. A `DisclosureLine`'s chevron points down and turns up
  (`TurnChevron.opensBelow`); a `FoldHeader`'s turns from right to down.
- Room-openers (Grow, Reveal, Swipe's fold, Arrive) already move what is under them; while one
  moves, the cards around it follow it exactly (`CardFollows`): a spring chasing a moving target
  lags ~40% and loses its overshoot (simulated). They keep their own feels. Grow animates its
  implicitHeight on purpose, so the card around it grows with it.
- Rejected: a rounded clip (layer + round.frag) while resizing (text softens in the layer; the
  padded content box never reaches the corners anyway); resizing the window per frame.

## Menu

`MenuLayer` is the menu for an item on a surface with no room for it (the dock, a toast): a Popover over
the whole output holding a `Menu`, opened `over` or `under` a rect given in the output's coordinates and
closed with the menu, so it takes the keys and closes on a press outside like any other menu.

While it fades after a choice, or after `leave()` from its `overChoices` (a field's Enter), it
still has the keyboard: the card is disabled while leaving, which drops Qt's focus, so the keys
move to a catcher outside it, and closing gives them back. A key
then ends it at once and goes on to what the choice focused (Reply, then typing at once), except
Enter, Escape and Space, so Enter held down after a choice doesn't send. Its rows go by index: a
model would turn the choices into variants and drop their calls. A press outside only closes it
(a grab would eat that click). A "checked"/"unchecked" row flips in place and the menu stays.
A "heading" row is words between choices: the keys pass over it and it can't be chosen. Each opening
starts with no row in focus.
TextZoom.factor lives on the QQuickWindow, so it ends when an AppWindow closes; Txt and ReadText
zoom their `size` (a Txt never sets `font.pixelSize`). A submenu's list may be a function, made
when it opens (a checklist from a topic that may still be on its way). `keyed(label, keys)` is
the one way to write a choice with a shortcut hint (`["", label, "", "", keys]`); the row draws it as one quiet line (`Ctrl+Shift+N`, secondary size, tertiary tone), never as keycaps. A choice's parts are `[glyph, label, detail, picture file, keys, icon names]`; icon names
draw a themed icon in the lead (an app's, `SettingsRow` pick options' fourth item). Taller than the
room on its side, the choices scroll (a ScrollBox); it opens on the side with more room.
`overChoices` / `underChoices` are components over / under the choices (a message's reactions;
the status popover); `over()` opens above a thing. The part over the choices holds the card's
focus, so a field in it with `focus: true` takes the keyboard when the menu opens.
`confirmWithAnswer(item, verb, heading, answered)` is the one way to ask before a destructive
action: a single red choice under `item`; `answered(true)` on the choice, `answered(false)` once the
menu closes, another menu replaces it or it can't open (no window), so a held switch never waits
on a question nobody sees. `popupWithAnswer` takes the answer in, after the one it replaces is
settled. `confirm(item, verb, heading, fn)` is that with `fn` run
on yes. A row with a `held` property stays highlighted while it is open; the menu remembers the
row it marked, so popping it up for another row while open lets the first one go.
