# arrangement (INTERFACE 3.1h)

Where the screens sit and how each one is used: the core half of Settings > Arrangement. The page (ui `qml/settings`) only shows the state and sends
commands; its drag uses its own copy of `snap` (geometry.rs), and both copies are tested against
`tests/fixtures/arrangement/snap.json`, generated from the design prototype.

## Files and who reads them

- `~/.config/mars/arrangement.toml` is the truth, written only by this module: `latest` (the
  set of screens last in force), `[choices]`, then one table per set of connected screens
  (`[layouts."ID + ID"."ID"]`, the set being the sorted ids), each screen's fields under its
  id. With `remember` off the file holds only the latest layout. Core is its only writer, so it
  is regenerated whole; a file that can't be read or doesn't parse is moved to
  `arrangement.toml.broken` and the screens start over from monitors.lua. A monitors.lua that
  exists but can't be read is never written again by that core.
- `[waiting."CONNECTOR"]` holds rules from the imported monitors.lua for connectors that had no
  screen at import (a DP-1 mirror, say). A screen that later arrives on that connector, in a
  set never seen, takes that rule instead of the `new_screen` choice, once. Import also reads
  the file setup.sh writes on a new machine: `output = ""` is the rule for every screen
  without its own, and `preferred` / `auto` leave the mode and scale to core.
- Every layout that arrives (remembered, built, or from a waiting rule) is put right first:
  exactly one main screen, nothing overlapping, and a mode the screen offers (the stored rate
  at that resolution, else the fastest there, else the preferred mode; the scale is
  re-checked for whole pixels). A hand-edited file or a different screen on an old port can
  hold anything.
- `~/.config/hypr/monitors.lua` is rewritten after every saved change, in the shape
  nwg-displays wrote (one `hl.monitor({...})` per connector, one plain `key = value` per field),
  because Hyprland reads it at login and `mars-clamshell` parses it with a regex on every lid
  and hotplug event. It is a stow link into the repo (untracked there), so the write goes
  where the link points; replacing the link with a file would make the next `stow -R` fail.
  Its workspace rules keep their handles in the Lua global `mars_arrangement_workspaces`, so
  each apply turns the previous ones off first (`pcall`: a reload may have expired them).
- `[choices] lid` (`"keep"` or `"sleep"`) is for `mars-clamshell` (Python, `tomllib`): what a
  shut lid does with another screen connected. Core does nothing with it.
- `$XDG_RUNTIME_DIR/mars-shell/arrangement-trying` (a test or dev core: `<core
  dir>/mars-shell/`, as the claude module's flags) exists while a trial waits, for
  mars-clamshell: it re-applies monitors.lua after hotplug, which would undo the tried change.
  Made when a trial starts, removed when it ends however it ends, and at every start.
- `<core dir>/arrangement-smooth`: the Hyprland instance signature, then `on|off<TAB>ID` for
  each screen whose `vrr` Hyprland has not taken yet (see below). A new login starts it empty.

## Hyprland 0.57.2 facts this module relies on

- Rules go through `eval` as one batch of `hl.monitor` calls, in order: the main screen, the
  other lit ones, mirrors, then the ones turned off. A mirror needs its source lit, and a
  screen that mirrors the panel must be told it stands alone before the panel goes dark
  (mars-clamshell learnt both). Nothing ever leaves no screen lit: a layout always has a main.
- A rule from `eval` applies on the next frame Hyprland draws. Nothing applies while no screen
  is lit; a `reload` would, but it re-reads monitors.lua. So core refuses (`last_screen`) any
  batch in which no rule shows a picture, the lid counted: under a shut lid the external
  screens are all there is. Going back from a trial is refused the same way and waits.
- `eval` gets 8 s (a modeset can take seconds), not the 500 ms of a query. When it fails or
  times out, core reads `j/monitors all` again and publishes what Hyprland shows, through
  the wanted layout (`observed.rs`); if that differs from the saved layout, or the change was
  a tried one, it becomes a trial, so it goes back by itself. Going back that fails keeps the
  trial at `left: 0` and tries again every second.
- Core sends only what Hyprland doesn't already show. Per output it compares the mode (rate
  within 0.05 Hz), position (not for a mirror), scale (within 0.001: Hyprland reports
  1.60000002), transform, `mirrorOf` (a monitor id or a name), the bit depth from
  `currentFormat` (`2101010` is 10 bits) and `colorManagementPreset` (`srgb` without `cm`; the
  preset names for `edid` and `hdr` are unverified, and a mismatch only costs a send). `vrr`
  is not reported (and not applied alone anyway). A screen with an ICC profile is always sent:
  the profile is not reported. The workspace block goes with every batch, and alone when the
  owners changed; with nothing to send, nothing is sent, so a core restart sends nothing, and
  a core that died mid-trial mends what differs.
