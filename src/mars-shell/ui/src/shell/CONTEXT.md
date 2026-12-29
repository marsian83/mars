# src/shell

Windows, layer surfaces, frame pacing and measuring: what QML can't do itself.

## Windows and memory

- `LayerSurface` (wlr-layer-shell through LayerShellQt) and `AppSurface` (an xdg toplevel, for the Inbox and Dictation) hold their items for their whole
  life. Their QQuickWindow (GL context, render thread, scene graph) exists only while `shown`,
  unless `keepWindow` (PanelSlot sets it on warm key-driven panels: an open ~20 ms sooner for
  ~4.7 MB of CPU memory). Qt's hide only detaches the surface's role: the wl_surface and its EGL
  surface stay, and Mesa with them keeps every buffer (three 23 MB GPU buffers for a full-screen
  window on 2880x1800). So `SpareBuffers::releaseBeforeHiding` posts a job that the render thread
  runs before it handles the hide: it unbinds the context (Qt's GL backend leaves the window's
  surface current between frames, and a current surface is only destroyed once unbound) and
  destroys the EGL surface; Qt makes a new one at the next makeCurrent, when the window shows.
  Measured on a headless output, 2026-12-13: hidden 3 buffers -> 1, first frame after a show
  1.7-2.7 ms either way.
- A kept window is made again when it opens while another screen has focus: a layer surface's
  output is fixed when it is made.
- `Shell::scheduleTrim`: 500 ms after the last window closes, `malloc_trim(0)` gives back the
  heap a destroyed window left. Deleting a
  QQuickWindow waits for its render thread, so nothing of it is in use by then; every close
  restarts the timer, so a burst trims once.
- `SpareBuffers`: Mesa's Wayland EGL (26.3, `platform_wayland.c`) takes a third colour buffer
  while the compositor still holds two, and frees an idle one only during a later swap, once it
  has gone unused for 20 swaps (`BUFFER_TRIM_AGE_HYSTERESIS`). A window that stops after an
  animation keeps the third for good: 23 MB of GPU memory (system RAM on an integrated GPU)
  for a 2880x1800 wallpaper. So once a window has been still for 200 ms after three frames or
  more, it draws 24 unchanged frames 40 ms apart. Spaced past a refresh, Hyprland hands each
  buffer back before the next one is needed, so two suffice and the third ages out. Measured on
  a headless output, 2026-12-13: 30 frames at 25 Hz freed it every time; 30 at full rate never did.
- A window is never destroyed from inside a frame (springs settle in afterAnimating): the
  threaded loop would still commit that frame after the layer surface is gone, a protocol
  error on the next show. Hiding is done on the next turn of the event loop, and so is the new
  window a changed `output` asks for: an `output` bound to a panel's state changes inside a
  frame (the overview's ends when its zoom arrives), and a window deleted there is used after
  free by the sync that follows afterAnimating.
- So the content goes to opacity 0 the moment `shown` goes false, and the frame still committed
  before the hide is empty. Panels clear their state beside `shown = false` (the overview drops
  its captures and model, the lens its shot), and that frame used to draw what was left (their
  full-screen dims and backdrops): a flash, seen whenever Hyprland repainted before the unmap,
  which a busy CPU makes likely. Opacity, not `visible`: the frame is all that needs fixing,
  and `visible` would run every panel's hide handlers a turn early. A BlurArea counts an
  ancestor at opacity 0 as hidden, so the blur region empties in the same commit.
- A layer surface can't move to another output: a new output means a new window.
- `Shell.outputs` are the outputs the shell dresses (bar, wallpaper, lock faces, veils);
  `Shell.bareOutputs` the ones it leaves bare. The live profile leaves headless outputs bare
  (`hyprctl output create headless NAME`, which other sessions' UI tests make and sometimes leave
  behind). A headless output is
  told by its wl_output make and model, which Hyprland 0.57 copies from Aquamarine's output and
  which its headless backend never sets (`QScreen::manufacturer()` and `model()` both empty);
  test names mean nothing. The one exception is a linked device's extended display, also a
  headless output: mars-link names it `MARSLINK-...` (`src/mars-link/display/src/mode.rs`), and
  the shell dresses it like a real screen. A dev ui dresses every output, and one pinned with
  `--output` only that one, headless or not, so the test rigs keep working. A bare output still
  gets a black lock surface while locked: Hyprland sends `locked` only once every output has a
  lock frame (else after 5 s), and a headless output can be captured. The lists change only when
  a screen comes or goes, and then a trim follows, since each dressed output's windows and
  pictures go with it.
- `configure()` sets every layer-shell property each time: LayerShellQt's defaults (all
  anchors, keyboard on demand, activate on show) are wrong for a shell. A changed `anchors` or
  margin reaches the shown surface through LayerShellQt's own change signals and takes effect
  with its next commit: no remap.
