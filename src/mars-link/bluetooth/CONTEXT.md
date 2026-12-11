# mars-link-bluetooth

The laptop as a Bluetooth LE keyboard and mouse (HID over GATT) to paired Android devices: the
route the pointer takes onto a device when no cable is plugged in. The daemon (`../daemon`,
`src/bluetooth.rs`) starts it and plugs each reachable device into pointer sharing as a HID port
(`../daemon/src/universal/CONTEXT.md`). Android needs no app for the HID part; the mars-link app
only bonds, claims, and tells what it sees.

Constraints found by testing the Bluetooth LE keyboard-and-mouse and edge-crossing paths:

- The GATT database is registered once per bluetoothd and stays identical, handles included:
  re-registering a changed database under a bonded tablet hung it at "Connecting…" and pairing
  then looped. `gatt.rs` has a fingerprint test; changing the database is a decision.
- "Not subscribed" is "not reachable": after an LE reconnect the tablet once silently stopped
  being a mouse.
- Pair over LE from the device's side, never classic (the tablet remembering the laptop as
  DUAL looped). Recovery from a looping pairing: `bluetoothctl power off` / `power on`.

## Shape

- `gatt.rs`: the database as data. HID service at handle 0x8000 (HID Information, Report Map
  = `report::bluetooth_report_map()`, Control Point, mouse and keyboard input reports with a
  Report Reference each), Battery at 0x8010 (the laptop's own battery percent), and a link
  service at 0x8020 with one write-only "claim" characteristic (random UUIDs, nothing readable).
  Every handle is fixed: BlueZ builds the database in the order objects arrive, and the CCC
  descriptor BlueZ adds lands right after its value. High handles stay clear of BlueZ's own and
  PipeWire's services. No Protocol Mode and no boot reports: Android then uses report mode.
  Device Information is BlueZ's own (PnP 1d6b:0246, main.conf `DeviceID`), so it isn't here.
  Reads need encryption, subscribing needs encryption, the claim needs an authenticated bond.
- `routes.rs`: who hears what, pure. Per Bluetooth address: connected, bonded, and per report a
  subscription: `Live` (BlueZ handed us that device's notify socket), `Remembered` (a bonded
  device was subscribed when its link dropped) or none. Owners: address → device key, set by
  a claim. A device is reachable when it owns an address, its app saw the HID input devices,
  and both reports have a delivery: its own socket, or a broadcast while it is the only
  connected device subscribed to that report.
- `pairing.rs`: the pairing window, pure. Opened for 1 minute by a linked device's
  `mars.bluetooth.pair`; one confirmation per window; the passkey the device read from its
  own pairing request must match; with no passkey within 10 s, only the window's first request
  is confirmed, and that bond must claim within 2 minutes or it is removed. Asking again while
  its window is open changes nothing (no longer, no reset); no window opens within a minute of
  a confirmation, nor a fourth one for a device within 10 minutes, nor for a device whose
  claimed address is bonded here unless its last `mars.bluetooth.state` said `bonded: false`
  (it lost its side of the bond).
- `state.rs`: `bluetooth.json` in the daemon's state folder (0600): a random 16-byte token per
  device key, the owners, `sound` (the device keys allowed to play their sound here, below),
  and the bonds waiting for a claim (BlueZ path → wall-clock deadline),
  so a restart (of the daemon or bluetoothd) still removes a bond that never claimed; at start
  each gets what is left of its wait, at most 2 minutes. An entry goes when its bond claims,
  is removed, or disappears. Written through a rename.
- `shared.rs`: the hub behind one mutex (routes, sockets, pairings, BlueZ's devices seen) and
  the channels out: reachable keys (a watch), broadcasts, packets for the link.
- `bluez/app.rs`: the GATT application on the system bus: our own ObjectManager at
  `/org/mars/Link/hid` (zbus's returns a HashMap, so the order would change per run),
  services, characteristics, descriptors. `AcquireNotify` (the `NotifyAcquired` property is
  listed only for the reports) makes a SOCK_SEQPACKET pair per device and report, keeps ours
  (non-blocking) and watches it: a hang-up waits 500 ms for BlueZ's Connected=false and then
  counts as unsubscribed only if the device is still connected.
- `bluez/agent.rs`: `org.bluez.Agent1`, capability DisplayYesNo, registered and made default
  only while a window is open (BlueZ falls back to the previous default after). Answers only
  bluetoothd's name owner; refuses PINs, passkey entry, Just Works and service authorisation.
- `bluez/advert.rs`: a connectable advertisement, separate from the presence marker. While a
  window is open it carries the presence UUID (the app finds the laptop by it), 100-150 ms;
  while a linked, claimed device is not connected it carries nothing (Android reconnects to a
  bonded HID device by address), 150-300 ms; otherwise off. No name, no appearance, not
  discoverable.
- `bluez/follow.rs`: the loop: BlueZ's name owner (a restart forgets every subscription and
  registers again), Device1 changes, devices added and removed, a 1 s check that registers the
  agent and the advertisement as wanted and removes unclaimed or forgotten bonds. Nothing is
  called while org.bluez has no owner, so bluetoothd is never started by D-Bus activation.
  The signal streams are read by their own task, never by the one that calls BlueZ: zbus
  stops reading the socket once a stream holds 64 unread messages, so a call awaited while
  Device1 changes pile up (RSSI from every device nearby, a bond being removed) never gets
  its reply, and the system connection, shared with systemd and the group unit, stops for
  good.
- `port.rs`: `Port`, the sending side (sync, from the pointer thread): a report goes to the
  device's socket with `MSG_DONTWAIT`, or as a broadcast (the characteristic's `Value`
  changes, BlueZ notifies every subscriber), or nowhere (false: the crossing hands back).
  `here(device, bool)` sends `mars.pointer.here`.

## A device's own sound stays on the device

Android pairing over LE derives a classic bond as well (the tablet's bond is `LE` and `BREDR`
both), and with it the phone sees the laptop's A2DP sink and HFP roles (PipeWire's) and sends
its media and calls here, as to a speaker. Refused by default, allowed per device:

