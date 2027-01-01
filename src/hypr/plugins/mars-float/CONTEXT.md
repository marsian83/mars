# mars-float: context for agents

What it does for people: `README.md`. This file holds what the code can't show. Hyprland
0.57.2 (headers in `/usr/include/hyprland/src`). The Settings side sets `workspaces` and the
window rule `mars-floating-layout` in `hypr/.config/hypr/window-choices.lua`. Repo rules: root
`AGENTS.md` ("Built things").

## The switch

- The only thing registered while `workspaces` is empty is a `config.props_refreshed`
  listener. Hyprland has no per-value change callback; a reload ends in
  `scheduleRefresh(REFRESH_ALL)` and every `hl.config` at run time in `scheduleRefresh(bits)`
  (even with no bits), and both emit `props_refreshed` from a `doLater`, between frames, so
  windows can be changed there.
- Hyprland loads plugins after the config has run and then runs it again; the option exists
  only on that second pass, so the first `props_refreshed` after load is where it turns on.
- Every listener lives in `g_listening`; turning off resets it and takes back its timer.
  Work put off until Hyprland finishes a change runs from that 0 ms `CEventLoopTimer`, not a
  `doLater`: the idle handler moves its functions out before running them, so one queued in
  the same batch as a config reload that unloads the plugin would run after `dlclose`, while
  the timer loop skips a timer its owner has let go. A listener is never destroyed from inside a signal: after an error the
  listeners stay and return at once (`g_broken`) until unload.

## Hyprland facts the code relies on

- **xdg `set_minimized` and X11 iconify never reach the event bus.** Both arrive as the
  backend's `m_events.stateRequest` with `.minimized` set, and `CWindow::onUpdateState`
  handles only fullscreen and maximize. Only `wlr-foreign-toplevel` emits
  `Event::bus()->m_events.window.minimize`. So each window gets its own `stateRequest`
  listener while the plugin is on (no function hook). X11 sends `.minimized = false` when an
  app restores itself; Wayland has no unset.
- **`CWindow::setHidden(true)` does not drop keyboard focus.** It calls
  `focusState()->window().reset()` on a temporary copy. Hiding the focused window therefore
  has to focus another one (or nothing) by hand.
- **Hidden is a real state outside groups.** `CDefaultFloatingAlgorithm::newTarget` hides a
  window with an invalid geometry the same way. A hidden window is skipped by the renderer,
  hit tests and `getFirstWindow`, still counts in `getWindowCount()` (so its workspace is
  not destroyed), and is suspended (`setSuspended`). Hyprland itself un-hides windows on a
  pixel resize action, `setprop min_size/max_size`, an X11 configure request and a floating
  algorithm swap; the plugin then still lists the window as minimized until it is focused,
  and announces `,0` at that point.
- **A fullscreen app isn't told that its window is minimized.** Hyprland holds two modes per window,
  what it does (`internal`) and what the app was told (`client`), and a normal change syncs them.
  `FULLSCREEN_MUTATION_TRANSFER` changes only the first (`unfill`, for fullscreen). The client mode
  lives with the workspace's floating or tiled half and stays behind there, the app untold, when the
  window leaves it, so what was there is kept in the record. Hyprland ignores the app's own
  fullscreen requests meanwhile (`holdRequests`): one asking again would fill the hidden window and
  so bring it back. Its leaving fullscreen is heard on its `stateRequest` instead. Every way back that
  doesn't fill the window again tells the app itself (`tellNotFullscreen`), or it would sit in a
  normal window thinking it is fullscreen; in the transfer context, since a normal change unfills
  whatever else is filled on a workspace that has just left Floating.
- **Focusing a hidden window works.** `rawWindowFocus` does not check `isHidden()`, so a
  workspace switch can land focus on a minimized window (its `getLastFocusedWindow`), and
  `getNextCandidate`'s history can pick one on unmap. Those reasons
  (`INCIDENTAL_FOCUS` in `minimize.cpp`) move focus off again a moment later instead of
  restoring. `FOCUS_REASON_DESKTOP_STATE_CHANGE` is among them: activation uses it, but so
  do `swapactiveworkspaces`, algorithm updates and groups. Activation (`xdg-activation`,
  foreign-toplevel `activate`, through `CWindow::activate`) first marks the window urgent,
  and `window.urgent` notes it, so the focus that follows restores whatever its reason (on
  another workspace it arrives as `WORKSPACE_CHANGE`); with `misc:focus_on_activate` off
  the window is only marked urgent and stays minimized until focused.