- `Shell.iconSpan` is the one answer to where a bar item is: its span while it shows and the bar
  does, and always `end`, whether it sits in the bar's right place. The bar says so when it
  registers the item (`registerIcon`), so whatever hangs from an item falls to its side when the
  item hides. A panel with no item registered gets `end` true, the one fallback: callers keep
  none of their own.
- `takeKeyboard()` is for a keyboard-on-demand surface that must have the keys now (a reply
  field opened in a toast): Hyprland gives an on-demand layer the keyboard only when the pointer
  next moves over it, so the surface asks for exclusive until its window is active, then on
  demand again. Hyprland keeps the focus there across that change while the pointer is over it
  (it simulates a pointer move), and the pointer moving to a window later takes it away.
- No surface takes the keyboard in the dev profile, whatever it asks: a focus grab on a machine
  someone is typing on sends their keys into our window.
- Input regions are each clickable item's rect grown by 1 px; an empty
  list means the whole surface takes clicks. Qt reads an empty mask as "everything", so a list
  with nothing visible sets a 1 px mask off-surface.
  The region is measured again after every drawn frame, so it follows cards that slide or
  reflow after the last setInputItems call; a click on a toast never falls through to the app.
- MovableWindow is AppSurface's window: a left press in its top `moveBand` px that no item wants
  moves the window once dragged, and two such presses in a double-click ask to maximize it or put
  it back (Hyprland takes the request as a toggle, and ignores it outside the Floating layout).
  "No item wants it" is asked after Qt has delivered the press: nothing holds it, or only a
  Flickable does, and whatever merely watches it is a PointHandler or a TapHandler that gives up
  on a drag. So a control in the band needs nothing to keep its press, and an empty spot needs
  nothing to give it up, but a full-size MouseArea with nothing to do there takes it for good.
  A right click nothing holds or watches asks for the window's menu (`menuAsked`), except over
  text, told by its cursor. Hyprland reports every window as maximized all the time, so what is asked is always to
  leave that state: asking for the state itself would be dropped by Qt as already so.
  Positions are read as `scenePosition`: delivery rewrites `position` to the last item asked.
  As the move starts, the items that had the press are told it was cancelled: Hyprland sends the
  release where the press was, as the window went along, and a TapHandler would take that for a tap.
- A layer surface drops touchpad gestures once the pointer has left it. Qt 6.12 sends a gesture to
  the window it began on until it ends, even after the pointer left, and any gesture event marks
  the HoverHandlers under it hovered without listing them for the next leave to clear: a dock icon
  stayed pointed at, its popup up.
