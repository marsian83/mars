# Pointer sharing (universal control)

The laptop's pointer and keyboard moving onto a placed device past a screen edge. The logic
(crossing, homing, hand-backs, HID reports) is `../../../pointer` (its CONTEXT.md); this folder
runs it in the daemon: the capture through the InputCapture portal, the reader of the captured
input, the HID route over the cable, and the safety nets.

## Shape

- `mod.rs`: `start(state_dir)` (only with radios on, and not with `MARS_LINK_CAPTURE=off`)
  spawns the driver thread and the portal task and returns `Running` (`stop()` at daemon
  shutdown: hand back, close the session, wait up to 1 s). `Universal` is the cheap handle the
  rest of the daemon uses: `event` (board changes from `pointers.rs`), `cable_linked` /
  `cable_unlinked` (from `cable.rs`), `holder`, `sharing` / `set_sharing` / `forget`.
- `sharing.rs`: which devices the pointer may cross to. `AllBut(withheld)` (the start: every
  device, less the ones turned off) or `Only(shared)` (after a cut-short capture: none, plus the
  ones turned on again). Kept as an exception list rather than a list of keys so a newly paired
  device shares by default without this side knowing the paired set; `PointerSharing()` filters
  the paired keys through it. Forgetting a device drops it from either list.
- `driver.rs`: `Driver` owns the `Pilot` and runs on its own thread (`drive`): a std channel of
  `Input`s, a tick every 50 ms whatever arrives, but only while something waits on time
  (`needs_ticks`: a barrier armed, a device holding the pointer, a stray capture, a failure
  pause); with none of them it sleeps until the next `Input`, and only an `Input` can start one.
  It takes what is queued at once (up to 256), merges motion that follows motion, and handles
  each. Captured input carries the reader's
  receive time: older than `INPUT_LAG_LIMIT` (300 ms) when handled → `Event::FellBehind`
  (hand back). `Backlog` counts the reader's input in the queue: past 512 the reader drops
  motion and scroll, never keys or buttons. It decides what is armed (`Targets`): the devices
  that are `Crossing::ready()` (display known, placed, route listening) and the displaying
  ones with their outputs (`Crossing::shown()`), both only where sharing covers them, sorted,
  while no failure pause runs; a change sends `Capture::arm(targets)` (no ready device = close
  the session) and tells the crossing the same set (`set_reachable`: a hop goes only to one of
  them; a set that leaves the visited device no way home hands back, `Why::Stranded`). A hop
  (`Why::Hopped`) unregisters the keyboard on the device left and registers it on the next; the
  capture and the stall guard carry on, and the visit-limit guard is fed only on an arrival
  from the laptop, so it runs from the first device of the chain. Generic over `Sink` (HID) and
  `Capture` (portal) so tests drive it with fakes.