- `CMonitorRule::compare` ignores `vrr`, so a rule whose only change is `vrr` is not applied
  until the next login. `smooth.at_next_login` says so; a change that also touches another
  field of that screen's rule (or lights it) is applied whole and clears it.
- `j/monitors all` lists turned-off screens too. Unverified: whether it keeps make, model and
  serial for a disabled output. One that comes without them takes the id of the screen saved
  on that connector, or it would come back as a new screen and be lit again. Only connectors with a DRM node
  (`/sys/class/drm/card*-NAME` under `MARS_SYSROOT`) count: headless test outputs and
  FALLBACK are not screens. `availableModes` lists the preferred mode first (the kernel's
  order).
- Monitor events (`monitoradded[v2]`, `monitorremoved[v2]`, `configreloaded`) are followed on
  a connection of this module's own, and read 1 s after the last of a burst. Core's own applies
  echo back as events; only a change of the connected screens (an id, or the port an id is on)
  is acted on, so they end there.
- Colour: no `cm` is the vivid default, `cm = "edid"` the screen's own primaries,
  `cm = "hdr"` with `bitdepth = 10` HDR. `bitdepth` and `vrr` are always written; nothing in
  the Hyprland config adds them.
- A screen seen for the first time is 8-bit with variable refresh off, the built-in one too,
  and a hand-written rule imports as what it says. Both are for the user to turn on: a
  10-bit rule blanks the screen once while it is applied, and fullscreen variable refresh
  blanks or flickers on some Intel and AMD panels.
- Smooth is `vrr = 3`: on only while a fullscreen window says it is video or a game. While it
  is on, the kernel refuses panel self refresh ("PSR doesn't work reliably with VRR",
  intel_psr.c), and self refresh is what makes a still screen cheap. Measured on a 48-120 Hz
  OLED laptop panel on battery, 2026-11-12: still screen with it always on, chip 1.9 W and
  self refresh off; with it off, 0.9-1.2 W and PSR2 on (a fixed 48 or 60 Hz mode saved nothing
  more). 24 fps video fullscreen: fixed 120 Hz 10.05 W, variable 9.44 W. Self refresh comes
  back when the fullscreen window goes. `vrr = 2` would also turn it on for a still fullscreen
  window, which costs self refresh for nothing. mpv says "video"; browsers say nothing, so
  their fullscreen video stays at the fixed rate.

## The lid boundary

`mars-clamshell` still owns the lid: it turns the panel off under a shut lid with another
screen connected, and back on when the lid opens. So while `/proc/acpi/button/lid/*/state`
says closed, core never sends a rule for the built-in panel, a screen mirroring it is sent as
a screen of its own (so `mirroring` is false: it comes from the rules in force), and the
panel's saved `use` is published as it is. monitors.lua never
turns the built-in panel off (a login without the other screens would have nothing lit); a
panel turned off on purpose is turned off by core when it applies the layout at start.
With no other screen, a shut lid does what `[idle] lid` in settings.toml says (Settings > Lock
& Sleep, idle/CONTEXT.md); with one, this module's "a shut lid sleeps" choice decides.

## Trials

A tried change lives only in memory; arrangement.toml and monitors.lua keep the saved layout.
Changes made while a trial waits join the tried layout and are kept or undone with it. A trial
goes back when `settings.window`'s generation changes (a window starts or ends), and core applies the saved layout of the
connected set at every start, so no tried change outlives the window or core.

## Identity and names

An id is `MAKE MODEL SERIAL` (empty words left out), so a screen keeps its place on another
port; two connected screens with the same id get ` on CONNECTOR` added, and a screen reporting
none of the three is its connector. Names: the built-in panel is "Built-in display"; else the
model, with the make's first word in front when the model doesn't start with it; a model that
is only a code (`0x4189`) gives "MAKE display". The diagonal in `detail` comes from the EDID
size, left out past 2.5 m (TVs report nonsense).