- AppSurface: no client-side title bar (QT_WAYLAND_DISABLE_WINDOWDECORATION=1, set in main);
  Hyprland draws border, corners, shadow and blur. It has an alpha channel and a transparent
  clear colour, so Qt sets no opaque region and Hyprland blurs behind the whole window, as it
  does for a terminal drawing its own translucent ground; AppWindow paints the glass on top, so
  pictures and text on it stay solid (docs/adr/0005). It
  asks for no background-effect object: Hyprland's own window blur already follows its rounded
  corners, and an empty region would turn the blur off. With `blurAreasOnly` (AppWindow
  `cardOnly`) it asks for the object with its first buffer, and Hyprland then blurs only the
  BlurArea region (without the object, the whole box). Min and max size reach xdg_toplevel
  only before mapping: Hyprland clamps a floating window to new hints and re-centres it. A user's close only hides
  it (it reopens as it was, its last size kept). Its app id is its process's: the shell's
  `com.marslinux.shell`, or `com.marslinux.settings`,
  `.store` or `.files` (dev builds add `.next-dev`), unless it sets `appId`: the Inbox,
  Dictation and the file picker live in the shell's process but are `com.marslinux.inbox`,
  `.dictation` and `.picker` in every build, so the dock finds their entries and icons.
  Qt gives every window the process's id as it makes the toplevel; AppSurface sets its own on
  `surfaceRoleCreated`, before the first commit. Any later, Hyprland's first size and float rules
  would miss it. A window rule matches the id it maps with. Mapping it moves Hyprland's monitor focus (Qt asks
  xdg-activation on show); tests give focus back.
- `incubatesInFrames` (Settings sets it) gives the engine the window's incubation controller.
  Qt does that only for its own QML `Window`: without it `asynchronous` loading, list buffers
  included, happens at once.

## Blur (ext-background-effect-v1)

- Blur is asked from `BlurArea` items, collected every
  frame (afterAnimating) and sent with that frame's commit.
- A wl_region has no curves: a rounded rect goes as one-pixel rows at the corners, each as wide
  as the curve is at that row's middle. A Presence scaling it scales the corners too. The curve
  is the shaders' (src/design/cornermath.cpp is its C++ copy, shaders/CONTEXT.md the rule);
  tests/cornercheck.py fails when the two part.
- An ancestor whose `blurGate` property is false hides the blur: Presence sets it while leaving
  and half faded.
- Without the object Hyprland blurs behind any window it can see through (what AppSurface relies
  on); a GTK 4.24 window without backdrop-filter sends an empty region to stop that.
  The manager global may arrive after a surface: a layer asks for its object on its first frame
  with a BlurArea. `BackgroundEffect` is the one place for this, used by both surfaces.

## Shortcut grab (KeyGrab, keyboard-shortcuts-inhibit-unstable-v1)

- Recording a key combo needs the compositor's own binds out of the way (Super+Q would close the
  window instead of being recorded). QtWayland has no client side for this protocol, so
  `KeyGrab` binds it itself. Hyprland grants an inhibitor to any client (no permission rule),
  honours it only while the inhibiting surface has keyboard focus, and drops it with the client,
  so a crash or a click elsewhere gives every shortcut back.
