# hypr

The Hyprland plugins Mars builds (`src/hypr/plugins/mars-*`): gestures, window motion and glass
drawn inside the compositor, and the code they share. Pinch, Spread, Hand-off and Feel are
mars-shell's words.

## Plugin

**Plugin**:
One `mars-<name>.so` Hyprland loads in its own process. It does one thing, costs nothing while
that thing is not happening, and refuses to load into a Hyprland it was not built for.
_Avoid_: module, extension, mod

**Guard**:
The wrapper every way into a plugin runs inside. An error turns that plugin off until it is
loaded again and shows a notification; Hyprland keeps running.
_Avoid_: try/catch, safety net

**Shared code**:
The code several plugins use (`plugins/shared/`). Each plugin keeps its own copy, so unloading
one never leaves another calling into it. Some of it is also built into the shell.
_Avoid_: common (that is each plugin's own `common.hpp`), library

## Gestures

**Swipe**:
The three-finger workspace swipe made to follow the fingers and hand off to a spring on release
(mars-swipe). The page is the workspace sliding under the fingers.
_Avoid_: gesture (pinch is one too), slide

**Page**:
How far the workspaces have moved during a swipe, counted in whole workspaces: 1 is one
workspace across.
_Avoid_: offset, shift (the `SHIFT` field of the swipe message is the same number)

**Rubber band**:
The growing resistance where a swipe has no workspace to go to; it springs back on release.
_Avoid_: overscroll, stretch (the `stretch` option is how far it pulls)

**Zoom**:
A pinch's progress (mars-pinch draws a pinch's start from the live frame until the shell's
overview takes over), 0 the screen and 1 the overview's grid. The plugin and the shell compute
every card's place from it with the same functions.
_Avoid_: scale (that is the fingers' spread, not the progress)

## Windows

**Lift**:
A window picked up to move rises a little: drawn slightly larger about the grab point, with a soft
shadow. Only the picture grows.
_Avoid_: pick up, raise (stacking), scale

**Throw**:
Letting go of a moved floating window fast. It glides on a spring where `carry` of its release
speed takes it, instead of dropping.
_Avoid_: fling (the plugin's name, mars-fling2snap, is the only place it stays), flick

**Drop**:
Letting go of a moved window slowly: it stays where it is.
_Avoid_: release (the moment either happens)

**Park**:
A throw that would pass a screen edge ends against that edge, at a corner or one of three stops.
The window keeps its edge when gaps, bar, monitor or its own size change.
_Avoid_: snap (name of the plugin only), dock (docking is a parked window following its
workspace to another monitor)

**Carry**:
How far in time a throw takes a window: Short, Medium or Far, 0.18, 0.30 or 0.45 s of release
speed.
_Avoid_: momentum, distance

**Release speed**:
The pointer's speed over the last 70 ms before the button came up, so a pause before letting go
reads as slow.
_Avoid_: velocity (the spring's own speed), fling speed

**Morph**:
A window that changes size holds its old frame until its app has drawn the new layout, then
moves to the new size showing that frame scaled (mars-resize).
_Avoid_: crossfade, animation (Hyprland's own)

**Band**:
A stripe of one flat colour across a frame's whole height. During a morph it alone is narrowed
or widened, so the rest of the frame stays sharp.
_Avoid_: strip (the empty strip Hyprland shows beside a new frame)

**Dent**:
The click effect: the content under the cursor bends inward and eases back in about 0.3 s
(mars-press, experimental). Settings > Pointer calls it "Press in where you click".
_Avoid_: ripple, press (the plugin's name)

**Drag report**:
The plugin mars-drag tells the shell when a drag between windows starts, moves and ends, and
which kinds of data it carries, so the shell can show its drag shelf. It changes nothing in the
drag.
_Avoid_: drag and drop (the act itself)

**Window buttons**:
Minimize, fill and close, shown in the top-right corner of the floating window (mars-float) or
placeholder card (mars-hyprskeleton) under the pointer while Super is held. The shade is the soft dark or light patch under them.
_Avoid_: title bar, titlebar buttons, window controls

**Half**, **Quarter**:
A floating window filling one side of the screen, or the top or bottom of a side (mars-float). Those
on a workspace share their lines, so resizing one resizes its neighbours. A half may be a third or
two thirds wide.
_Avoid_: snap (Hyprland's sticking to edges, Settings > Windows), tile (a tiled window), park

**Own place**:
Where a window sat, and how big, before it took a half or a quarter. It gets it back when it leaves.
_Avoid_: restore size, original

**Outline**:
The rounded frame that shows where a window would go before it does, at a screen edge or while
choosing.
_Avoid_: preview, ghost, highlight

**Choosing**:
Holding Super+Shift and pressing arrows to pick a half or a quarter in Floating; letting go applies it.
_Avoid_: snapping, swapping (what the same keys do to tiles)

**Placeholder card**:
The glass card that holds the slot where a launched app's window will open until the window
arrives (mars-hyprskeleton, reserved by mars-core at launch).
_Avoid_: skeleton (the plugin's name), splash

## Pointer

**Shake**:
Four quick back-and-forth strokes of the pointer, which grow the pointer so it can be found. It
settles back `hold` seconds after the last stroke, or at once on a click.
_Avoid_: wiggle, jiggle

**Stroke**:
Pointer motion between two turns of more than 120 degrees; the unit a shake is counted in.
_Avoid_: swipe (touchpad fingers), movement

**Pointer glide**:
When Hyprland moves the pointer for you, such as focusing a window from the overview, it travels
there in 90 ms instead of jumping (mars-glide). Focus still changes at once.
_Avoid_: warp (the jump it replaces), glide alone (mars-shell's motion word)

**Caret**:
The blinking mark where typed text goes in the focused text field. Two parts carry the name:
the plugin (mars-caret.so) only reports the caret's position so a panel can open beside it,
and the input-method program (mars-caret) commits typed text and the underlined preedit text
into the field, as mars-dictate does.
_Avoid_: cursor (the pointer is mars-shell's Pointer), text cursor

## Glass

**Glass lens**:
What mars-glass draws in place of Hyprland's plain blurred backdrop: the blurred backdrop with a
bend, a darkening and a rim.
_Avoid_: lens alone (mars-shell's Lens reads the screen), blur (Hyprland's own, kept under
it), effect, refraction

**Bend**:
The convex bevel at a glass surface's rounded edge, up to 44 px wide, where the backdrop is
pulled in so sharp content looks compressed into the rim.
_Avoid_: refraction, distortion, bevel

**Rim**:
The thin crisp light along a glass surface's edge, bright at the top left.
_Avoid_: border, edge light, highlight

**Darken**:
Squeezing the backdrop's brightness into a lower range while raising its colour, so glass gets
darker without turning grey.
_Avoid_: dim (Hyprland's dim is another effect), tint

**Panel set**:
The `panel_bend`, `panel_rim`, `panel_darken` options, for layer surfaces such as the bar and
panels; the plain ones are the windows set.
_Avoid_: layer set

**Card** (glass):
One rounded box inside a surface's blur region. A surface that asks for background blur in a
region gets one lens per card instead of one over its whole, mostly invisible, area.
_Avoid_: panel (a whole surface), region

**Solid**, **Frosted**, **Clear**, **Custom**:
The window glass choices of Settings > Windows > Glass, owned here with the glass they set.
Solid is an opaque window with no glass; Frosted is the default, a blurred backdrop showing
through; Clear lets much more of the backdrop show through a focused window; Custom is the
sliders, chosen when any of them is moved by hand. Panels and the bar have the same four plus
**Follow windows**, which uses whatever the windows have.
_Avoid_: transparent, opaque

## Keys

**Copilot key**:
The laptop key whose firmware sends a fixed sequence of keys, modifiers then a trigger
(Super+Shift+F23), instead of a key of its own. A **holding** key keeps the sequence down while
the key is; other firmware sends the press and the release at once. Settings gives it to
Dictation, Right Ctrl, Super or Super+Shift; mars-copilot makes it the last three.
_Avoid_: AI key, F23 (only its trigger)

**Key record**:
What the Copilot key sends on this machine: the keyboard, the sequence, whether it holds and the
largest gap inside it, and what the key is for until Settings says otherwise (the installer's
call: Right Ctrl where dictation can't run). `$XDG_STATE_HOME/mars/copilot-key.json`.
_Avoid_: profile, map

**Key watch**:
Listening to the keys for the Copilot key and the number pad, which only show themselves when
pressed (`key-watch.lua`): while Settings shows the keyboard, or, on a machine without a key record,
for the one press after a dictation.
_Avoid_: key logger, listener

**Hold back**:
Keeping a key of the sequence from Hyprland for a few milliseconds, until the rest shows whether
it is the Copilot key (then it is dropped) or a key of its own (then it goes on, in order).
_Avoid_: take back (a key that went on is never undone), buffer, delay

**One-shot**:
What a non-holding Copilot key is as a modifier: down from its tap until the next non-modifier
key or mouse button is let go, or 5 s pass without either. A second tap takes it back.
_Avoid_: sticky, latch (xkb's own words for its own feature)
