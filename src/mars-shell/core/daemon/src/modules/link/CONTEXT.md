# link (INTERFACE 3.1j, 3.1k)

The core half of Settings > Phones & Tablets: the devices paired with mars-link
(`src/mars-link`) and pairing a new one. The page only shows the `link` state and sends
commands.

## The service

- `org.mars.Link` on the session bus, object `/org/mars/Link`, interface `org.mars.Link1`, run
  by the user unit `mars-link.service` (Type=dbus, not bus-activated). Every call carries
  NO_AUTO_START. It may not be installed at all (a fresh machine before setup.sh built it):
  `present` is false and the acting commands answer `unavailable`.
- `Devices()` rows are `(key, name, link, last address, opens links, shows notifications, last
  linked)`; the last is unix seconds, 0 for never. The key is the device's public key
  (base64url, 43 characters), never shown. `link` is "" (not linked), "cable", "wifi" or
  "wifi_direct"; a word this module doesn't know yet counts as "wifi". `Pointers()` rows use the
  same `link` words, and `devices::Link` is the one type for both.
- One client of the service: `service.rs` (`Service` for the calls, `Signals` for the owner and
  every signal) serves this module and `arrangement`, which reads `Pointers`, `Displays` and
  `Faces` and calls `PlacePointers`, `PairBluetooth` and `SetDisplay` through it.
- `Preferences() -> (bbss)` (shares copies, direct Wi-Fi, the chosen folder or "", the usual one)
  is read at start and on `PreferencesChanged`. The folder picker is core's own (`files.pick`), so
  `link.choose_folder` waits on a person and has no time limit.
- Every topic that shows a device builds it from `Device::json`: `{key, name, link, look, ...}`;
  `link.devices` adds the per-device fields. Field names are snake_case, `key` is the device's
  key everywhere (commands take `key` too), and the wording of a link ("Wi-Fi Direct") is the
  UI's (`Format.linkName`).
- `StartPairing()` answers at once with the text the QR code holds (`mars-link:1:...`, ~175
  characters, version 9 at level M); the phone's camera opens the Android app with it. It also
  raises the laptop's Wi-Fi Direct group, and when that is up (seconds later) the service sends
  `PairingCodeChanged(s)`: the same pairing, its code now with the group's address. The QR code
  is made again from it.
