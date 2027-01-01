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
- Android's HID host settles on one transport per address and keeps it. The first connection
  attempt picks it (`btif_hh_transport_select`: classic when the HID over GATT service isn't
  known yet, as on a pairing the laptop no longer holds), `HidHostService` stores it, and
  unpairing doesn't clear it: only Bluetooth going off on the device does. A phone that once
  tried classic (`BTHH_ERR_SDP`: the laptop has no classic HID record) kept trying classic
  after a fresh LE pairing and never got its keyboard and mouse. An app can neither set the
  transport nor start the connection (both are privileged), so the cure is the owner's:
  Bluetooth off and on, then a tap on the laptop in the device's Bluetooth settings. Seen on
  Android 17 (One UI 9); the cure's second half is read from the platform source, not yet
  watched working.

## Shape

- `gatt.rs`: the database as data. HID service at handle 0x8000 (HID Information, Report Map
  = `report::bluetooth_report_map()`, Control Point, mouse and keyboard input reports with a
  Report Reference each), Battery at 0x8010 (the laptop's own battery percent, never a mouse's), and a link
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
  connected device subscribed to that report (`Facts::reachable`, the one rule behind both
  the reachable set and the `reachable` standing). `Facts` is everything known of one device
  (the bond here, the link, the subscriptions, what its app told) and `Facts::standing` the
  one state the shell shows: `reachable` first (a working pointer outweighs whatever else was
  told), then `unpaired` (also a bond here the device said it lost), `old_pairing` /
  `old_pairing_by_hand` (the device holds a bond the laptop doesn't; its app can remove it,
  or only its owner can), `away` (bonded, no link), `no_keyboard` (linked, no input devices
  on the device), `classic_tried` (the same, after the device's keyboard connection failed
  over classic), `unheard` (input devices, but a report has no delivery). `Hub::standing`
  puts `off` before all of them while the keyboard and mouse aren't registered with BlueZ.
  `shared.rs` logs a device's standing and facts at info each time they change, and its
  `Standings` watch (`connected()`: the devices whose Bluetooth link is up; registered or not,
  the adapter's alias, every linked or owning device's
  facts) is what the daemon turns into `PointersChanged`.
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
  is removed, or disappears; a removal BlueZ refuses is tried again every 5 s, while the adapter
  is on. `forgotten`: addresses forgotten while BlueZ's device list wasn't known (bluetoothd
  down, or not this person's turn), whose bonds are removed at the next sync. Written through a
  rename.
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
  BlueZ takes one app with this database: a second one is refused, and bluetoothd (5.88) then
  crashes when the adapter next goes away, at the next sleep. So nothing is registered,
  advertised or answered until `Bluetooth::take_up`, and `let_go` takes it all back and returns
  once BlueZ has let it go (5 s at most). `Turn` in `shared.rs` carries the two to the loop; the
  daemon calls them (its CONTEXT, "The Bluetooth channel").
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
- A safety net for connections the laptop starts (the shell's Connect, WirePlumber, BlueZ
  itself: see the next point), or that a phone keeps up: the loop drops the classic link of a
  refused, claimed device (`org.bluez.Bearer.BREDR1.Disconnect`, `bluez::drop_classic`) when
  either signal shows sound for it. A `MediaTransport1`
  object under the device (A2DP, and what BlueZ's own HFP makes). And a hands-free link:
  PipeWire's native HFP backend never creates a `MediaTransport1`, and BlueZ's Device1 has no
  per-profile connected state (`Connected` is true for the LE link too), so the signal is
  `org.pipewire.Telephony` on the session bus (`bluez/telephony.rs`): an `AudioGateway1` object
  per connected phone, its `Address` the device's. Read with `GetManagedObjects`, kept by
  `InterfacesAdded`/`Removed`, and read again whenever the name changes owner (WirePlumber
  restarting); the crate opens its own session connection, retried every minute while there
  is none, and without it only the transport signal works. `telephony::refused` is the pure
  decision (devices, transports, hands-free addresses, who is allowed). Each trust change and
  disconnect is tried at most once per 5 s while it is still wanted. PipeWire keeps its
  gateway (and the RFCOMM link) after `DisconnectProfile` answers success, so a refused
  hands-free link is cut once per gateway object (`Hub::hands_free_hushed`, forgotten when the
  gateway goes or comes back as another object) and its `AudioGatewayTransport1.RejectSCO` is
  set: PipeWire then turns down the call's audio link itself. Allowing the device later lifts
  that only when the gateway is made again (the next connection). "Allowed" is one yes/no
  here (`Hub::sound_allowed`).
- Why the whole classic link and not `DisconnectProfile` per audio profile, as it was until
  2026-12-21: 2 s after a bonded device's classic link comes up with no A2DP on it (which is every
  time, since its incoming profiles are refused), BlueZ's policy plugin connects all the
  device's profiles from the laptop's side ("fallback profile connection"). That is what puts a
  refused phone's `MediaTransport1` here. `DisconnectProfile` on a profile that is still
  connecting takes it from connecting to disconnected without BlueZ's "connected or failed"
  step (`src/device.c`, `service_state_changed`), so the profile stays in the device's list of
  pending connects for good, and from then on every `ConnectProfile` and `Connect` on that
  device answers InProgress (`br-connection-busy`), also after the classic link is gone, until
  `Device1.Disconnect` or a bluetoothd restart. That made every Answer fail. The bearer's
  `Disconnect` disconnects the classic profiles, empties the pending list and drops the classic
  link 2 s later (it answers only then); the LE link, so the keyboard, the mouse and the
  Bluetooth channel, stays. It answers NotConnected when classic is already down, which counts
  as done. A phone the laptop is tethered through over Bluetooth (`org.bluez.Network1`
  `Connected` true) keeps its classic link: only its audio profiles are disconnected then, as on
  a bluetoothd without the bearer interfaces (`ClassicDrop::ProfilesOnly`; `bluez::drop_classic`
  decides, for the gate and for `disconnect_hands_free` alike). Otherwise no profile is ever
  disconnected alone on a BlueZ that has bearers: that one call
  is what got BlueZ stuck (seen again on 2026-12-21, from the media-only refusal a call here
  had until then). A classic link that goes down by itself first leaves the bearer's
  `Disconnect` nothing to clear, and then only `Device1.Disconnect` empties the list.
- A third state, "call here" (`Bluetooth::call_here`, `Hub::calling`, device keys, in memory
  only): the daemon sets it while it takes or ends a call from the laptop. It is counted: each
  `call_here(true)` is one claim, the phone is unmarked when the last one is let go, so a
  late drop of an earlier call can't unmark the phone under a newer one. A call-here device is left
  alone altogether: its hands-free link is not hushed, its gateway keeps `RejectSCO` false, and
  the media link BlueZ's fallback adds 2 s after the connect stays too (a phone in a call plays
  no media, and cutting that link while it connects is what left BlueZ stuck). Everything of
  the phone's goes with the classic link when the call is released. `telephony::refused` gives
  the device paths to hush: those with a transport or a hands-free link that are neither
  allowed nor call-here. Unmarking lets the next reconcile hush whatever is still there.
