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

## State

- `g_modes` (`modes.hpp`): one `SWorkspaceMode` per workspace seen, keyed by the workspace
  object (renames and id changes keep it); `transition()` is the only place a mode changes,
  and it records the new mode before acting so events raised while acting see it.
- The tag `mars-float-floated` is the record of what Floating floated: it lives on the
  window, follows it between workspaces and survives a plugin reload.
- Remembered spots are kept only for tagged windows, so dialogs, which share their app's
  class, never overwrite the main window's spot.