## Sizes

`best` is mars-clamshell's density rule: ppi / 150 for the built-in panel, ppi / 110 for
others, 1.5 for a 4K screen without a believable size (else 1), clamped to 1..3, then the
nearest of the scales in twentieths that give whole logical pixels. `sizes` are the five such
scales around `best`; a scale in use that is not among them takes the place of the one
farthest from `best`.

## A new screen

`new_screen = "ask"` extends at once and posts a note (`notify.post` with actions `Extend` and
`Mirror` and `answer_to: "arrangement.answered"`); Mirror switches it without a trial, and a
note left alone leaves it extended.

## Phones and tablets beside the screens

- mars-link (`org.mars.Link`, object `/org/mars/Link`, interface `org.mars.Link1`) lists the
  linked devices that told the laptop their display: `Pointers()` rows `(key, name, route,
  width, height, rotation, width_mm, height_mm, corners, cutouts, folds, bluetooth, link)`, sizes as the device
  is turned now (logical px; mm 0 when it reported no density), and `PointersChanged()` on any
  change, every rotation included. `PlacePointers(a(siiii))` hands it where each device sits in
  Hyprland's layout, for the pointer barrier; it keeps that in memory only, so core sends the
  whole set at start, on every change and again for each new owner of the name. The service
  may be missing or older (`UnknownMethod`): then there are no devices. Calls carry
  NO_AUTO_START, through the `link` module's one client (`link/service.rs`). This is followed
  here, not in the `link` module, so the placements and the
  layout they hang on have one owner; signals count only from the name's current owner. A dev
  core reads but never calls `PlacePointers` (the real core owns the barriers).
- Displays: `Displays()` rows `(key, able, state, detail)`, state `off`, `starting`, `on` or
  `paused`, and `DisplaysChanged()`, followed like `Pointers` (same owner rule, NO_AUTO_START;
  `UnknownMethod` means no device is able). Each device's `display` is its row, or `able`
  false and `off` without one. `arrangement.display {id, on}` calls `SetDisplay(id, on)` from a
  spawned call so the loop isn't held; its refusal words become the `failed` error. Never
  saved; a dev core refuses it like every acting command.
- Faces: `Faces()` rows `(key, colours)` and `FacesChanged()`, followed like `Displays`. Each
  device's `face` is `{colours}` or null; the UI draws it in `DeviceOutline`.
- Screens: `Screens()` rows `(key, screen)` (the `Pointers` row's shape part) for every paired
  device whose screen mars-link has kept, linked or not. Read with `Pointers` on every
  `PointersChanged`, which also fires when a device's display turns on or off (then both give
  the size of the output Hyprland made for it). They go out as `paired`
  `[{id, screen, face}]` beside `devices`, so a device that is away is still drawn with its
  own shape and face; `paired` never joins the picture. An older mars-link without `Screens`
  (`UnknownMethod`) leaves it empty.
- `bluetooth` is `off` (the laptop's Bluetooth pointer isn't running), `unpaired` (no bond has
  claimed for the device), `paired` (bonded, not reachable now) or `reachable`; an unknown word
  reads as `off`. A device with no route can't take the pointer: `pointer_able` false and
  `pointer_note` says why (cable for `off`; not paired yet; not connected). `can_pair` is true
  for `unpaired` and `paired` without a route. `arrangement.pair_bluetooth {id}` calls
  `PairBluetooth(id)` inline (it answers at once) and remembers, in memory, that the device was
  asked at that `bluetooth` state: `pair_asked` is true, and the note turns to "Accept the
  request on NAME" (`unpaired`) or "Waiting for NAME to connect" (`paired`), until the state
  or the route changes or the device goes. A false answer is `unavailable`. The saved
  `pointer` choice is never touched by a missing route; mars-link simply has no way to arm it.
- `bluetooth_paired` is true for `paired` and `reachable`. `bluetooth_audio` is true when
  mars-link's `BluetoothAudio()` (read wherever `Pointers()` is) lists the device; an old service
  without the method reads as empty. `arrangement.device {id, bluetooth_audio}` calls
  `SetBluetoothAudio` inline and publishes nothing itself: mars-link's `PointersChanged` brings
  the new list. A false answer is `unavailable`. `pointer` and `bluetooth_audio` are separate
  asks; `pointer` wins when both come.