- **A window that unmaps keeps its `CWindow`.** An app hiding to its tray and mapping again
  reuses it, and `mapWindow` never clears `m_hidden`. Unhiding at close would play its close
  fade on screen (the renderer only skips hidden windows), so a minimized window that closes
  is kept in `g_closedHidden` and unhidden when it maps again, or when the plugin turns off. Grouped windows and swallow parties can't be minimized: Hyprland hides those
  itself, and the plugin never unhides a grouped one.
- **`window.open` fires inside `mapWindow`**, after `newTarget` placed it (floating
  algorithm: centred at its committed size) and before `applyAnimateIn` reads the goal box.
  Setting the box there with `g_layoutManager->setTargetGeom` makes the window appear at
  that spot with its open animation. The workspace a window opens on may not have emitted
  `createdLate` yet (`ready()` runs at the end of `mapWindow`), so `modeOf` falls back to
  what the option chooses for a workspace it has no entry for.
- **The rule can't match before a window is mapped.** The first configure is sent on the
  initial commit, when the window has no workspace yet, so the rule's `workspace = "s[false]"`
  fails and Hyprland predicts a tile's size: the whole work area on an empty workspace. The rule
  keeps that match (without it, special workspaces would float too). Instead `expectFloating` sets
  the target floating at `window.create`, which Hyprland reads as "let the app choose".
  `mapWindow` never sets it back, so `confirmFloating` does at `window.openEarly` (the workspace
  is settled, the layout has not seen the window) when the window turned out to tile;
  `static_.floating` says there whether a rule floated it, exec rules included. X11 windows bring
  their own size and are left alone.
- **Two orders decide what is in front of a fullscreen or maximized window.** The renderer
  draws it, then every floating window with `allowedOverFullscreen`; the hit test goes by the
  window list alone, the filled window included. `fullWindowFocus` and `raise` set the flag, only
  filling clears it, so raising the filled window put it first for clicks and left it drawn last.
  `restack()` makes the flag follow the list: an allowed window below the filled one goes under
  it. The focused window, dialogs of the filled one and `dim_around` windows are raised instead,
  even without the flag (filling clears it, and `rawWindowFocus`, which switches a group's tab,
  never sets it). It runs a moment later (`later()`), after Hyprland has handled the change.
  A filled window behind the front one is never raised by it, unless it is the one in use.
- **`FOCUS_REASON_CLICK` is not a click.** Every `refocus()` passes it: a menu closing, the screen
  unlocking, a swipe ending, a panel going away. A click is the plugin's own hit test at the
  button press, touch or pen tip (`stackPressed`), which also covers what Hyprland's raise
  misses: a press on a subsurface, and every touch. Of the reasons only `WENT_TO` counts as
  going to a window; `KEYBIND` is also what a fallback focus after a close or a move passes.
- **What a new window could hide** (`showingParts`) is read from the window list, back to front.
  Pinned windows are drawn above it whatever the list says, so they only cover. A window under a
  filled one (`isBlockedByFullscreen`) is not drawn, though the list can still have it above.
- **A window moved to a workspace is not raised there**, so `stackArrived` does it.
- **`window.moveToWorkspace` fires mid-move** and `window.fullscreen` mid-change; both are
  handled a moment later (`later()`), as is the drag end.
- **Any key ends a drag**, so letting go of Super first does, before the button is up. The drag
  controller's `ended` says nothing about what was dragged; its `motion` is where that is noted.
- **A tiled target's `position()` includes the gaps**; a floating target's box is the
  window's own box. Floating in place uses the window's goal box, never the tiled target's.
- **Floating one window of a group floats the group.** Claims are taken per layout target,
  every member tagged first.
- **Exec rules are gone by `window.open`** (`readStaticRules` unregisters them), so a window
  launched with `hl.exec_cmd` rules counts as layout-floated and is placed by the plugin.
  The own-rule check reads the other rules with `CWindowRule::matches(w, false)`, which has
  no side effects, and skips the rule named `mars-floating-layout`.