- `calling.rs`: what the daemon calls to take a call. `hands_free_ready` and its watch
  `hands_free_readiness` (device keys; bonded, connected now (BlueZ `Connected`, any bearer), the UUIDs list the
  hands-free gateway `0000111f`, adapter powered, `can_take`; the adapter's `Powered` is followed through its PropertiesChanged;
  `Connected` is also true for the LE link, which is enough to say the phone is in range), `address`, `call_here`, and `connect_hands_free` / `disconnect_hands_free`, which
  take the phone's address: `ConnectProfile` of `0000111f` on the device, and the classic link's
  drop described above (found by address, so it works after the owner is forgotten). A phone
  whose sound is allowed keeps its classic link, which may carry its media: for it only the
  hands-free profile is disconnected (`DisconnectProfile` of `0000111f`), and only when the
  connect was answered (`made`): a connect that may still be running in BlueZ is left alone,
  since disconnecting a profile that is still connecting is what jams BlueZ, and an allowed
  phone may hold a hands-free link anyway. BlueZ's
  InProgress and AlreadyConnected come back as `Linked::Busy` (BlueZ is in the middle of some
  other connect to the device and made nothing for this one) / `Linked::Already`, a Failed
  that says `br-connection-page-timeout` as `Linked::Unanswered` (the phone didn't hear the
  page; worth one more try), `Linked::Made` when BlueZ answered success. `classic_link_up`
  reads the bearer's `Connected`, and `disconnect_every_bearer` is `Device1.Disconnect` (LE drops
  too, for about a second, and with it the Bluetooth channel to that phone): the daemon uses the pair when BlueZ stays busy with a phone it has
  no classic link to. Success is not proof of a hands-free link: when the phone doesn't
  answer the classic page, BlueZ falls back to connecting LE and answers success for that. BlueZ matches the UUID against a service's remote UUID, which is PipeWire's
  hands-free unit (its own UUID `111e` matches nothing), and for a connected one sends PipeWire
  `RequestDisconnection`, which frees the RFCOMM link. A service BlueZ thinks is already
  disconnected answers success and does nothing; the hush above is the net for that.
