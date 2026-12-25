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
  handled a moment later (`later()`), as is the drag end (a button release is seen before
  Hyprland ends the drag).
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
  the same edges taken off); a grown reserve only moves a window already pulled in.
  Hyprland announces no change of a reserve, so `layer.opened` stands in for it: the shell's dock
  opens anew on every screen it moves to.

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
  size to a grid). Not kept across a plugin reload.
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

## Window buttons (`controls/`)

- **Super is read by its key symbol**, on every keyboard: `input.keyboard.key` fires before
  Hyprland updates the modifiers. The modifiers are read when the 200 ms timer fires, so
  Super with another modifier already down shows nothing.
- **Claiming the pointer.** Hyprland emits `input.mouse.button` and `input.mouse.move` before
  its binds, its drags and the app, so cancelling them there is enough: SUPER + left drag works
  everywhere but on a button. Cancelled motion leaves the app's hover stale;
  `simulateMouseMovement()` refreshes it once the buttons let go of the pointer, always from the
  0 ms `nudge` timer, since that can happen while a frame is drawn.
- **The plugin sees the pointer before the lock screen does.** Cancelling it there would hand a
  locked desktop's buttons to anyone, so `windowUnder` asks `g_pSessionLockManager`.
  `InputManager::isLocked()` is something else: an app holding the pointer (a game).
- **Pointing at a button takes pointer focus from the app.** Otherwise the app, still thinking
  itself hovered, could open a tooltip whose popup (`CPopup::onMap` simulates a pointer move)
  lands on the corner and takes the buttons away under the click.
- **The cursor** is set as `CURSOR_OVERRIDE_SPECIAL_ACTION`, which outranks the resize cursor
  Hyprland sets over a window's edge.
- **Popups are drawn before `RENDER_POST_WINDOW`**, so the buttons would cover a menu: a window
  with one over its corner takes none.
- **Not an `IHyprWindowDecoration`**: adding one recalculates the window's layout, and
  Hyprland keeps raw pointers to every decoration. A pass element at `RENDER_POST_WINDOW` costs
  neither.
- **Light or dark** is measured on the GPU and never read back: a one-pixel framebuffer gets
  the corner's mean brightness, thresholded, the first time the buttons draw, and the buttons'
  shader reads that pixel. It is kept until they have faded, so a page that changes under them
  doesn't flip them. Framebuffer pixels are already in the monitor's rotated space, y down, so a
  box in monitor pixels is a texture coordinate as it is, on rotated screens too.
- **Sizes live in `buttons.hpp`** and reach the shader as `#define`s, so what is drawn and what
  is clicked agree.
- **Filling goes through `setFilled`**, not layout-aware: Hyprland's default fullscreen handler,
  the only one a floating window gets, doesn't layer, so filling one window unfills the last.
- **Destroying.** A `CCorner` is never destroyed from its own animation's callback: it asks for
  the 0 ms sweep timer in `corners.cpp`, which also drops the render listener with the last corner.
- **`libeis-1.0` in the Makefile** is only for a header `InputCapture.hpp` includes; Hyprland
  depends on it.