- **Hyprland never keeps a floating window on screen.** A workspace changing monitor moves its
  windows by the difference between the monitors' positions, and a mode or scale change moves none.
  What it does to the box differs by path, so `screens.cpp` reads each kind of window where it is right:
  - The layout keeps its own box per target (`lastBox`), which unfilling and `recenter()` put back.
    Placing, moving and resizing a window update it; a monitor or workspace moving does not. So `fit()`
    sets the geometry even where nothing moves, and a filled window's box is read against the screen
    it was last fitted to.
  - A group is shifted once per tab, so its place is read from `lastBox` too.
  - Hidden windows are skipped by some paths and shifted by others: a minimized window's spot is kept
    relative to its screen (`spot`).
  - A window sent to another monitor has its place converted twice (`moveWindowToWorkspace`, then
    `movedTarget`), which goes wrong when it sat further out than the new monitor's edge. So `spot`
    is read at `window.moveToWorkspace`, which fires before either (and after a filled window is
    unfilled), and dropped if something placed the window since.
- **The dock reserves its room on the focused monitor**, so the usable area changes every time
  focus crosses. Only a change of the monitor's size moves windows (both sizes are compared with
  the same edges taken off); a grown reserve only moves a window already pulled in, or still at its `tile`: going into Floating
  is what brings the dock, so it takes its room a moment after the tiles floated.
  Hyprland announces no change of a reserve, so `layer.opened` stands in for it: the shell's dock
  opens anew on every screen it moves to.

## Several filled windows (`filled.cpp`)

- **The window list is the only record.** The last filled window in it is the front one; every other
  filled one is a covered window that happens to be maximized: flag off, input blocked, fullscreen
  alpha 0. Its mode in Hyprland's handler and its xdg state stay, so the app is told the truth.