- `portal.rs`: the async side (ashpd 0.14, legacy `CreateSession`: xdph 1.5.0 is version 1).
  Idle until a non-empty `Arm`; then a session (keyboard + pointer), `ConnectToEIS`, the reader
  started and its seat bound (2 s, else failure), the four signal streams, zones (sent on to the
  crossing as `Event::Screens`, ahead of any entry), barriers from `edges::barriers` (the ready
  places, and the outputs of displaying devices for devices placed beside them), `Enable`,
  `Armed(Some(n))` to the driver. Every portal call has a 3 s limit.
  Before `SetPointerBarriers` each line is checked against `hyprctl -j monitors`
  (`Hyprland::screens`, enabled monitors in logical px) with `edges::valid_for_hyprland`: one
  Hyprland would refuse is skipped and logged once (asking it would be a protocol error that
  kills xdph's connection). Every barrier refused (a stale zone set) → zones asked again once.
  A new placement while captured waits for `Deactivated` or our own `Release` (xdph 1.5.0 sends no `Deactivated` after one); `ZonesChanged` and `Disabled` re-arm
  300 ms after the last of them (`Rearm`: the screens settle first). `Activations` follows the
  ids (Hyprland's only grow, by 5): an `Activated` at or below one seen or ended is stale and
  ignored, a `Deactivated` ends only an activation at or below its id. `Activated` maps its
  barrier id (else the barrier the cursor sits on, else the only one), then `Barrier::entry`
  picks the device along that side, to `Entered`; captured at no known barrier → released at
  once. A side skipped because another screen touches it is logged once per device and side.
  Release always carries an activation id (xdph refuses one without it): the current one, else
  the newest seen, else 0 (Hyprland releases whatever id it gets), and then no cursor. The
  cursor is put back with `Hyprland::cursor_to` (hyprctl, 2 s limit, killed on drop) in its own
  task, never awaited in the loop. Signals are matched to the session by its path (through
  `Session`'s Debug, the path is private in ashpd).
- `reader.rs`: the libei receiver on a blocking thread (reis 0.7, no tokio stream: it missed
  wakeups in testing). Its own handshake with a 2 s limit, poll every 100 ms, flush after
  every batch, `Alive` every 100 ms even with no input. Binds pointer, keyboard, scroll and
  button. Scroll is summed per frame; a frame with discrete steps sends only those. Each input
  is stamped when read and passes `Backlog::admit`. Ends with `Read::Ended` (EOF, disconnect,
  protocol error, stop flag). Never logs keys.
- `hid.rs`: `HidPort` (one device's HID: reports, keyboard on/off) and `HidPorts` (device key →
  port, shared with `cable.rs`); `HidSinks` is the `Sink`. The cable's port is the accessory
  device itself (`nusb::Device`, blocking control transfers on endpoint 0, 1 s limit each),
  beside the bulk link on the same accessory. A send that took over 100 ms (`SLOW_SEND`) counts
  as failed: the crossing hands back. Bluetooth (`../bluetooth.rs`) plugs in as another
  port through `Universal::offer_port` / `withdraw_port`: added only when no port is there
  (the cable wins), removed only if it is still the one offered; each sends `Listening`.

## The cable route

- When a cable link is up (`cable.rs`, after `accept_cable`), `cable_hid.rs` registers the
  accessory mouse (HID 1) on that USB device in a task, asking again every 5 s while the device
  refuses (it STALLs the request: logged once per distinct refusal, naming the request);
  only once it takes is the device `Listening` and its route `cable`. Until then the cable
  takes nothing: a Bluetooth port offered meanwhile is kept (`offer_port`), else no barrier.
- The registration can't be done before the accessory switch: the switch re-enumerates, and
  f_accessory's `acc_disconnect` drops every HID on a USB disconnect.
- The keyboard (HID 2) is registered when the pointer arrives and unregistered when it leaves:
  Android hides the on-screen keyboard while a hardware keyboard is attached, and
  decided 2026-11-21: the keyboard is there only while the pointer is.
- The link ending: the retrying task is stopped; only if the cable had taken the pointer,
  `LinkLost` + not listening (hand back at once), the port dropped, both HIDs unregistered
  (best effort; the device may be gone). A visit over Bluetooth outlives a cable drop.
- Each cable route change emits `PointersChanged`.

## Hand-backs and safety nets

A capture once held the keyboard and pointer for 3 minutes. Nothing here may depend on input
arriving. In order of escalation:

1. The crossing's own (pointer CONTEXT.md): push back 40 px, Escape held 3 s, 30 s quiet,
   reader silent 1 s, link lost / not listening / unplaced, a failed send.
2. `MARS_LINK_CAPTURE_LIMIT=SECONDS`: each crossing hands back after that long (`Why::Limit`),
   and a separate guard thread stops the daemon at limit + 2 s if the loop didn't.
3. Reader silent 1 s or ended while armed, a report that did not reach the device, or the portal
   failing: hand back, close the session, arm again after 5 s (doubling to 5 min; reset by a
   manual hand-back, or by an arm that stayed up 30 s).
4. Stray capture: input arriving while no device holds the pointer (the `Activated` signal
   lost, a release ignored). Kept up for 400 ms → release; 1.5 s → close the session; 2.5 s →
   stop the daemon. A gap of 250 ms resets it, so the few events after a normal hand-back
   don't count.
5. The driver loop stuck while a device holds the pointer: `StallGuard` (3 s) stops the daemon.
   A panic on the driver thread drops the guard while unwinding, which fires it at once
   (`pointer/src/stall.rs`): the daemon stops. A panicking reader goes silent (3.); a panicking
   portal task leaves releases unanswered, so input keeps coming with no holder (4.).
   `panic = "abort"` was not set: Cargo can't scope it to one package, and the Android library
   shares the profile (a panic in one of its tokio tasks would then kill the app).

Two guards firing at once exit only once (`stop_everything` holds a flag).

Stopping the daemon for 2, 4 or 5 writes `capture-stopped` (the reason) in the state folder and
exits with 3: the bus connection closes, the portal closes the session, the compositor lets go.
While that file exists, sharing starts off for every device (`Sharing::Only` of none);
`SetPointerSharing(KEY, true)` deletes it and turns that device on; the others stay off until
turned on too.

## Switches

- `MARS_LINK_CAPTURE=off`: nothing here starts (no HID registration, no portal).
- `SetPointerSharing(KEY, b)` / `PointerSharing()` on D-Bus, per device: a device turned off
  gets no barrier, and one holding the pointer when turned off hands it back. Memory only, as
  the single switch was: a restart shares with every device again (unless latched).
- On by default, but nothing is armed until the shell places a listening device
  (`PlacePointers`).

## D-Bus

`PointerOn() -> s` (the device key holding the pointer, "" for the laptop) and the signal
`PointerMoved(s)` on each change; `PointerSharing() -> as`, `SetPointerSharing(s, b)` (the
shell's Devices panel has a Pointer tile per device).

## Constraints on barriers

Barriers are whole screen sides (Hyprland's rule, `../../../pointer/CONTEXT.md` `edges.rs`); a
partial side made Hyprland end xdph's connection. xdph 1.5.0 ignores the release's cursor
position: the laptop pointer comes back where it was captured.

## Tests

`driver_tests.rs` drives `Driver` with fakes: no barrier without a route, sharing off/on, only
the device turned off losing the pointer, a hop to a chained phone (keyboard moved, capture
kept), a phone with sharing off as a wall, safety nets on the second device, the tablet turned
off bringing the pointer home from the phone, the visit-limit guard not restarted by a hop, a
displaying tablet armed with its output only while shared,
keyboard only while visiting, each hand-back, reader silence with and without a visit, an old
session's end ignored, the stray escalation, a short burst not counted, the visit limit, a failed
report keeping the pointer home for the pause (a device gone from USB counts as ready for a moment
longer, and each push sent the pointer onto it again), late input, the backlog, motion merging, the pause reset after a healthy arm, and the real `drive`
loop on a thread releasing a stalled reader within ~1 s. `portal.rs` tests finding the crossed
barrier, activation ids out of order, the release id, the re-arm wait, skipping a barrier
Hyprland would refuse and asking again once; `reader.rs` the scroll frames; `hid.rs` the ports
and a slow send.