- Setup (installing the app on a phone that doesn't have it): `StartSetup() -> s` opens a
  short-lived Wi-Fi network and answers with the code of the pairing beside it (opened if none
  was), `StopSetup()`, `Setup() -> a{sv}` and the signal `SetupChanged(a{sv})`; the keys are in
  `src/mars-link/daemon/CONTEXT.md` ("D-Bus") and arrive as `setup.rs`'s `SetupStatus`. The
  service keeps that pairing open while setup runs: a window that ends is opened again and
  comes as `PairingCodeChanged`, not `PairingEnded`.
- `group` in the `link` state is `GroupState() -> (ss)` (state, detail) of the direct Wi-Fi group,
  read at start, on every `GroupStateChanged` and on a new owner (which empties it); null while
  state is "" (no group running). The Settings page shows only "error", under
  "Direct Wi-Fi link". If the service
  has no such method, the read fails, is logged and `group` stays null.
- After the code is scanned the service sends `PairingRequest(name, key, model, screen)` and
  waits for `AnswerPairing(b)`; `PairingEnded` follows any end (paired, declined, timed out,
  cancelled, the device gone). `screen` is the `Pointers` row's shape part, as a struct
  `(uuuddaua(iiii)a(siiiis))`, all zero from an app that sent none; it becomes `asking.screen`
  through arrangement's `device_screen`, the same record as 3.1h's devices carry. An older service's `(ss)` is read too.
  `PairingClosesAt() -> t` (unix seconds) gives the countdown, asked with every new code: a
  setup's window that ends is opened again, so the time moves with it.
- Why a pairing ended is worked out here, since the service only says that it ended: our own
  answer decides "paired"/"declined" (AnswerPairing true and false; true with false back means
  the device was gone: "failed"); `PairingEnded` with nobody asking is "expired", with an
  unanswered device "failed" (the service ends a window when the asking device closes its
  connection). `PairingEnded` while our answer is on its way is left to the answer: the signal
  and the reply race.
  `Pinged` is ignored here: mars-link shows its own notification for it.
- Signals are matched by interface and path and taken only from the name's current owner, so
  a restarted service (new unique name) is followed through `NameOwnerChanged`, which also
  ends any pairing that was open.

## Looking again (look.rs)

- `LookNow()` (no arguments, no answer) makes mars-link look for every paired device that isn't
  linked at once, past its backoffs (announce rounds back off to 5 min; the direct group gives
  up on a channel). It names no device, so which one is "looking" is ours: the key `link.look`
  was sent for. A service without the method answers UnknownMethod: the verb fails with it.
- `Looks` lives in `Linking` beside the device list and is written onto each `Device` before
  either topic is published, so Settings and the Devices panel read one state, and it outlives
  `link.devices` going unshown. Each look is numbered: a timer (`LOOK_LIMIT`, started once the
  call was taken) or a failed call ends only the look it was started for, never a newer one on
  the same device.
- A look ends when the device's row comes back linked (any `DevicesChanged` read), when it is
  forgotten, or when the service's owner changes (looks are cleared with the device list).

## Pairing belongs to the Settings window

- Only a pairing this core opened is shown, answered or called off; a request during a pairing
  opened elsewhere (mars-link's own command line) is left to whoever opened it.
- The page sends `link.cancel` when it stops showing, and this module calls the pairing off as
  `link.cancel` does when `settings.window`'s generation changes (a window starts or ends) or it reads closed at its start,
  so a code is never left open behind a closed window or carried into a new one.
- A pairing that ends "paired" stops what must stop at once: the service already closed its
  window, but a setup run may have opened another beside it (`CancelPairing`), and a setup
  network this core opened stops. The ended pairing itself stays published until `link.pair`,
  `link.cancel` or the Settings window coming or going, as the other endings do: state sent to
  a lagging client is coalesced, so calling it off at once could leave that client seeing only
  the final null and never "Paired". The page folds the card itself `pairedHoldMs` after it
  reads "paired" and sends nothing then. Calling off a "paired" end makes no service call (that
  `CancelPairing` was already sent), and a `link.pair` or `link.setup` right after waits for it
  to finish before `StartPairing`/`StartSetup`: landing later, it would close the new code.
- Called off while `StartPairing` is still running, the pairing is closed as soon as the service
  answers (a generation number tells the late answer apart). `StartPairing`, `StartSetup` and
  those closings take turns (`pairing_turn`): `CancelPairing` and `StopSetup` name no pairing, so
  one sent for the old pairing after the next one opened would close that.
- `PairingEnded` while the code is still being made is ignored: it can only be about an older
  pairing. A new code redraws only the pairing it came for (the generation number again).
- `link.setup` is `link.pair` with the setup network: the pairing it opens (or the one already
  open) belongs to this core, so the phone that pairs from the setup page is asked about here.
  The setup itself is shown whoever started it, but only one this core opened is closed by
  `link.cancel` (and so by the Settings window going away), or by a pairing that ended "paired". A late `StartSetup` answer after it
  was called off stops setup and pairing again.
- The setup's Wi-Fi QR code is made only when its text changes (a new network); progress
  updates (up to 4 a second during a download) reuse the rows.

## Sound (sound.rs)

The same service gives each linked device whose app has audio a speaker and a microphone node
in PipeWire (`src/mars-link/audio/CONTEXT.md`). This module only reads and relays;
the nodes themselves are listed by `audio` like any other. It sits here, not in `audio`,
because everything about the D-Bus name, its owner and its signals is already here, and `audio`
has no bus at all.

- Topic `link.sound`: `{present, nodes, together}`. `nodes` is keyed by node name (the key
  `audio.sinks` and `audio.sources` rows carry as `name`), each `{kind, device, name, note,
  trouble}`; the Sound panel looks a row up there. `note` is the short subtitle for a state that
  needs the person (`allow`: "Tap Allow on NAME"; a microphone `starting`, `busy`, `denied`);
  `trouble` makes it an error line. A state with nothing to say has an empty note, and a row
  whose node name is "" lists nothing. `together` is `{sinks, description}` or null: fewer than
  two sinks is no together output, whatever the service says.
- `Sound()` and `Together()` are read at start, after every `SoundChanged` and on a new owner
  (which empties the topic first). Reads are numbered like the devices' and an older answer never
  replaces a newer one.
- `link.together {sinks, description}` calls `SetTogether` (a command that acts: refused in the
  dev profile and observe mode) and shows what the service then reports. The service keeps the
  list; the panel keeps the person's own picks while its page is open, because one pick is no
  together output and the service drops it.

## Devices: bar icon, panel, shelf (reach.rs)

`link.bar`, `link.devices` and the commands behind the Devices panel and the drop shelf (INTERFACE
3.1k). `Reach` owns that state; `Linking` hands it the device list, the speakers that are on
and the service's owner, and passes on the signals and verbs that are its.

- Nothing costs while unused: `link.bar` is null while no device is linked, and the arrangement
  topic is followed only while a device is linked or the panel shows. `link.devices` is built only
  while `ui.shown` has the surface `devices` (the panel) or `devices.shelf` (the shelf): either
  one keeps it live, so closing one doesn't starve the other. Becoming shown publishes at once
  from what is held, then sends `AskDeviceInfo` and reads `DeviceInfo`, `Cameras`,
  `MicrophoneSource`; while hidden their signals are dropped. The withheld cameras are unknown
  (every `webcam` false) until `Cameras` answers, and again after mars-link's owner changes (an
  answer asked of an earlier owner is dropped, by an owner generation); a failed read keeps what
  was known. The hot
  battery line is `util::charge::HOT_AT_CELSIUS` (40 °C), beside the low (Lock & Sleep's
  `warn_at`, idle/CONTEXT.md) and critical levels. The panel's
  value stays as last built while hidden (no flash of empty rows on open).
- Screen, face, kind and the Extend Display state come from the `arrangement` topic, which
  already reads `Pointers`, `Displays` and `Faces` (`modules/arrangement`): one reader of each.
  `screen` and `face` are copied from it untouched, so every surface gets the one record
  `device_screen` builds (the drawing rules are in ui/qml/design/CONTEXT.md). `kind` (only the
  bar glyph's) is read from that `screen`. A device that never told its screen has no
  arrangement row, so it is a phone with no screen, no face and no Extend. A device with no
  `devices` row there is drawn from its `paired` row (last-known screen and face, from
  `Screens()`), with no Extend.
- Devices out of reach (paired, not linked) follow the linked ones, drawn from their kept
  screen and face with only `seen`. `seen` is mars-link's `lastLinked` and `blocked`'s "app"
  its `unable`, both in the `DeviceInfo` rows (src/mars-link/daemon/CONTEXT.md, "D-Bus"), which
  mars-link marks changed when a device links, unlinks or tells new capabilities. Extend is also
  "app" while the device has no `display` in `arrangement` (it never told its screen), so
  `extend.able` is always `blocked.extend == null`. The pointer has no app gate; it is
  "route" while its `arrangement` row says `pointer_able` false (no cable or Bluetooth way in).
- `pointer` is the `arrangement` row's `pointer` (false with no row; `blocked.pointer` is then
  "app", as for Extend): one switch with Settings > Arrangement, so the panel never holds its
  own copy of `PointerSharing` and has no pointer verb. The tile calls `arrangement.device`.
- `silent` is mars-link's (`DeviceInfo`): a device that vanished without closing its link stays
  linked for up to 40 s, and the ask sent on becoming shown is what finds it out within 3 s. It
  stays `reachable`, since a phone slow to wake is linked all the same.
- Transfers: `Transfers()` at start and on a new owner, then `TransferChanged`. Rows only carry
  ids and bytes, so a file's name comes from what `link.send` sent (the reply's id may arrive
  after the first row: names wait for their row) or, received, from the saved path. Rows the
  service no longer lists after a restart turn "failed". Finished rows stay until
  `link.clear_transfers`. `used` (last send or transfer per device) is memory only.
- `link.send`: a picture URL is fetched only over https (`util::download`), into
  `$XDG_CACHE_HOME/mars/link-send/<random>/`; whether the drop was a picture comes from the
  `drag` topic's `image`, which the hypr module keeps after the drag ends. mars-cleanup's job
  `link-pictures` bounds that folder. No urls and no text opens the portal file chooser (no command timeout).

## Tests

`tests/link.rs` against a stand-in `org.mars.Link` (`tests/common/link.rs`) on a private bus.
Never against the real service: `StartPairing` raises a system Wi-Fi group, `StartSetup` takes
the Wi-Fi card for an access point, and `Forget` unpairs a real phone.
`tests/link_devices.rs` (bar, panel, shelf) on the same stand-in: among others, the panel's `webcam`
is false until `Cameras` answers, true for a device with no row, false for a `withheld` row.