- **Hyprland's floating fullscreen handler already holds several** (`m_fsTargets`, by target), and
  moving a window between workspaces relies on that. Four functions assume one, and are hooked:
  - `setFullscreenMode`: `setWindowFullscreenModeInternal` unfills the covering window through it, and
    `mapWindow` does too, before a window opening filled fills itself (between `window.open` and
    `window.openLate`). Those calls (mode NONE, no client mode, for another window than the one
    filling or opening, which isn't filled yet) are dropped. The transfer context can't stand in for this: it
    also changes how the client's own mode is synced. The window in use is raised before it fills,
    since the first look at the list decides who is in front; one filling out of use stays where it
    is, and the window in use is raised over it if it would be covered.
  - `getFullscreen`: answers in hash order. Hooked, it answers the front one, hidden windows (a
    swallowed one) skipped. Everything in Hyprland that asks what covers a workspace goes through it.
  - `syncTargetSizeAndPosition`: keeps one filled window at its size when the bar, scale or monitor
    changes; hooked, all of them. The compiler inlines `getFullscreen` into it, so it needs its own.
  - `setNoMembersAboveFullscreen`: takes the flag from every window that isn't filled, which would
    put a window being restored under the next filled one and drop its focus. Hooked, the flag
    follows the list.
- **A change of front by raising tells Hyprland nothing.** `showFront()` compares with the last
  front one and does what filling does: layers and alphas (`setFullscreenFadeAnimation`, always
  IN; Hyprland's own OUT after an unfill shows everything, so it runs after that too), the scanout
  tranche, VRR, `on_workspace` rules, idle inhibitors, damage. Direct scanout, tearing and HDR are
  worked out each frame from the front window.
- **`LAYER_FLAG_ABOVE_FULLSCREEN`** is set on a layer that opens over a fullscreen window and only
  cleared when a window fills, so `showFront()` clears it when a fullscreen one comes forward.
- **No wallpaper between two filled windows.** One coming forward is opaque at once (its alpha was
  0). One that is growing, fading in or pulled by the fullscreen gesture keeps the next one down at
  alpha 1, input blocked, until it covers its box (`g_covered`).
- **Tiled filled windows are floated filled.** They live in the tiled handlers, which always count as
  under a floating one, so one could never come in front. `restoreFilled` and `fillInFront` unfill
  them, float them from their tile and fill them again within one event.
- **After an error** three hooks only call the original; `getFullscreen` goes on answering the front
  one, for the moment until the others are unfilled. Hooks are never taken out from inside a hook:
  `m_original` would be gone.
- `g_modes` is changed before a workspace leaves Floating, so what `keepFrontOnly` unfills there takes
  Hyprland's own path.

## Halves and quarters (`halves.cpp`, `edge_wish.cpp`, `edge_drag.cpp`, `chooser.cpp`)

- **A half is a floating window with a record** (`g_held`), never a tile or a fullscreen mode.
  Whether it still is one is asked, not announced: a window no longer at the box it was given (within
  a pixel, 32 px for an app that rounds its size) was moved, and `dropMoved()` lets it go. A resize
  keeps it when an inner edge moved, whatever else did: Super and the right button pull a corner. A box
  Hyprland changed itself (another workspace or screen, tabs made or undone) is marked `carried`
  first, until the window is laid out again.
- **The lines belong to the workspace** (`g_splits`), so a quarter and the half beside it always meet.
  A window that can't be as narrow as its share moves the line for both, if the other can spare it.
- **The area is `workArea(true)`**, the one a maximized window gets (`float_gaps`), so a half's outer
  edges are where a maximized window's are.
- **A record is kept by layout target**, so it is the group's while a window is in tabs. Making or
  undoing tabs swaps the target: `findAgain()` follows the window that was in front.
- **Taking a window out of its half rewrites the drag.** Hyprland works out every move from the box and
  the grab at the drag's start, so `takeOut()` sets those to the window's own size, the grab at the
  same share of the width.
- **Any key ends a drag**, but the key event arrives first: Escape is noted (`dismissed`) and the
  release that follows gives no half.
- **The chooser's own arrow reaches `onKey` before its shortcut.** So another key ends choosing from a
  0 ms timer, which the shortcut's `press()` calls off.

## Aiming a dock icon (`aim.cpp`, `held_layer.cpp`)

- The shell can't do this itself: a layer surface is told where the pointer is only inside its own
  screen, and knows no window, half or usable area. So it says when an icon leaves the dock
  (`aim(true)`), and core asks for the answer (`aimed()`) once the icon is let go.
- **The place is read at the button's release**, in `onButton`, not when core asks: by then the pointer
  has moved on. `aimed()` while still aiming answers nothing. That is what makes a drag Hyprland cut
  short (below) come to nothing instead of opening an app.
- **Hyprland keeps a held button on its surface only while `focusState()->surface()` is set.** With no
  window on the workspace it isn't, so the dock got no more motion as soon as the pointer left it.
  `held_layer` gives the pressed layer the focus state's surface (`rawSurfaceFocus`; the dock
  takes no keys) until that button is up, and again whenever something clears it. It does so for any
  layer, since it can't know which one a drag starts on.
- **A layer that closes while a surface without keyboard has the focus makes Hyprland release every
  button** (`refocusLastWindow`), which a client takes for a drop: an icon's name bubble fading out was
  enough. `layer.closed` comes before that, so the held layer is put down there and taken up again
  at the next motion.
- **A window put in a place** (`put_in_place.cpp`) comes out of whatever it was in first: minimized,
  maximized, fullscreen or tiled. A minimized one would otherwise fill the screen again a moment later.
- **A window opened into a part** arrives with the tag `mars-opens-in:PART:0,0,W,H` that
  mars-hyprskeleton gives it, W and H being the size it would have had (mars-hyprskeleton takes it off
  again). `placeOpened` records that size as the window's own, or dragging it out would leave it the size of the half.

## Outlines (`outline.cpp`)

- Each side is its own spring, with the shell's feels for a strip of choices' thumb: the side in the
  direction of travel runs on `LEAP`, the opposite one on `GATHER`, an axis that doesn't travel on
  `LEAP`. The bar's `LEAD` and `TRAIL` suit a pill: across half a screen the back edge took half a
  second. The sides pass their goal (about 13 and 41 px on a 900 px way). A new aim keeps place and
  speed.
- The one of a drag is drawn right before the dragged window, so it lies under it and over the rest;
  the chooser's are over every window.
- It doesn't cross to another screen: the old one goes, and a new one starts at its edge there.
- Reduced motion takes the travel away; it still fades.
- The damage each frame covers everything between where a side was and where it goes: an outline that
  starts off the screen would otherwise never be asked to draw.

## State

- `g_modes` (`modes.hpp`): one `SWorkspaceMode` per workspace seen, keyed by the workspace
  object (renames and id changes keep it); `transition()` is the only place a mode changes,
  and it records the new mode before acting so events raised while acting see it.
- The tag `mars-float-floated` is the record of what Floating floated: it lives on the
  window, follows it between workspaces and survives a plugin reload.
- `g_stepped` (`placement.cpp`): windows opened a step or more off their own spot, with the box they
  got. While the box is the same, closing one stores nothing, so an app's spot doesn't creep. Not
  kept across a plugin reload: a window stepped before it stores its spot as any other.
- `g_seen` (`screens.cpp`): the screen each floating window or group (by layout target) was last placed on, and for one that was
  pulled in, its `home` (box and screen size) and where it was pushed to. Every later screen is worked
  out from the home, never from the pushed spot, so any number of changes ends where it began. A
  window is still "where it was pushed" within 1 px of place and 32 px of size (apps round their
  size to a grid). A half keeps this record, and the box it had before is what counts then: that box
  goes home once the screen has the room. `tile` is the box a window kept from its tile; it counts as
  long as the window is still there. Not kept across a plugin reload.
- Remembered spots are kept only for tagged windows, so dialogs, which share their app's
  class, never overwrite the main window's spot.

## Minimize motion (`motion.cpp`)

- **Drawing only.** Moving `m_realSize` (what `popin` does) would send the app a configure;
  instead the window is drawn scaled and moved by a pass element that prepends
  `RMOD_TYPE_SCALE` + `RMOD_TYPE_TRANSLATE` to the context's `renderModif` at
  `RENDER_PRE_WINDOW`, and a second one puts the old modifier back at `RENDER_POST_WINDOW`
  (the same pair mars-fling2snap's lift uses). The scale element disables pass simplification,
  so nothing under the shrunken window is culled by its real box. Snapshots and non-normal
  render modes are drawn untouched.
- **Springs, from the shell's feels.** The pose (scale and travel toward the icon) is one
  progress value, 0 at home and 1 at the icon, stepped every frame with hyprutils'
  `advanceSpring` on `mars_hypr::springCurve` (as mars-fling2snap's lift), so a reversal keeps
  where the window is drawn and how fast it moves. Leaving uses `LEAVE`; arriving uses `ENTER`'s
  response, critically damped: a whole window passing its size and settling back reads as a
  wobble, so it lands without overshoot.
  The window's own fade (`WINDOW_ALPHA_FADE`) runs on a critically damped spring through
  `registerSpring` / `springConfig` / `startSpring` (`spring:mars_float_leave` on `LEAVE`,
  `spring:mars_float_arrive` on `FADE`), never underdamped: the renderer doesn't clamp alpha, so an
  overshooting fade would brighten the window. The feels come from `src/mars-shell/ui/feels.json`
  at build time (`../shared/feels.mk`, `feels.hpp` gitignored). The animation tree can't take a
  node from a plugin (reset on every reload), so `animations:enabled` and the `windowsOut` /
  `windowsIn` nodes' `enabled` only decide whether to animate at all. `no_anim` windows end in
  one tick (Hyprland warps them).
- **When it ends.** A leave ends with its fade (the window is invisible by then, the pose may
  still be a hair short of the icon). An arrival ends once its fade has ended and its pose is at
  rest; while only the pose moves, `RENDER_POST` damages its drawn box so frames keep coming.
- **Ownership.** The end callback is the functor `SMotionEnded`, cleared only when it is still
  ours (`m_fEndCallback` through `SReach`); the config is put back to the tree's `fadeIn` only
  while it is still our copy. A leave's end is finished from the 0 ms `later()` timer
  (`eLater::LEFT`), never inside the animation tick. A var whose config someone else replaced is
  "lost": a leaving one is hidden at the next `later()`, an arriving one is dropped.
- **Input.** A leaving window gets its own `IFocusable` block bit (`1 << 7`), which every hit
  test and focus cycle honours; explicit focus (`fullWindowFocus`) does not check it, so the
  dock or an activation can still restore it mid-leave. Focus moves to the next window before
  the bit is set (`onInputBlockStateUpdated` would otherwise focus nothing).
- **Close mid-motion.** `window.close` fires before Hyprland's snapshot and `animateOut`: a
  leaving window is hidden there and kept in `g_closedHidden` like a minimized one; an arriving
  one only loses its transform (its close fade plays at full size from the current alpha).
- **Damage.** `AVARDAMAGE_ENTIRE` on the fade covers the window's real box; `render.pre`
  damages the old and new drawn box on every monitor (the icon can be outside the real box).
  The render listeners and a 0 ms sweep timer exist only while some window moves.
- **Restores that don't animate:** a workspace leaving Floating, a move to a tiled workspace,
  the option emptied, an error, unload. `stopEveryMotion()` runs first in
  `restoreEveryMinimized()`.

## Window buttons (`window_buttons.cpp`)

How they look, follow the pointer and take a press is `../shared/mars_hypr/window_buttons/`
(`../shared/CONTEXT.md`, "Window buttons"). Here is only what is about a window.

- **Popups are drawn before `RENDER_POST_WINDOW`**, so the buttons would cover a menu: a window
  with one over its corner takes none.