- One inhibitor per surface: a second `inhibit_shortcuts` on a surface that has one is the
  `already_inhibited` protocol error, which disconnects the whole shell. A settings row and a
  `WindowDialog` share one surface, so `KeyGrab.active` takes a reference on its window's one
  inhibitor (counted in C++), the last release destroys it, and it is asked again whenever the
  wl_surface or the platform window is made anew while held (a window held before it was shown
  has neither yet; a `destroy()`/`create()` leaves Qt's per-window signals behind), or the
  manager global comes back. Nothing held = no inhibitor, no manager bound.
- A grab left on would silently turn shortcuts off whenever that window has focus: `active` is
  only ever bound (KeyRecorder binds it to its recording with focus), never set.

## Launch tokens (Launch, xdg-activation-v1)

- Every core call that starts or hands something to an app goes through `Launch.call` (same
  arguments as `Core.call`): `spawn.*`, `handlers.open`, `notify.invoke`, `launcher.activate`,
  `calendar.join`, `wifi.signin`, `link.reveal`. It asks Hyprland for an xdg-activation token
  with the last input serial and seat (the click or key that led here) and the surface that
  input went to, then sends the call with `token`. Core gives it to the app as
  `XDG_ACTIVATION_TOKEN`, so a running app taking the hand-off (Zen opening a link, VS Code)
  comes forward with focus instead of only turning urgent.
- Our own binding, not Qt's `requestXdgActivationToken`: that one works per window kind
  (LayerShellQt's and Qt's xdg-shell each have their own), and when the global is missing it
  answers nothing. Ours is one path for every surface and sends `set_app_id` never: no ui path
  knows the desktop id before core resolves it, and Hyprland 0.57.2 stores it unread.
- Hyprland answers `done` inside the commit, so a token costs one roundtrip; after 100 ms the
  call goes without one. Without the global it goes at once. A token from an old serial is
  "urgent-only" in Hyprland, never refused.
- A process that has had no input yet has no last seat, and `set_serial` with a null seat is a
  protocol error that ends the Wayland connection: then no token is asked for. An app started
  by a key binding (Hyprland's exec carries no token) opens its first window this way.
- `activateWindow` activates one of our own surfaces with such a token, and
  `AppSurface::raise()` (open while already open) uses it. Qt's `requestActivate()` alone
  doesn't bring the window forward here: an `open` is triggered from a layer surface (the panel
  icon, the peek's "Open Inbox"), so no toplevel of ours holds focus for Qt to source a serial
  from, and the request is dropped. The token carries the triggering click's serial, so an open
  always brings the window forward, even when reopening.
- Hyprland refuses to focus any window while a layer surface holds the keyboard exclusively, and
  uses the token up doing so. A popover stays mapped, and exclusive, while it animates closed,
  so it is `leaving` from the moment it starts to close, and a token is handed to its user
  (`activateWindow`, `Launch.call`) only after every leaving surface has let the keyboard go
  (`Shell::afterLeavingLayersReleaseKeyboard`): each is asked for no keyboard, and the token
  waits for the keyboard leave. Hyprland sends that leave in the same step that takes the
  layer off its exclusive list and refocuses the last window, so whatever the token activates
  comes after both. The wait ends with the leave, the unmap or a reopen, so it can't outlive
  the close.
- Waiting for the leave, not sending the change and going on: the change takes effect with the
  surface's next commit, and Hyprland holds a surface's commits behind an earlier one whose
  buffer is still being drawn, while a token's answer is back within a millisecond.
- Only when a token is handed out, not on every close: a leaving popover that let the keyboard
  go at once would send it to the window underneath for a frame or two each time one panel
  replaces another. When the token arrives, not when it is asked for: callers close their panel
  before or after the call in the same turn, and the answer comes after both. A panel that
  closes only in the call's reply (the launcher) is still open then and keeps the keyboard.

## Frame pacing (FramePacer)

- Qt's threaded loop asks for its next frame right after the previous sync, while the render
  thread still draws. QtWayland (Mesa supports a non-blocking swap, so QtWayland emulates swap
  interval 1 in QWaylandGLContext::swapBuffers: waitForFrameSync, then eglSwapBuffers) lets the
  request through at the frame callback of the frame before, so while anything animates each
  frame is synced a refresh early and waits a refresh in the swap: typed input shows a refresh
  late.
- The pacer holds an UpdateRequest that arrives between a frame's sync (afterSynchronizing, not
  beforeFrameBegin: render-thread-only frames such as a marquee's must not hold the GUI's
  requests) and its afterFrameEnd, and asks again after the commit; QtWayland then holds it
  until that frame's callback. A held request whose frame never ends (synced with no swapchain)
  is asked again after 100 ms.
- Cost: a paced frame must be made within one refresh instead of nearly two.
- Only `lowLatency` windows (the launcher, the lens) hold requests; every threaded window reports its
  syncs. While another window synced in the last 50 ms (three refreshes at 60 Hz) a paced
  window steps back to Qt's pacing: the GUI thread then blocks in that window's sync up to a
  refresh, and a paced frame has none to spare (604 missed refreshes in 37 s against 8).
- Under the basic render loop it does nothing: that loop already syncs at the frame callback.

## Measurement switches (read once, in MeasurementSwitches)

- `MARS_UI_PACING`: `fresh` (default), `qt` (Qt's own), `all` (every window paced), `late`
  (paced, and while frames follow each other the sync waits until `MARS_UI_PACE_MARGIN_MS`,
  default 4, before the next refresh; rejected, kept for tests).
  `MARS_UI_PACE_SOLO=0`: no step-back.
- `MARS_UI_TIMING=1` (or `MARS_UI_TRACE=1`): `FrameTiming` reports, as `mars-ui: timing NAME
  WHAT SECONDS [TAGS]` on CLOCK_MONOTONIC (Shell.now() and Hyprland's presentation clock):
  `swap1` (first frame of a show handed over), `present1` (each of the first 4 frames of a show
  on screen, tagged frameN: the compositor drops a first frame a second replaced before the
  refresh, so the earliest counts), `present` (a later frame carrying `Shell.mark` tags),
  `discard`. A first-open time is present1 minus the command's send; typing latency is a key's
  time to the `present` carrying its mark. Feedback is asked before the frame's swap, so it
  rides on the commit carrying that frame.
- `MARS_UI_TIMING=2` adds every frame: `frame ID A ANIM BEGIN SYNC RENDERED SWAPPED` (A: a
  spring moved; SWAPPED - RENDERED is the swap's wait for a frame callback) and each frame's
  `present`.
- `MARS_UI_SWAP_INTERVAL` (an experiment). QML reads its own: `MARS_UI_RELEASE_MS`,
  `MARS_UI_ALL_COLD`, `MARS_UI_KEEP_WINDOWS` (through `Shell.envInt`).

## Hands (dev profile only)

A test's keyboard and pointer inside the process: key presses, typed text, input-method
compositions (underlined, as Qt's text-input plugins style them) and pointer events delivered to
an item's window as the compositor's would be. Nothing reaches anyone's keyboard or the
compositor's focus; text input works with keyboard interactivity none because an item can hold
active focus in a window that never gets the keyboard.

## Workarounds

- `wayland.cpp`: QtWaylandClient can ask libwayland for the listener of a protocol object that
  is already gone when an output is unplugged (QTBUG-145022), which crashes; the override
  answers null. CMakeLists exports it from the binary (`--export-dynamic-symbol`) so libwayland
  resolves to it.
- CMakeLists adds every src/ folder to the include path because Qt's generated
  qmltyperegistrations includes the headers by their base names.

## Process (main.cpp)

- `QSG_RHI_DISABLE_DISK_CACHE`: Qt's own pipeline cache is off. `~QQuickWindow` writes it with an
  fdatasync while the GUI thread waits, so on a busy disk each panel that closed froze the shell for
  up to 2 s. The driver keeps its own shader cache; opening is no slower without Qt's.
- One ui per profile: an flock'd `ui.pid` in core's directory; the lock goes with the process, so
  no stale file keeps a new one out. `--app settings` is the Settings window as a process of its
  own (core starts it, `--socket` its own): its lock is `settings.pid` beside the socket, it loads
  `SettingsApp` instead of `Main`, its app id is `com.marslinux.settings` (dev: `.next-dev` added,
  as the shell's), and it exits when its window closes, so a closed Settings holds no memory at
  all. `--app files` (`ExplorerApp`, `files.pid`, `com.marslinux.files`) and `--app store`
  (`StoreApp`, `store.pid`, `com.marslinux.store`) are the same kind of process. A dev ui given
  `--socket` keeps it beside that socket, so two builders' dev uis on their own dev cores run
  side by side.
- `--app calculator` (`CalculatorApp`, `calculator.pid`, `com.marslinux.calculator`) has no core
  module: it is opened, raised and handed an expression over the session bus, as the Desktop
  Entry spec says (`DesktopApplication`). While open it owns its app id as a bus name and serves
  `org.freedesktop.Application` (`Activate`, `ActivateAction`; no `Open`: the entry takes no
  files) at the id with dots as slashes and dashes as underscores, the path core's spawn calls.
  `DesktopApplication.activated(token)` raises the window with the caller's xdg-activation token;
  `actionActivated(action, parameter)` hands the action and its one string parameter to QML
  (the launcher's `open-expression`). A closed Calculator is started by the bus from
  mars/.local/share/dbus-1/services, so nothing is resident or registered while it is closed.
  A second `--app calculator` that finds the lock held calls `Activate` with no auto-start (a
  first one still starting would otherwise make the bus start a third) and exits.
- A Hyprland bind's exec gets no `XDG_ACTIVATION_TOKEN` (0.57: only `HL_*` tokens), so
  `mars-app` from a key sends none and `Activate` raises with a token the app makes from its own
  last input serial: urgent-only while the window never had a key or click. The XF86Calculator
  bind (hypr bindings/utilities.lua) therefore focuses an open Calculator window itself and runs
  `mars-app` only when none is mapped.
- The Calculator's engine is a plugin that links libqalculate and JKQTMathText. When it can't
  load, the window says "Calculator is being updated" only while a package update is rebuilding
  it (`calculator_update::waitsForRebuild`, tested by `mars-calculator-update-check`): the
  loader's reason names a missing `libqalculate.so.*` or `libJKQT*` soname, and pacman's
  mars-calculator.hook marker `/run/mars/calculator-updated` is there or
  `mars-calculator-rebuild.service` is running. Any other failure shows "Calculator couldn't
  start" with the reason. QML's Loader keeps no error text, so the window reads it from a
  second `Qt.createComponent` of the same file, which returns the failed component.
- Set before QGuiApplication: no client-side decorations
  (QtWayland would still load the decoration plugin and its fonts), the threaded render loop,
  no depth/stencil buffers, 512 px glyph atlases. Native text rendering is the sharpest at
  scale 1.6. No platform theme: everything is styled here. LD_PRELOAD and PYTHONPATH are
  dropped (Qt's plugins read them; core spawns everything).
- Signals end it with `QCoreApplication::exit`, not `quit()`: Qt 6's quit first asks every
  window to close, and an AppSurface refuses (closing it only hides it), which cancelled the
  quit.

## QML hot reload (qmlhotreload.cpp)

Dev only, and only in a build configured with `MARS_UI_RIG=on` (a slot's; the installed build
ignores the variable): run with `MARS_UI_QML_DIR=<repo>/ui/qml`,
as the shell or with `--app`: the root that reloads is the one the process was started as.
The module is mirrored into a temp import path (symlinks to the folder's .qml and .js files plus generated
qmldirs), so the design module and singletons resolve as usual; a watcher on the folder (paths re-added after each change, since editors replace files) clears
the component cache after 150 ms and builds a fresh root; when that fails the error is logged
(`qml error:`) and the old one keeps running, when it works the old root is deleted (open panels
close, the bar is rebuilt). A new .qml or .js file needs a restart (the mirror is built at start). C++ singletons and Tokens/Tip keep their instance until a restart.
Each reload logs `qml: reloaded after <file>`.

## Offscreen (tools/rig)

A `MARS_UI_RIG=on` build keeps a `QT_QPA_PLATFORM` it is started with, so `tools/rig` can run it
on Qt's offscreen platform. There a layer surface has no compositor to size it and would stay
1x1, where pointer handlers decline every point, so it takes its screen's width and its own
height (the screen's when it has none). The offscreen platform gets its OpenGL context through
X, so the rig keeps `DISPLAY`; it opens no window there. `QSG_RENDER_LOOP=basic`: the software
threaded loop hangs in `~QQuickWindow` when a layer surface's window is destroyed.

What it starts can write nothing outside its own folder: `tools/CONTEXT.md`.

## Our own lock (SessionLock, LockSurface)

- ext-session-lock-v1 through QtWaylandClient's private shell-integration API: a
  `QWaylandShellIntegrationTemplate` for the manager, a `QWaylandShellSurface` that asks
  `get_lock_surface(surface, output)`, acks each configure, sizes the window from it
  (`resizeFromApplyConfigure`) and reports itself exposed only after the first one. The window
  is created, given the integration (`QWaylandWindow::setShellIntegration`), then shown: the
  shell surface is made at show. `commitSurfaceRole` is false: the compositor configures a lock
  surface without a commit.
- One `LockSurface` per output, each its own QQuickWindow, made when the lock is asked for and
  deleted after unlock. A lock surface can be added while locked (a plugged-in screen). The
  window takes the screen's whole geometry, not only its size: at (0,0) Qt files it under the
  screen holding that point whatever `setScreen` said, and the lock surface is then asked for
  on that output.
- With no output left (the last cable pulled with the lid shut), Qt lists a placeholder screen
  with no name and no `wl_output`. `Shell` keeps it out of `outputs` and `bareOutputs`: a lock
  surface asked for on it dereferences a null output, which kills the lock. The next real
  screen gets its lock surface as any screen plugged in while locked does.
- Hyprland 0.57: until our surfaces have drawn on
  every output it keeps drawing the desktop and its layers, then sends `locked` and draws only
  the lock (black under it). So whatever was on screen stays until our first frame: no black
  frame. A lock that draws nothing for `misc:lockdead_screen_delay` (1 s) gets the red "lock
  died" screen at the next redraw. After `unlock_and_destroy` the next frame is the desktop with
  every layer that has a buffer, an overlay mapped while locked included.
- If the ui dies while locked the session stays locked (the lock-died screen). A new lock is
  refused unless `misc:allow_session_lock_restore` is on (hypr's looknfeel.lua); with it, the
  next locker takes over, even from one still alive. A ui that starts while the compositor is
  locked (`session.compositor_locked`) locks at once (qml/lock).
- A VT switch takes every keyboard away and brings it back (the kernel switches around each sleep
  when a graphics driver asks for it, as NVIDIA's always does). Qt 6.12 then tells the app no
  window has focus but keeps its own record of it, so the `enter` for the same window returns
  early and every key is dropped: a lock has no other window to move focus to, and the right
  password did nothing. `keyboardfocus.cpp` has the display look at its seat again whenever Qt
  says no window has focus, which clears the record.
- By hand, from a tty: `hyprctl --instance 0 eval 'hl.clear_crashed_lockscreen()'` clears the
  lock-died screen.

## Kept selection (KeptSelection, ext-data-control-v1)

- The explorer's own process offers copied files through Qt's clipboard and quits with its
  last window; it hands a files offer it still owns to the resident shell (`ui.keep_files`,
  core explorer CONTEXT). Not through Qt's clipboard: `wl_data_device.set_selection` wants the
  serial of an input event the client got, which the bar's layers rarely have (Hyprland 0.57
  doesn't check it, wlroots compositors do), and Qt writes every paste on the GUI thread.
  ext-data-control is the clipboard-manager protocol: a selection set without focus or serial.
- `Shell` owns one `KeptSelection` (GUI thread) per kept copy and deletes it when the copy
  ends; nothing kept = no object, thread or connection. Its `KeptClipboard` starts a detached
  thread (`CopyServer`) that opens its OWN Wayland connection (`wl_display_connect(nullptr)`,
  disconnected by that thread when the copy ends) and binds the data-control manager and the
  first `wl_seat` there (`CopyGlobals`). One seat (Hyprland has one), so the first is Qt's
  seat; a multi-seat compositor would need the seat matched by name. Qt's `wl_display` is never
  touched: Qt's teardown at quit can't free anything the thread uses, and the thread is the
  only reader of its connection. The shell itself pastes through Qt (a Field's Ctrl+V,
  `Shell.clipboardText`), and Qt reads the pipe blocking on the GUI thread, so a `send`
  handled on the GUI thread would wait out Qt's pipe timeout.
- The GUI thread never joins these threads: they may be reading the picture, and a disk
  can hang. Stopping a copy (a newer `keep`, `ui.drop_files`, the copy's own end, `aboutToQuit`)
  clears its end callback and writes its stop eventfd (`CopyLink`, shared by the copy's threads,
  which free it). The copy thread then destroys its objects and disconnects itself. The end callback
  is only called under the link's lock, so it can't reach a deleted `KeptSelection`. `Shell`
  forgets only the `KeptSelection` that ended (`forgetKeptFiles(kept)`): a late `ended` from
  one already forgotten never drops a newer copy.
- Qt's image and mime code (`imageTypes`, `pngOf`, `isOriginalType`) runs in copy threads
  only inside a `QtWork` (keptclipboard.cpp), which refuses once the copy is stopped or the app
  quits. At `aboutToQuit` `Shell` calls `KeptClipboard::settleBeforeQuit`: it closes the gate
  (a never-freed global, so a late `leave` is safe) and waits at most 1 s for work inside to
  finish, so no decode or mime lookup outlives Qt's statics. That is a bounded wait, not a
  join: a picture read stuck on a hung disk past 1 s is left behind. Raw file copies
  (`streamFile`) and pipe writes stay outside it (no Qt statics); a writer waiting on a slow
  reader wakes on the stop eventfd.
- Bytes are made per `send`, each paste by its own detached writer thread (`writeOnItsOwn`),
  so a slow reader holds only its own paste and never the dispatch of `cancelled`. At most 4
  pastes are written at once (`CopyLink::admitPaste`); above that the fd is closed at once and
  that paste gets nothing (a client asking without reading can't grow the shell). Only the
  types, the picture's path and the mark are kept, never a decoded picture. A PNG paste decodes
  and encodes into its own buffer in turn (`CopyLink::pngInTurn`, a timed mutex until the
  paste's deadline), drops the decoded picture, then writes outside the turn: one decoded
  picture at a time, and a slow reader never holds another paste's turn. The picture's own
  type is copied from the file in chunks (`fileoffer::streamFile`).
  `fileoffer::imageTypes` names the same types, in the same order, that `offerFiles`
  offers. Core never hands over a picture on a mount that may stall.
- `PipeWriter` makes the fd non-blocking and polls it with the stop eventfd under one deadline
  per paste (`kPasteLimit`, 10 s in all, not per stall): then the rest is cut off, and stopping
  never waits on a reader. Each writer thread blocks SIGPIPE (a reader that closes early must
  not end the shell; a pending thread-directed SIGPIPE dies with the thread).
- Each explorer offer carries a unique mark (`fileoffer::newMark`), offered as the type
  `application/x-mars-offer-MARK` (`fileoffer::markType`), and the kept copy offers it too.
  Taking the selection: the device is made and a roundtrip reads the current selection's
  types first. Only an empty selection or one carrying this mark is taken over: anyone else's
  copy made after the explorer left wins and nothing is kept. After `set_selection` a second
  roundtrip delivers the compositor's echo of our own selection to the device, then the device
  is destroyed (a local in `takeSelection`): the source alone serves pastes and hears
  `cancelled`, and no later copy or text selection anywhere wakes the thread. Core drops a
  hand-over overtaken by a newer one, so an older copy never replaces a newer kept one. The
  mark type is visible to type-listing clients (`wl-paste -l`) and each copy mints a new
  name, which Xwayland and GTK intern for the session (bytes per copy); a fixed type
  would need a pipe read to check.
- The copy ends when the source is `cancelled` (anyone else sets a selection, incl. a paste-of-
  cut's clear), the device is `finished` while the selection is being taken, `ui.drop_files`
  names every type it keeps with the same text (`KeptSelection::holds`: a cut moved by an
  explorer process that has since quit or died; a superset, since Qt may read more names than
  were offered), or the app quits. Then the shell schedules a malloc
  trim. Offers the device announces are destroyed after their
  `selection`/`primary_selection` event, never read.

## Pasted pictures

- `Shell.pastedPicture()` saves the clipboard's picture for a chat box to attach (inbox
  `PastedFiles`). It keeps the source's own bytes in the first of png, jpeg, gif or webp the
  source offers, in its order, so a GIF stays animated; only a picture offered in no such type
  is encoded as PNG. Files go to `~/.cache/mars/pasted` as `Pasted DATE TIME.EXT`, and each save
  removes the ones older than 24 h (a message is sent long before; a mail draft keeps its own
  copy on the server).
