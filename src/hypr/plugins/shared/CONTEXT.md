# Shared plugin code: context for agents

Code more than one Hyprland plugin here uses. It has no Makefile, so `mars-hypr-plugins` never
builds it on its own: each plugin compiles the headers into its own `.so`.

## The visibility rule

Every plugin is built with default symbol visibility (`mars-press/Makefile` says why:
`-fvisibility=hidden` gives a plugin null copies of Hyprland's inline globals). All plugins share
Hyprland's process, so an inline function compiled into two plugins under the same name is
resolved by the dynamic linker to one plugin's copy, and unloading that plugin would leave the
other calling unmapped code. So every header here:

1. includes the Hyprland and std headers it needs first,
2. then `#pragma GCC visibility push(hidden)`, `namespace mars_hypr { ... }`, `#pragma GCC visibility pop`,
3. is header-only (inline functions and templates; no `.cpp`), and declares nothing of Hyprland's
   inside the pragma.

## The shell uses the std-only headers

`spring_shape.hpp`, `throw.hpp`, `release_speed.hpp` and `pinch.hpp` include nothing of
Hyprland's. The shell's `Throw` (`src/mars-shell/ui/src/motion`) compiles the first three in, so a
thrown Now Playing card and a thrown window land and move by one rule; its `CardGrid`,
`PinchState` and `PinchMath` (`src/mars-shell/ui/src/overview`) compile `pinch.hpp`, so the overview's cards and
the plugin's shrinking desktop sit at the same rectangles on every frame. Keep them free of
Hyprland and hyprutils headers.

## A failed init

Hyprland unloads a plugin whose `PLUGIN_INIT` throws without calling `PLUGIN_EXIT`. Hooks,
listeners and `doLaterLock`s go by themselves, but a timer given to `addTimer` stays in the event
loop, which then drops it through the unmapped plugin and crashes. So `addTimer` comes after the
last thing in init that can throw, or a `catch` removes it. `createHook` always throws once
pacman has replaced Hyprland's file under the running session. `rig/failed-load` loads built
plugins in that state.

## Using it

A plugin's Makefile adds `-I../shared` to `CXXFLAGS` and
`SHARED := $(wildcard ../shared/mars_hypr/*.hpp ../shared/mars_hypr/*/*.hpp)` to the `.so`'s prerequisites, and its code
includes `"mars_hypr/<file>.hpp"` (the folder keeps them apart from a plugin's own `hooks.hpp` or
`spring.hpp`). Everything takes the plugin's `HANDLE` and its name (`"mars-swipe"`), which starts
every error message.

| File | Gives |
|---|---|
| `mars_hypr/version.hpp` | `requireSameHyprland(plugin)`: throws when built for another Hyprland |
| `mars_hypr/hooks.hpp` | `findExact` (one function whose name, demangled from its symbol, starts with `wanted`, so never a "virtual thunk to" it; throws when none or several), `createHook`, `hookOrThrow` (create and install, removed again on failure), `hookAll` (install a set; on failure remove all, false), `hookSet`/`unhookSet` (a set hooked in and out while the plugin runs: all in order or none, out last first; mars-copilot) |
| `mars_hypr/status.hpp` | For a plugin that can do something beyond being loaded (mars-glass: `drawing`): `add(handle, plugin, status)` registers `hl.plugin.mars_<name>.status()` (`pushed(L, {...})` builds its table of boolean fields), first thing after `requireSameHyprland`, so a failed registration leaves nothing to undo, and Hyprland drops it on unload; `announce(plugin)` posts `marsstatus>>mars-<name>` when a field changes. Load and unload need neither: mars-core lists loaded plugins through `hl.get_loaded_plugins()` and reads them again on the `configreloaded` Hyprland posts after both (`hypr.plugins`). Lua config asks `hl.get_loaded_plugins()` too |
| `mars_hypr/guard.hpp` | `guarded(where, fn, onError)`, and `turnOffAfterError(handle, plugin, broken, where, what, stop)`: the plugin's `disableAfterError` passes its own flag and stop |
| `mars_hypr/reach.hpp` | `SPrivate<Name, Member>` + `SReach<Private, &Class::m_member>`: a private member through `reach(Private{})` |
| `mars_hypr/spring_shape.hpp` | `SSpring` from `springOf(response, damping)`, `overshoot`, `capSpeed`; std only |
| `mars_hypr/spring_curve.hpp` | `springCurve(spring, span)` (hyprutils `SSpringCurve`, also for stepping a value per frame with `advanceSpring`); no private access, so any `.cpp` may include it |
| `mars_hypr/spring_config.hpp` | everything in `spring_curve.hpp`, plus `registerSpring(name, spring, span)`, `springConfig(values, curve)`, `springOn(node, name, spring)` (a spring that follows the on/off switch of one of Hyprland's animations); any `.cpp` may include it |
| `mars_hypr/spring.hpp` | everything in `spring_config.hpp`, plus `startSpring(var, from, goal, config, velocity)`; from one `.cpp` of a plugin (below) |
| `mars_hypr/frame_copy.hpp` | `copyFrame(ctx, copy, name)`: a copy of the frame as far as it is drawn, called from a pass element's `draw`; `readyToCopy` with the same arguments says beforehand whether it will work; mars-pinch's card, mars-swipe's fade |
| `mars_hypr/motion.hpp` | `addReducedMotion(handle, "plugin:mars_<name>:reduced_motion")` in init and `reducedMotion()`: Reduce motion for a plugin. Off by default, set by `hypr/motion.lua`, which may change it in the middle of a movement |
| `mars_hypr/icon_rect.hpp` | `iconRectOf("x,y,w,h")`: a dock icon's rect as core writes it for a plugin (`IconRect`'s `Display`, `core/daemon/src/util/icon_rect.rs`); mars-float's `targets`, mars-hyprskeleton's `from` |
| `mars_hypr/float_place.hpp` | where mars-float puts a new window of an app (`preferredBox`: remembered place from `float-places`, else the middle; `arrivalBox`: cascaded off the app's newest window (off the preferred place where that one is filled), then stepped until it hides none of `showingParts`, the parts of the workspace's windows that can be seen) and the file's path and line format; mars-hyprskeleton draws its floating card from the same rule |
| `mars_hypr/open_place.hpp` | `SOpenPlace` (`KIND x,y,w,h WORKSPACE`): where something let go is to open, a part, the whole screen (`whole`) or around a point (`here`), written by mars-float's `aimed`, passed on unread by core, read by mars-hyprskeleton's `reserve` and mars-float's `put`; and the tag `mars-opens-in:` by which the one tells the other what a window opens into |
| `mars_hypr/outer_gaps.hpp` | `outerGaps(ws)`: the gap between windows and the edge of the usable area on that workspace; mars-fling2snap's stops, `top_in_reach.hpp` |
| `mars_hypr/top_in_reach.hpp` | `topInReach(outer, ws)`: where a window or card let go by hand with its top behind the bar or the dock goes; mars-float, and mars-hyprskeleton for a card mars-float's window will take over |
| `mars_hypr/above_windows.hpp` | `aboveWindowsAt(pos)`: whether the lock screen, captured input or a layer above the windows (`coveredByLayer`) has the pointer there; mars-float's window buttons, mars-hyprskeleton's floating cards |
| `mars_hypr/floating_workspaces.hpp` | `readFloatingWorkspaces(text)`: mars-float's `workspaces` option read into the workspaces it names; mars-hyprskeleton asks it which cards take buttons |
| `mars_hypr/minimize_end.hpp` | `minimizeEnd(box, icon, screen)`: where a box goes when it is minimized; mars-float's windows, mars-hyprskeleton's cards |
| `mars_hypr/pass_elements.hpp` | what a pass element of a plugin needs: `drawsToScreen`, `monitorPixels`, `whileDrawing`, and `dropQueuedElements`, for unloading |
| `mars_hypr/window_buttons/` | the window buttons (below). A plugin includes `buttons.hpp` |
| `mars_hypr/throw.hpp` | `SVec`, `SRect`, `aim(thrown, velocity, area, params)` (drop, glide or park), `restFor(spot, size, area)`, `SAimParams` defaults, `THROW_OVERSHOOT_PX`; std only |
| `mars_hypr/release_speed.hpp` | `CReleaseSpeed`: pointer samples in, velocity at release out; std only |
| `mars_hypr/pinch.hpp` | pinching into the overview: `grid` (the cards), `camera` + `holdOffset` + `placed` (where a card is drawn), `zoomAt`/`gripAt`/`fadeAt` and `settle` (the state over time), `slotOf` (the active card), `SShared` + `publish`/`read` (the state file); std only |
| `test/throw_test.cpp` | `make -C ../mars-fling2snap test`: every branch of `aim()` and `restFor()`, and release speeds |
| `test/pinch_test.cpp` | `make -C ../mars-pinch test`: the grid against the shell's former `CardGrid`, zoom, grip and fade across every phase change, the hold at both ends, the state's round trip, `slotOf` against core's list |
| `feels.py` | `python3 -I ../shared/feels.py FEELS_JSON NAME...` prints a header of the shell's feels (`src/mars-shell/ui/feels.json`): `struct SFeel {response, damping}`, then `SFeel FEEL_<NAME>` for a spring, `double <NAME>` for a number; include it inside the plugin's namespace. A plugin's Makefile sets `FEEL_NAMES` and includes `feels.mk` |
| `rig/` | a private headless Hyprland that loads the plugins named on its command line, test clients (foot) and a scripted virtual pointer (`rig/README.md`) |

## Window buttons (`window_buttons/`)

Close, fill and minimize in the corner of whatever is under the pointer while Super is held.
mars-float shows them on windows, mars-hyprskeleton on launch cards. The parts, each on those before it:

- `layout.hpp`: the buttons, their sizes, and which one is at a spot.
- `holder.hpp`: `IHolder`, the thing that shows them: its `face` now (nothing while it takes none) and
  what a press does.
- `host.hpp`: `SHost`, the plugin: its springs, its guard, the holder at a spot (`under`), and
  `drawing(on)` when the first corner comes up and the last one is gone, for a plugin that listens to
  rendering only while there is something to draw.
- `shader.hpp`, `paint.hpp`: drawing one corner.
- `corner.hpp`, `corners.hpp`: one holder's buttons and their fades; every one on screen.
- `buttons.hpp`: `CButtons`, the state: Super held, which holder, which button. The plugin passes every
  key, button and motion on, and calls `queue` right after it has drawn a holder.

Two plugins run this at once, each for its own holders. They agree because each asks what is on top at a
spot: under a floating card Hyprland's `windowAt` answers no window, so mars-float has no holder there.

- **Super is read by its key symbol**, on every keyboard: `input.keyboard.key` fires before
  Hyprland updates the modifiers. The modifiers are read when the 200 ms timer fires, so
  Super with another modifier already down shows nothing.
- **Claiming the pointer.** Hyprland emits `input.mouse.button` and `input.mouse.move` before
  its binds, its drags and the app, so cancelling them there is enough: SUPER + left drag works
  everywhere but on a button. Cancelled motion leaves the app's hover stale;
  `simulateMouseMovement()` refreshes it once the buttons let go of the pointer, always from the
  0 ms `nudge` timer, since that can happen while a frame is drawn.
- **The plugin sees the pointer before the lock screen does.** Cancelling it there would hand a
  locked desktop's buttons to anyone, so what a plugin gives as `under` asks
  `aboveWindowsAt`, which knows the lock screen.
  `InputManager::isLocked()` is something else: an app holding the pointer (a game).
- **Pointing at a button takes pointer focus from the app.** Otherwise the app, still thinking
  itself hovered, could open a tooltip whose popup (`CPopup::onMap` simulates a pointer move)
  lands on the corner and takes the buttons away under the click.
- **The cursor** is set as `CURSOR_OVERRIDE_SPECIAL_ACTION`, which outranks the resize cursor
  Hyprland sets over a window's edge. It is set again on every motion over a button: the other
  plugin's buttons take the same override back when the pointer goes straight from one to the other.
- **Not an `IHyprWindowDecoration`**: adding one recalculates the window's layout, and
  Hyprland keeps raw pointers to every decoration. A pass element at `RENDER_POST_WINDOW` costs
  neither.
- **Light or dark** is measured on the GPU and never read back: a one-pixel framebuffer gets
  the corner's mean brightness, thresholded, the first time the buttons draw, and the buttons'
  shader reads that pixel. It is kept until they have faded, so a page that changes under them
  doesn't flip them. Framebuffer pixels are already in the monitor's rotated space, y down, so a
  box in monitor pixels is a texture coordinate as it is, on rotated screens too.
- **Sizes live in `layout.hpp`** and reach the shader as `#define`s, so what is drawn and what
  is clicked agree.
- **Destroying.** A `CCorner` is never destroyed from its own animation's callback: it asks for
  the 0 ms sweep timer in `corners.hpp`, which also drops the render listener with the last corner.
- **`libeis-1.0` in the Makefile** is only for a header `InputCapture.hpp` includes; Hyprland
  depends on it.

## What mars-float and mars-hyprskeleton tell each other

Neither calls into the other. All of it, for when one of them changes:

- mars-hyprskeleton reads mars-float's `workspaces` option (`floating_workspaces.hpp`) and its file of
  remembered places (`float_place.hpp`), to draw a card where the window will be put.
- A window whose card was moved or resized opens with the tag `PLACED_BY_HAND_TAG`
  (`float_place.hpp`), and mars-float leaves its place alone. Both keep its top in reach (`top_in_reach.hpp`), so the window stays where the card was.
- A window whose card was minimized gets Hyprland's own `window.minimize` event as it opens, which
  mars-float answers as it does a taskbar's request.
- The place an app was let go over out of the dock is a line of text from mars-float (`open_place.hpp`), which
  core hands to mars-hyprskeleton's `reserve()`. The window then opens with the tag `mars-opens-in:`
  (same file), and mars-float gives it that half or quarter.
- A window in a half or a quarter carries the tag `HALF_TAG` (`float_place.hpp`). A new window of its app
  steps from where the app's windows go, not from the half, card and window alike. mars-fling2snap
  reads it too: a drag that ends in a half is not a throw.

## Pinching into the overview (`pinch.hpp`)

mars-pinch draws the start of the pinch and the shell's overview takes over, so both place the
current card, follow the fingers and settle by these functions.

- The camera: zoom 0 is the screen, 1 the grid. `lens` is how much the grid is magnified and
  `shift` where it sits; every card is drawn at `slot * lens + shift`, plus the fingers' hold. The
  shell's `OverviewStage.placed` is the same formula.
- The hold: the whole grid shrinks around where the fingers came down and follows them as they
  move, instead of along the camera. `slotWeight` takes it home: the card stays under the
  fingers for the first fifth of the zoom, then moves into its slot, faster near the end.
  `fadeAt` is 1 except while closing, where it falls with the zoom, so a pinch let go of short
  of opening lands back on the screen exactly.
- `zoomAt`: the fingers' value while held; otherwise an ease-out quart from where they let go
  (`OPENING` and `SPREAD_REOPEN` go to 1, `CLOSING` and `SPREAD_ENTER` to 0), the same ease the
  shell's `Zoom` runs.
- `gripAt`: while held the lower rows are raised (1). From a release on they come down on the
  PAGE spring (critically damped), starting from `gripFrom`, the grip at that release, so no
  phase change makes it jump. `OPEN` keeps the `OPENING` release time; an `OPEN` the shell never
  claims closes with `settle`, which records the grip at that moment.
- `slotOf` lists a monitor's cards as core's `hypr/overview.rs` does: its own workspaces, 1 to
  `PERSISTENT` (rows.rs's `1..=5`) unless another monitor has them, the active one, sorted, and a
  last "+" card that `count` includes.
- The state file is a seqlock: the writer makes `seq` odd, copies, makes it even; a reader
  retries while it is odd or changed. A reader rejects any `SData` whose `version` is not
  `STATE_VERSION`: bump it with every layout change. The plugin evens out an odd `seq` left by a
  writer that died mid-write when it opens the file.

## Facts the code can't show

- `findExact` demangles each match's `signature` itself and never reads Hyprland's `demangled`:
  `findFunctionsByName` (0.57) skips its line count when a matching symbol fails `dlsym`
  (`__cxa_begin_catch@CXXABI_1.3` for `"begin"`), so every later match carries the previous
  symbol's demangled name. mars-swipe's `CWorkspaceSwipeGesture::begin(` was "not found" that way,
  and a hook could have landed on a neighbouring overload.
- Code for one Hyprland version only: `KEEPS_OLD_PLACE` in mars-zoom's `zoom.cpp` (0.57). It asks `GIT_TAG`, so it is off
  by itself in the next version; take it out once Mars needs that one.

- Hyprland counts a maximized window as fullscreen: `isFullscreen(w)` without a mode and `hasFullscreen(ws)` are true for
  both, and one maximized window makes the second true for every window on its workspace. People work in maximized
  windows all day, so to leave games and videos alone ask for `FSMODE_FULLSCREEN`:
  `isFullscreen(w, FSMODE_FULLSCREEN)`, `getFullscreenModes(ws).internal == FSMODE_FULLSCREEN`.
- `SReach`'s explicit instantiation must sit at global scope or in `mars_hypr`: GCC refuses an
  explicit instantiation in a namespace that does not enclose the template's. Each one goes in one
  `.cpp`; `spring.hpp` holds one for `m_fSpringVelocity`, so a plugin includes it from one `.cpp`
  (other files take the shape from `spring_shape.hpp`).
- A plugin class with a `mars_hypr` type as a field gets GCC's "declared with greater visibility
  than the type of its field" warning: keep such values in functions, or copy the numbers out.
- `startSpring` sets the velocity after assigning the goal: assigning it restarts the spring and
  clears the velocity.
- `capSpeed` returns the speed unchanged under 0.5 px to go; mars-swipe and mars-fling2snap both
  treat that as no glide.