- Refusing a gateway: the loop sets `RejectSCO` first, then hushes through BlueZ. A gateway is
  recorded as hushed only after `RejectSCO` was set, so a failure is tried again with the 5 s
  back-off. The Telephony watch and `RejectSCO` share one session-bus connection. The loop
  re-reads the "call here" mark just before `RejectSCO` and before a full hush and skips both for
  a marked phone; if the mark appears while `RejectSCO` is being set, it is set back to false at
  once and the phone is not recorded as hushed. A full hush waits at most 5 s for the classic
  link's drop; where BlueZ has no bearer objects it disconnects each audio profile instead, 3 s
  at most for each. The Telephony watch re-lists gateways on any
  gateway removal, so a reused `/agN` can't be applied out of order. `call_here(false)` also forgets the phone's address in `hands_free_hushed`, so
  a gateway that outlives the call is looked at again.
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
- `mars.bluetooth` `{address, alias, token, ask, bonded, unclaimed}` when a link opens (on
  `mars.capabilities`), to a linked device not greeted since the app was registered (the
  daemon's 1 s check, e.g. after bluetoothd restarted) or greeted with another `bonded` or
  `unclaimed` (only a device that still has its token: a forgotten one is not greeted
  again), and on `PairBluetooth` (Arrangement) with `ask: true`. Only while the app is
  registered with BlueZ. `address` is the adapter's identity address, `alias` its Bluetooth
  name, `bonded` whether the laptop holds a claimed bond for the device (an app that doesn't
  hear it takes it as true), `unclaimed` whether a bond here still waits for that device's
  claim: the one confirmed in its pairing window (kept in memory with the wait; a wait
  restored after a restart has no device and is told to every linked device).
- `mars.pointer.here` `{here}` when the pointer arrives on / leaves the device (the HID port's
  keyboard switch).

Device → laptop:
- `mars.bluetooth.pair` `{}`: the app is about to bond; opens the window. Then
  `{passkey}` once it reads the numbers from its own pairing request.
- `mars.bluetooth.state` `{bonded, input, old, removable, keyboard, transport}`: on every
  change; `input` is whether Android has an input device from the laptop (vendor 1d6b product
  0246, or named after the alias); `bonded` false lets a device bonded here open a pairing
  window again. The app leaves `bonded` and `old` out while its Bluetooth is off or its
  permission is gone: Android lists no bonds then, and "not bonded" would read as unpaired
  here. `old` is true while the device holds a bond the laptop said it doesn't (`removable`:
  its app can remove it, and hasn't been refused). `keyboard` is what Android's HID host last
  did with the laptop since the app started (`connecting`, `connected`, `dropped`, `failed`; absent
  when it saw nothing) and `transport` how (`classic` or `le`). An older app sends only the
  first two.

## The app's side (the app's source, `backends/mars/BluetoothHid.kt`)

- On `mars.bluetooth`: bonded to that address, and the laptop says `bonded` or `unclaimed`
  → open a GATT client (autoConnect) and write the token to the claim characteristic on
  every connection. Bonded only on the device (`LaptopBond.old`) → an old pairing: no GATT
  client (a link on a bond the laptop lacks only fails to encrypt), `old` goes in the state,
  and on `ask` the app removes the bond and bonds afresh when Android lets it:
  `CompanionDeviceManager.removeBond` (Android 16), which needs a companion association for
  the laptop's address, so it works where Open notifications here was allowed.
  `BluetoothDevice.removeBond` is a system API. A removal Android refuses, or that takes
  over 10 s, makes the state say `removable: false`, so Settings asks the owner to unpair in
  Android's settings; the app tells the new state when the bond goes. Whether a bond is old
  is worked out from the laptop's last greeting each time (it greets again whenever its side
  changes), and a bond made or gone since that greeting is never old: the app keeps no timer
  of its own. Not bonded and not declined before
  (or `ask`) → send `pair`, scan 30 s for the presence UUID (waiting for Android's scan limit
  when it is reached), connect over LE to the first connectable result, then `createBond()` on
  that connection (so it can't go classic). The bond must be asked for: one Android starts by
  itself, for a protected write, never gets its keyboard and mouse connected. Android
  shows its "Pair with …?" dialog with the numbers: one tap, once. The passkey from
  `ACTION_PAIRING_REQUEST` (BLUETOOTH_CONNECT is enough to receive it) goes to the laptop.
  Declining is remembered until the laptop asks again.
- While the device's Bluetooth is off (Android's "Bluetooth scanning" can keep LE scans
  working then, though it lists no bonds), a greeting only tells the state. Bluetooth coming
  on does for every laptop what a greeting without `ask` does, so a device greeted while off
  claims (or bonds) then, not at its next link.
- On `mars.pointer.here`: `requestConnectionPriority(HIGH)` (11.25-15 ms) at once; BALANCED
  30 s after the pointer left. BlueZ has no per-link interval control for a peripheral, so the
  central (the device) sets it.
- The HID host's connection broadcast (`android.bluetooth.input.profile.action.
  CONNECTION_STATE_CHANGED`, a hidden class's constant, sent to holders of BLUETOOTH_CONNECT
  with `EXTRA_TRANSPORT`) is where `keyboard` and `transport` come from (`LaptopKeyboard.kt`).
  What it saw is dropped when Bluetooth goes off, since that is what clears Android's stored
  transport, and when the bond changes. The action is a protected broadcast, so no other app
  can send it.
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
out, the agent registered with the window, two people taking turns with none refused (the fake
refuses a second app, as BlueZ does) and nothing of the first left on, refusing a stranger's call, a wrong passkey and a
second confirmation, a claimed device untrusted until its sound is allowed (the stranger never
touched) and its audio profiles disconnected when a transport appears while refused, and a
forgotten device's bond removed, also when BlueZ refuses at first or the device was forgotten
out of turn. Nothing touches the real bluetoothd.
Addresses are logged only at debug.