- `pointer` is one switch over two places: the saved choice (which devices `PlacePointers`
  gets) and mars-link's `PointerSharing()` (memory only, and off for every device after a
  capture that was cut short), read wherever `Pointers()` is. A device shows `pointer` true
  only when both say so (an older mars-link without the method counts as sharing), and
  `arrangement.device {id, pointer}` writes the choice, then calls `SetPointerSharing`, so
  either one being off reads as off and turning it on clears both. The Devices panel's Pointer
  tile reads and calls this same switch.
- A device's second line is the UI's (`Format.linkName(link)`, plus "Pointer over Bluetooth"
  for that `route`); core sends `link` and `route`, never words for them.
- Every row is shown, with or without a route (a linked device nearby belongs in the picture;
  it leaves when mars-link drops it). `devices` never join `things`: a device is
  no screen to Hyprland.
- Size: its millimetres at the logical px per mm of the screen at the root of its chain (that
  screen's logical diagonal over its EDID diagonal), so a tablet is drawn as big as it is beside
  the laptop, and a phone beside that tablet at the same scale; its own logical size when either
  is unknown. mars-link maps the pointer through
  whatever rect it is sent, so the size only has to be the one shown. The device's own screen
  goes out as `screen` (`DeviceScreen::json`): logical size and rotation as held now, and the
  shape (corners, camera cutouts, folds) as fractions of that size, so any drawing size works.
  The same record is the pairing's `asking.screen` and `link.devices`' `screen`: one builder,
  so no surface can draw a device turned differently.
- A place is an anchor, not a point: what it sits against (a screen, or another device, so a
  phone | tablet | laptop row is a chain), the side, and `along` (the offset of its leading edge
  from that thing's), saved under `[devices."KEY"]` (with the name, for a person reading the
  file, and `pointer`), not per set of screens. A screen is `beside = "SCREEN-ID"`, as every
  file has said since devices came; a device is `beside_device = "KEY"`. The rect is worked out
  from the anchor and the current size on every publish, so a screen moving, the origin moving,
  a parent device moving or a turned tablet keep it attached. Only a drop or a first sighting
  writes an anchor; a device that would overlap something (after a turn, a layout change,
  another device) sits at its nearest free spot beside a lit screen or a placed device
  (`snap`) for as long as that lasts, and its anchor beside a screen that is off is used beside
  the main one, both without rewriting the file. Screens never make room for devices.
- Placement is a tree walk (`chains.rs`): devices on screens first, then the devices on those,
  and so on; within one level, file order. A device whose parent device is not shown (not in
  `Pointers`) takes that parent's own anchor (same thing, side and `along`), as far up as it
  takes, without rewriting the file: tablet away, the phone sits where the tablet would. A loop
  only a hand-edited file can hold (a device that ends up beside itself) is broken by placing
  its first device that hangs on another waiting one beside the main screen with its own side
  and `along`.
- Devices claim spots in that order and a drop moves its device first in the file, so of two on
  one level the one dropped last keeps the spot it was dropped on and an overlapped one moves.
- `snap` has one set: what a moving thing can land against is also what it must not overlap.
  For a device that is the lit screens and every other placed device, except the dropped
  device's descendants, which are left out entirely: they move with it, and nothing can be
  anchored on itself or on something hanging from it, so the file never holds a loop.
- `beside` in the topic is `{kind: "screen"|"device", id}`, the thing the rect was worked out
  from (after skipping parents that are away; a screen that is off reads as the main one), or,
  when it had to move off an overlap, the thing it now touches most. So the page finds the same
  descendants core leaves out of a drop, and the pointer note follows what it really touches;
  the file keeps the anchor it was dropped with.
- A device whose chain to its screen passes through a device with `pointer` off can't take the
  pointer (mars-link gets only the devices whose `pointer` is on, and hops only between devices
  it was sent): `pointer_able` is false and `pointer_note` reads "Reached through NAME, whose
  pointer is off" (the nearest such device), unless the device has no route of its own, whose
  note comes first. It stays placed and drawn, and its own `pointer` choice is kept and sent.
- New device: right of the rightmost thing (screen or device) in the main screen's row (sharing
  some of its height) with nothing on its right, bottoms level, against that thing; else the
  nearest free spot.