- A bonded device that owns an address is kept `Trusted` = allowed (`Bluetooth::allow_sound`,
  saved in `sound`). Untrusted, BlueZ asks the default agent before any incoming profile
  connection, and there is none outside a pairing window (ours and the shell's refuse service
  authorisation), so A2DP, AVRCP and HFP from it are turned away. The LE HID route needs no
  authorisation. The shell's Bluetooth panel trusts what it pairs; that is how an earlier
  classic-only bond played its sound here.
- A safety net for connections the laptop starts (the shell's Connect, WirePlumber): a
  `MediaTransport1` object under such a device makes the loop call `DisconnectProfile` for every
  audio profile (A2DP, AVRCP, HSP, HFP). Each trust change and disconnect is tried at most
  once per 5 s while it is still wanted.
- Devices nobody claimed (headphones, anything paired by hand) are never touched.

## Why broadcasts exist at all

BlueZ (5.88, `src/gatt-database.c`) calls `AcquireNotify` with the device only when a CCC write
changes its stored value. For a bonded device the stored value outlives the link, and Android
(`bta_hh_le.cc`) does not write the CCCs again when it reconnects from its cache. So after an
ordinary reconnect there is no socket for that device until something changes the database's
CCC state (bluetoothd restarting, or our app being registered again, which sends Service
Changed and makes Android discover and subscribe afresh). Until then the only way to reach it
is a broadcast, which every subscribed connected device would hear: allowed only while it is
the only one. With two devices connected and one of them reconnected, that one is unreachable
over Bluetooth. A BlueZ change (call `AcquireNotify` again when a bonded device with a stored
CCC reconnects) would remove this.

## The link packets

Laptop → device:
- `mars.bluetooth` `{address, alias, token, ask}` when a link opens (on `mars.capabilities`),
  to a linked device not greeted since the app was registered (the daemon's 1 s check, e.g.
  after bluetoothd restarted), and on `PairBluetooth` (Arrangement) with `ask: true`. Only while
  the app is registered with BlueZ. `address` is the adapter's identity address, `alias` its
  Bluetooth name.
- `mars.pointer.here` `{here}` when the pointer arrives on / leaves the device (the HID port's
  keyboard switch).

Device → laptop:
- `mars.bluetooth.pair` `{}`: the app is about to bond; opens the window. Then
  `{passkey}` once it reads the numbers from its own pairing request.
- `mars.bluetooth.state` `{bonded, input}`: on every change; `input` is whether Android has an
  input device from the laptop (vendor 1d6b product 0246, or named after the alias); `bonded`
  false lets a device bonded here open a pairing window again.

## The app's side (the app's source, `backends/mars/BluetoothHid.kt`)

- On `mars.bluetooth`: bonded to that address → open a GATT client (autoConnect) and write the
  token to the claim characteristic on every connection. Not bonded and not declined before
  (or `ask`) → send `pair`, scan 30 s for the presence UUID (waiting for Android's scan limit
  when it is reached), connect over LE to the first connectable result, then `createBond()` on
  that connection (so it can't go classic). The bond must be asked for: one Android starts by
  itself, for a protected write, never gets its keyboard and mouse connected. Android
  shows its "Pair with …?" dialog with the numbers: one tap, once. The passkey from
  `ACTION_PAIRING_REQUEST` (BLUETOOTH_CONNECT is enough to receive it) goes to the laptop.
  Declining is remembered until the laptop asks again.
- On `mars.pointer.here`: `requestConnectionPriority(HIGH)` (11.25-15 ms) at once; BALANCED
  30 s after the pointer left. BlueZ has no per-link interval control for a peripheral, so the
  central (the device) sets it.
- First run asks BLUETOOTH_SCAN and BLUETOOTH_CONNECT together (one "Nearby devices" prompt).

## The on-screen keyboard

The cable presents the keyboard only while the pointer is on the device. Over Bluetooth that
can't be done without slowing the hop: Android's HID host uses only the first HID service of a
device (`bta_hh_le.cc`, b/286413526), the report map is read once and cached with the bond (and
the database must not change), and the input devices exist as long as the HID connection does.
Dropping the link to hide the keyboard would make every hop wait for a reconnect and a
re-subscription, the very thing that failed in testing. So the keyboard stays, and the
device's "Show on-screen keyboard" switch is the answer when the user wants both.

## Tests

Unit tests per pure file. `tests/fake_bluez.rs` runs a private `dbus-daemon` with a fake BlueZ
(adapter, two devices, GattManager1, LEAdvertisingManager1, AgentManager1) and checks: the
registered objects and handles, a wrong claim refused and the right one accepted, reports
reaching only the sockets of the device that subscribed, a hung-up keyboard making it
unreachable, a reconnect reaching the remembered mouse by broadcast, `mars.pointer.here` going
out, the agent registered with the window, refusing a stranger's call, a wrong passkey and a
second confirmation, a claimed device untrusted until its sound is allowed (the stranger never
touched) and its audio profiles disconnected when a transport appears while refused, and a
forgotten device's bond removed. Nothing touches the real bluetoothd.
Addresses are logged only at debug.
