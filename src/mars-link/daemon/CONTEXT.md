# mars-link (the laptop daemon)

Puts `mars-link-core` (see `../core/CONTEXT.md`: discovery, links, pairing, state) on the
session bus. One process per session, single instance through its D-Bus name. It adds only
what is laptop-specific: D-Bus, the network watch, the hostname, the packets it understands,
and the three ways a device reaches the laptop beside a shared network: the USB cable, the
direct Wi-Fi group, and the Bluetooth marker that tells a device to join the group.
Subfolders keep their own CONTEXT.md: `setup/`, `files/` (with app updates), `media/`,
`sound/`, `cameras/`, `universal/`, `notifications/` (a device's notifications on the desktop), `calls/` (a device's call, served as `org.mars.Inbox.Phone`).

- `main.rs`: state in `~/.local/state/mars-link` (the root helper reads the group's settings
  from there, so no `XDG_STATE_HOME`); starts the node with the computer's name
  (`laptop_name.rs`) as the one sent to devices. One daemon per state folder (`single_instance.rs`, a `flock` on `daemon.lock`): a
  second one with the same identity would knock every link off, so it exits at once and the
  service's restart retries until the first is gone. `--state DIR` (tests) also turns the radios off (`Radios::Off`): no USB
  switching, no group (none in pairing codes or sent over links either), no marker, no clipboard,
  nothing outside the process. `reach_and_setup` builds the reach, the setup and, with a system
  bus, the marker; the reach is followed once the bus name is ours. The service runs with the graphical
  session (`graphical-session.target`): the clipboard needs Wayland.
- `laptop_name.rs`: the name set in Settings > About (`PRETTY_HOSTNAME` in `/etc/machine-info`),
  else the hostname. Read from the files, so nothing starts hostnamed; its `PropertiesChanged`
  says when to read again, and the node and the setup page take the new name at once. A device
  hears it only while it pairs: one paired before a rename keeps the old name.
- `network_events.rs`: rtnetlink's link and IPv4 address groups; each change calls
  `networks_changed`. Links too: the group's script gives `ap0` its address before bringing it
  up, and the core skips interfaces that are down, so the address event alone left the group
  out until the next change.
- `bus.rs`: the D-Bus service, and the forwarding of core notices to signals. Rows are structs
  (`DeviceRow`, `PointerRow`, `ScreenRow`, `DisplayRow`, ...) that serialize as plain D-Bus
  structures, so the wire signatures are the tuples clients read (`a(ssss)`,
  `a(sssuuuddaua(iiii)a(siiiis)ss)`); a unit test pins each one.
- `packet.rs`: JSON packets (`{"id", "type", "body"}`), one per link message
  (no newline framing), and `RECEIVED` / `SENT`: the packet types the daemon handles and sends.
- `features.rs`: what each packet does. `mars.capabilities` comes from the device when a link
  opens (its own `incomingCapabilities` / `outgoingCapabilities`); the answer is ours, from
  `RECEIVED` / `SENT`, and the app shows only the features both sides speak. A new feature adds
  its types there. Every notification of the daemon's own goes through one `Notifier`
  (`desktop_notice.rs`): sent without auto-start, so a test bus never starts a notification
  server; bodies markup-escaped, since the server reads them as markup; one listener for the
  Open (default) action, which `xdg-open`s what the note carries. `mars.ping`: the
  `Pinged` signal and a notification (the device's name and "Ping"). `mars.url.open` from a
  device (the app's share sheet): `open_url.rs` checks the link with the same rule as
  `OpenUrl` (http or https, a host, no spaces, at most 8 KiB) and it opens at once: only a
  paired device's user can send one. A device whose `opens_links` is off (`SetOpensLinks`,
  kept in `devices.json`, shown in `Devices()`) gets a notification instead ("NAME sent a
  link", the link, Open); clicking it or Open opens the link, closing it drops it.
  `mars.notification*` (a device's own notifications): `notifications/` (its CONTEXT.md).
  `mars.call*` (a device's call): `calls/` (its CONTEXT.md).
  `mars.cable.plugged`: see the cable below.
- `devices.rs`: the one registry of per-device facts. Kept across restarts in `devices.json`:
  face, the last `mars.display` body, model, android, the last link (unix seconds, stamped
  when the device links and when it unlinks, so a daemon that dies mid-link still has the
  start) (and the pairing request's model and screen once that device is paired). Live, cleared when the device unlinks: battery, charging,
  temperature, storage, track. `sync` on every `DevicesChanged` applies
  that and forgets any key the core no longer pairs. `forget` drops the record and
  runs every hook a module registered from its constructor (`on_forget`: pointers and
  Bluetooth, displays, sound, cameras, media watchers, the app-update ledger, `cables.json`, the device's notifications), so
  `Forget` is the registry's forget plus the core's, never a list. Capabilities (the device's
  `incomingCapabilities`) are replaced on every `mars.capabilities`, before our answer goes
  out, and kept through an unlink (sound keeps a briefly unlinked device's nodes) until
  forgotten. `supports(key, kind)` is the only test: displays (`mars.display.start`), sound
  (`mars.audio.speaker` / `.microphone`), `OpenUrl` (`mars.url.open`; a linked device without it
  is refused "has an app that can't open links yet"), `SendText` and clipboard sync
(`mars.clipboard`) and `AskDeviceInfo` (only devices listing
  `mars.device.info.ask` are asked). The same test names the panel's controls a device's app
  can't do (`unable` in `DeviceInfo`): sound (`mars.audio.speaker`), microphone
  (`mars.audio.microphone`), webcam (`mars.camera.start`), extend (`mars.display.start`). The
  pointer needs nothing from the app (the cable's accessory HID or the Bluetooth route), so it is
  never listed. Before a link's `mars.capabilities` arrives every control is listed.
- `silent` in `DeviceInfo` (listed only while true): a linked device that sent no packet within
  3 s of an `AskDeviceInfo`; any packet, or its link ending, clears it. The link is not ended
  for it: a sleeping phone can take that long, and core's keepalive decides when a link is dead
  (up to 40 s, `../core/CONTEXT.md`). Devices whose app can't be asked are never silent.
- `state_files.rs`: JSON files in the state folder, written with core's `write_private_atomic`
  (0600, `NAME.new`, fsync, rename). Mutexes are taken with core's `lock` (a poisoned one is
  used as is).

## The cable (`cable.rs`, `accessory.rs`)

Android's accessory mode (AOA): the laptop asks the phone to switch (vendor control requests
51, 52 with six strings, 53), the phone comes back as 18d1:2d00 (2d01 with adb) with one bulk
pipe each way, and the app opens it. The strings: manufacturer "mars", model "link" (the app's
accessory filter matches these), and the laptop's public key as the serial, so the device knows
which laptop it is on and dials it (`open_cable`); the daemon answers (`accept_cable`).

- Which devices get switched: never every phone that charges here. A device whose USB serial was
  linked before (`cables.json`: serial → device key, still paired), or an Android device (an MTP
  or adb interface) whose plug-in time matches a linked device's `mars.cable.plugged` within
  15 s. The app sends that on plug-in and again whenever it links while plugged in, with `ago`
  (ms since the plug), or `earlier: true` when the app started after it (then only a lone
  Android device matches). The laptop's side of the time is the kernel's `connected_duration`,
  so a device plugged in before the daemon started counts too.
- A cable link that ends while the device stays plugged in (the app or the daemon restarted)
  opens the accessory again and waits; the greeting before the handshake (core CONTEXT.md,
  "Cables") makes both orders work. A cable link has no heartbeat yet: an app that is stopped
  and stays stopped leaves the laptop's cable link up until something is sent.
- Hotplug through `nusb::watch_devices` (udev's netlink group, so ACLs are already set);
  devices present at start count as plugged then.
- Access: the normal-mode phone is the user's through its MTP interface (70-uaccess.rules);
  the accessory IDs through `root/etc/udev/rules.d/70-mars-link.rules`.
- `AccessoryStream`: nusb's endpoint reader and writer (16 KB transfers, 4 in flight). A flush
  ends with a zero-length packet when the data ended on a packet boundary, once per flush: the
  phone's read otherwise waits for more.

## The direct group and the marker (`reach.rs`, `group_unit.rs`, `direct_group.rs`, `marker.rs`)

- `direct_group.rs`: the group's name (`DIRECT-` and 16 random hex digits: Android only joins
  `DIRECT-xy` names, and anyone in range reads it, so it says nothing of the laptop) and a random
  passphrase, made once in `group.json`. They go in every pairing code. A name kept from when it
  held the hostname (`DIRECT-ml-...`) is replaced at start, with the passphrase kept; paired
  devices are told the new one on their next link, over any way.
- `group_unit.rs`: `mars-link-group@USER.service` on the system bus (polkit lets the user at
  the seat start and stop their own). It runs `/usr/lib/mars/root/hotspot link USER`: the hotspot's access point
  on `ap0` with the group's name and a Wi-Fi Direct element, no NAT, nothing forwarded. Never
  started while the user's hotspot runs (the card has one access point slot); the units
  conflict too. What the person asks for (the hotspot, setup) starts in `replace` mode and wins;
  the group, started on its own, uses `fail` (`start_without_cancelling_jobs`) so it never
  cancels a queued job: while the hotspot's start waits for the group to stop, the hotspot is
  still inactive, and a `replace` start would cancel it. That refusal (`TransactionIsDestructive`)
  means "not now": the group counts as down, and the stop that blocked it wakes the next check.
- `marker.rs`: a BlueZ `LEAdvertisement1` (connectable "peripheral", 200-400 ms) carrying the
  laptop's presence id as its one service UUID. Connectable so a device that sees it can open the
  Bluetooth channel (`bluetooth_channel.rs`). Registered again on every check (BlueZ answers
  AlreadyExists when it already is), so a BlueZ restart heals itself. The adapter lookup and the
  repeat-tolerant call come from the bluetooth crate (`adapter_with`, `tolerate_repeats`).
- `reach.rs`: both are wanted while a pairing is open or a paired device has no network link,
  and the marker alone for 2 minutes after a device sends `mars.marker.show` (so Android's
  companion prompt can find the laptop while it is linked; the app's CONTEXT, "Open
  notifications here");
  checked on every `DevicesChanged`, at pairing's end, whenever the hotspot's or the group's unit
  becomes inactive or failed (`ap0_released`: systemd `Subscribe` plus the units'
  `PropertiesChanged`, so the group is back as soon as `ap0` is free), and every 30 s, which also
  sets that watch up again if it failed (its warning is logged once, and once when it works
  again). The group's own check is `group_check.rs`, which owns the gave-up latch. Never the
  group while the setup network runs: the flag and the group's start or stop share one lock, so
  a check can't start the group (whose unit would stop setup's) in the moment setup takes the
  card.
- Gave up: decided from the user's own unit, never from the shared run folder (another user's
  run of the same kind owns that folder, so its "on" would read as ours). Before each start the
  check asks systemd how `mars-link-group@USER` last ended (`Systemd::last_exit`: the Service's
  `ExecMainCode`, `ExecMainStatus`, `ExecMainStartTimestamp`, only while the unit is inactive or
  failed). A main process that started after the check's last start and exited 3 (refused: no
  adapter, ap0 in use) or 4 (couldn't set up ap0) gave up; exit 3 counts as success, so the unit
  just goes inactive and wakes the check, and starting it again would loop. systemd unloads an
  inactive unit nobody references, and that status with it, so the first start takes a
  reference (`Unit.Ref`, polkit verb `ref`, allowed by `50-mars-link.rules` for the user's own
  units, held while our bus connection lives, as `systemctl --wait` does). Without it (a session
  not in front) the check warns and a run that gives up may be started again. The reason is the state
  file's `detail` when it is this user's "failed" since that start, else the exit's own words
  (`GaveUpWith::unexplained`: a refusal with nothing written is another user's run of the same
  kind holding ap0).
- The latch (reason, release baseline) outlives the group being unwanted, so a reachability
  flap doesn't start it again. It is cleared only by an explicit ask (`asked_again`:
  `StartPairing`, `LookNow`, setup's end or failed start), by a hold release, or by the unit
  being found up (someone started it). While wanted and latched the group is held back: its
  status is "error" with the reason, and `hold_release.rs` watches for what the helper needed
  (a part that can't be opened or fails is tried again at the next check):
  - a new Wi-Fi station interface (`station_watch.rs`): the helper gives up when `iw dev` lists
    no managed interface but `ap0` (before iwd made `wlan0`, after iwd restarted). Route
    netlink's link events, then `/sys/class/net`: a `phy80211` link and link type 1 (a monitor
    interface has another), other than `ap0`. Managed and AP look alike there; nl80211 would
    tell them apart, not worth a generic netlink client.
  - ap0 freed (`claim_watch.rs`): `/run/mars-ap` (the helper's CLAIM, "KIND USER",
    world-readable) truncated to empty, which only the run that had ap0 does as it is cleaned
    up. A run of ours that gave up for want of an adapter had claimed it and truncated it before
    its unit went inactive, so an empty claim alone proves nothing then: only a MODIFY seen
    later counts. When the claim named another run at the latch, or the refusal was unexplained,
    an empty claim found on opening releases at once (it was freed before the watch opened).
  Both compare with a baseline taken at the latch (the station set, whether another run held
  ap0), not with what is there when the watch (re)opens, so what turns up in between counts.
  Both read sysfs and the claim with `std::fs` in the same poll that drained their events, so
  being dropped inside a `select!` never loses one. Left open: an interface that turns up in
  the milliseconds between the helper's `iw dev` and the latch is in the baseline, so only an
  explicit ask lifts that hold.
- `StartPairing` answers at once and only wakes the check: the code goes out without the group's
  address, and once the group's `ap0` is up the core sends `PairingCodeChanged` with it (core
  CONTEXT.md, "Pairing"), passed on as the signal, so the QR code redraws.
- Each check names `ap0` (`GROUP_INTERFACE`) to the core while the group's unit is up, `None`
  otherwise; a link whose own end is on it is `wifi_direct`. The hotspot and setup share `ap0`
  and its subnet, never with the group up (a hotspot start removes `ap0`, ending those links
  first). A device linked through the group keeps it wanted.
- `group_state.rs`: the group's `/run/mars-link-group/state.json` (`state`, `detail`;
  world-readable, replaced atomically), followed with inotify from each start the check makes
  (the time taken just before `StartUnit`, so a run that gives up within milliseconds still
  counts) or from when it first finds the unit up, until the group is unwanted, down or held
  back. The folder is made at boot (`root/etc/tmpfiles.d/mars-hotspot.conf`) and only emptied,
  so it is normally watched once (`path_watch.rs`); a watch that can't be set or ends
  (IN_IGNORED) ends its task, and the next check starts it again from the same start time,
  warning once per failure and saying when it works again.
  `GroupState() -> (ss)` is `(state, detail)`, both "" while no group runs or the file is
  unreadable or another user's; `GroupStateChanged()` says to ask again. "error" is how a dead
  group shows (the shell's Phones & Tablets page shows the row only then); a held-back group
  shows the same way (`DEAD_GROUP`), with its reason.
- `root_state.rs`: the one reader of the helper's state.json (its docstring is the contract)
  and exit statuses (`GaveUpWith`), for the group and setup. A file whose `user` names someone
  else reads as nothing. `Going`: "starting", "on", "waiting" or "error" with `detail`, and
  setup's `stations`. `GaveUp`: "failed" (kept after the unit's cleanup, reason in `detail`,
  `since` when) written after the reader's `StartUnit`; an older one reads as nothing.
- `LookNow()` (a person pressed Look again in the shell): the core announces at once (core
  CONTEXT.md, `look_now`), the check runs now, and a running group gets SIGUSR1 through
  systemd's `KillUnit` (polkit lets wheel or the seat user signal their own group unit): the script's
  resume path, which forgets a channel it gave up on and works out the region again.
- `systemd.rs`: start, stop, signal, "is it up", a reference and the last exit for system
  units, shared by the group and setup.
- `app_log.rs`: `mars.debug.log` (`{lines: [...]}`) is the app's ring log of how it found and
  joined the group, sent once per link with what is new; each line goes to the journal at info as
  `<device> app: <line>` (at most 200 lines of 300 characters, control characters dropped).

## The Bluetooth channel (`bluetooth_channel.rs`)

With the radios on, an L2CAP LE listener on proto's `BLUETOOTH_PSM` (0xC5, in the LE dynamic
range, which needs no privilege), bound to any adapter, so a powered-off adapter just never
connects. A `SOCK_STREAM` socket (stream reads; a `SOCK_SEQPACKET` read shorter than a packet
loses the rest). Writes are cut to the channel's send MTU (`BT_SNDMTU`): the kernel refuses a
larger one with EMSGSIZE. They are also cut to 4 KiB: Android offers an MTU near 64 KiB, and the
kernel splits one write into PDUs all at once, whose buffers (far bigger than their bytes) then
pass the socket's send limit. That fails with EAGAIN on every try, so the link stands still. Shutdown does nothing: closing an L2CAP socket ends the channel at
once, which could drop a reply still waiting for credits; dropping the stream closes it. No
security level is asked, so a device connects without Bluetooth pairing: the link's own
handshake authenticates both ends. Each accepted channel goes to `NodeHandle::accept_bluetooth`.

Several people can be signed in, each with their own daemon, and Bluetooth is only for the one
whose desktop is in front (`desktop_in_front.rs`: logind's active session on `seat0`; a text
console leaves it as it was, and logind unread counts as in front). The kernel gives the channel's
number to one listener, so `bluetooth_turn.rs` uses it as the lock between them: listen first,
trying again while another session has it, and only then `take_up` the keyboard and mouse; going
behind, `let_go` first and stop listening last. BlueZ never sees two at once, which it can't
take (`../bluetooth/CONTEXT.md`, `follow.rs`). Channels already open and links over the network
stay. Without Bluetooth in the kernel there is no lock and no one to share with.

## Clipboard (`clipboard/`)

Text and pictures, both ways, between the laptop and every linked device whose capabilities
list `mars.clipboard` (an older app gets none until the laptop updates it).

- With `shares_copies` off nothing copied here leaves, neither on a change nor when a link opens;
  copies from a device still arrive, since sending one is the device's choice. Turning it off calls
  off pictures on their way. Turning it on sends nothing copied before: the `Audience` of a copy is
  set when it is made and kept in `clipboard.json`; a copy a restart finds and can't recognise
  stays here.
- Text: `mars.clipboard {text, timestamp}` (ms) on every change, and `mars.clipboard.connect
  {text, timestamp}` when a link opens, which the other side applies only if newer than its own
  change (0 means unknown and is ignored). A copy keeps the time it was made, wherever it was
  made, so linking again never brings an older one back. At most 1 MiB; an empty or longer one
  is dropped. `mars.text {text}` (only `SendText`) is text sent by hand: always set, and the
  device says "Copied from <laptop>".
- Pictures: one file through the file engine (`../files` CONTEXT.md, "Clipboard pictures"), its
  offer marked `clipboard: {timestamp, connect}`, at most 16 MiB, `image/*` only. Received into a
  memfd (never Downloads, no notification, no `Transfers` row); sent from a memfd, one clone per
  device. A newer copy cancels a picture still on its way. Not newer on a link's open, not one
  picture, or too big: declined.
- `wayland.rs` and `selection.rs`: one Wayland connection speaking ext-data-control, no helper
  programs, asleep until the compositor says the selection changed. `offer.rs` picks from its
  types: a password manager's hint (`x-kde-passwordManagerHint`) means nothing is read; any plain
  text type wins; else the best picture (png, jpeg, webp, gif, then any bitmap; never svg). What
  the daemon sets carries a type of its own, so its own copies are known without reading them. A
  copy is read (3 s at most, stopping past the cap) only while a linked device speaks
  `mars.clipboard`, else later, when one links. A lost connection is made again after 5 s.
- One worker task (`Worker`) owns the state and takes, in order, selection changes, copies from
  devices, picture offers and link opens, so a device copy never races a local one; a device copy
  is dropped if a local copy was noticed after it arrived (a picture: after its offer).
- `known.rs`: the one last-known copy (text, or a picture's mime and SHA-256), its fingerprint and
  when it changed. The time and fingerprint are kept in `$XDG_RUNTIME_DIR/mars-link/clipboard.json`
  (memory, never the disk). What the clipboard already held when the daemon started is the
  starting point: the same fingerprint keeps the saved time; another counts as changed at start
  for what a link-open copy must beat, but is never sent on a link open.
- Relay: a copy from one device lands on the laptop and goes on at once to every other linked
  device, never back to the sender.
- Link open: our latest copy goes out as `.connect` (a picture is read again and sent only if its
  hash still matches). Contents are never logged.
- Android 10+ apps can't read the clipboard in the background: the app sends a copy when
  the person taps "Send clipboard" (`../app/CONTEXT.md`).

## Pointer and keyboard on a device (`pointers.rs`)

The board of `../pointer` (see its CONTEXT.md) behind D-Bus. `mars.display` comes from the
app when a link opens and on every change of the default display; everything in pixels of the
current rotation: `width`, `height`, `rotation` (0/90/180/270), `density` (dpi), and optional
`xdpi`, `ydpi` (physical dpi), `corners` ([top-left, top-right, bottom-right, bottom-left]
radii), `cutouts` ([{left, top, right, bottom}]), `folds` ([{orientation, left, top, right,
bottom, state}]). A body whose first four don't check out is dropped; the rest is cleaned
(pointer CONTEXT.md). The registry (`devices.rs`) is the one copy of each device's screen: it
keeps the latest body (in `devices.json`) and its parsed `Screen`; the board holds only
placements and the output of each displaying device. `Pointers()`, `Screens()`, the display sessions
(`display_and_place`) and the pointer driver all read it. The driver is told every valid
`mars.display` (changed or not) and, at start, every kept screen, so it never misses one the
registry has. While a device is extended (its display on), both rows give the size of the
output Hyprland made for it (`Units::ExtendedOutput`: px over the whole-1/120 scale of
`Display::scale_steps`, 1080x2400@420 -> 405x900), since that is what the pointer crosses;
otherwise Android's logical size (`Units::Android`, 411x914). A display turning on or off
(`Pointers::set_output`) sends `PointersChanged`; its output moving only re-tells the driver. A device's
route is `cable` while its cable accessory mouse is registered, else `bluetooth` while the
Bluetooth HID route reaches it (below), else "" (a cable link alone is no route). Display, placement and `Forget` changes go on to the pointer driver
(`universal/`, its own CONTEXT.md: the capture, the cable HID, the safety nets), which arms
barriers only for placed devices whose HID route is registered.

Bluetooth (`bluetooth.rs`, the route itself is `../bluetooth`, its CONTEXT.md): started with
pointer sharing. Every second (and on each reachability
change) it tells the route which devices are linked (for its advertising) and offers each
reachable device's port to pointer sharing (`Universal::offer_port`: taken only when no port
is there, so the cable wins while plugged in; `withdraw_port` removes only its own), and emits
`PointersChanged` when the route's `Standings` change (`Bluetooth::standings`: any device's facts, which
reachability is part of, the keyboard's registration with BlueZ, the adapter's alias). A device
whose Bluetooth link just came up (`Standings::connected`) is told to the core as `nearby`,
which looks for it on the network at once (core CONTEXT.md). Its
packets go out over the link; `mars.bluetooth`
on `mars.capabilities`, `mars.bluetooth.state` / `.pair` in through `features.rs`, `Forget`
also forgets the device's Bluetooth bond.

## A device as a screen (`displays.rs`)

The extended display (`../display`, its CONTEXT.md has the contract, the capture and encode
route and the measurements). `Displays` is a handle to one actor task that owns every device's
`Session`, the hyprctl runner and the frame lanes; D-Bus, `features.rs` (capabilities, a told
screen, the `mars.display.*` packets) and `DevicesChanged` send it events. Acks and input skip
the row refresh (they come up to 120 times a second). With `--state` it refuses `SetDisplay`
and never runs hyprctl, so a test can't make an output on the session it runs in; the real
daemon removes `MARSLINK-*` outputs a dead run left, and turns every display off on exit
(SIGTERM included). Each frame goes out with `Lane::try_send` from the stream's thread; the
actor swaps in the device's current lane every second and on `DevicesChanged`. A device whose
display is on is unplaced for pointer sharing (`Pointers::set_output`, with its output rect).

## Ringing a device (`rings.rs`)

`Ring(device, on)` sends `mars.ring {ring}`; the device answers, and tells on its own, with
`mars.ring.state {ringing}`. `Rings()` lists the linked devices whose capabilities list
`mars.ring`, each with whether it says it is ringing, and `RingsChanged` follows. What the
laptop shows is what the device said, never what was asked: a phone that stopped at its own
Stop button or time limit would otherwise still read as ringing. A new capabilities packet
forgets the state before our answer goes out, and a device still ringing tells it again.

## D-Bus

`org.mars.Link` on the session bus, object `/org/mars/Link`, interface `org.mars.Link1`:
`Devices() -> a(ssssbbt)` (key, name, link: "" (not linked), "cable", "wifi_direct" (the network
link runs through the laptop's direct group), "bluetooth" or "wifi" (any other network), last
address, opens links, shows notifications, unix seconds last linked or 0), `SetOpensLinks(sb) -> b`
and `SetShowsNotifications(sb) -> b` (false for a device not paired; emit `DevicesChanged`),
`Rename(ss) -> b` (the name shown for a device, kept over a new pairing; "" is its own name again),
`Preferences() -> (bbss)` (`preferences.json`: shares copies, direct Wi-Fi, the folder chosen for
received files or "", Downloads/mars-link's own path) with `SetSharesCopies(b)`, `SetDirectWifi(b)`, `SetReceivedFolder(s)` ("" for
Downloads/mars-link) and the signal `PreferencesChanged`,
`StartPairing() -> s` (the pairing code text), `PairingClosesAt() -> t` (unix seconds the open
window ends; 0 when none), `AnswerPairing(b) -> b` (false when no request is waiting),
`CancelPairing()`, `Forget(s) -> b`, `Ping(s) -> b`, `LookNow()`; signals `DevicesChanged`,
`PairingRequest(sss(uuuddaua(iiii)a(siiiis)))` (name, key, model, screen: the request's
description, `pairing_request.rs`: `{"model", "screen": <a mars.display body>}`, the screen
cleaned and turned to logical px as `Pointers` rows are; zeros and "" when it told none or
it doesn't add up), `PairingEnded`, `PairingCodeChanged(s)` (the open pairing's
code now, with new addresses or, during setup, a new window), `Pinged(s)`.

Pointer: `Pointers() -> a(sssuuuddaua(iiii)a(siiiis)ss)`: linked devices that told their
display, as (key, name, route: "cable", "bluetooth" or "" (linked, no input route now), width,
height (the device's logical px as turned now; while extended, the output's: see above), rotation, width_mm, height_mm (0 when no dpi),
corners (logical px; empty when unknown), cutouts (left, top, right, bottom, logical px),
folds (orientation "vertical"/"horizontal", left, top, right, bottom, state
"flat"/"half_opened"), bluetooth: "off" (the Bluetooth route isn't running, as it runs
only with pointer sharing, or its keyboard isn't registered with BlueZ) or the route's
standing for the device ("unpaired", "old_pairing",
"old_pairing_by_hand", "away", "no_keyboard", "classic_tried", "unheard", "reachable":
`../bluetooth/CONTEXT.md`, `routes.rs`), link:
the same kind `Devices()` gives (one value per link, `DeviceView::link` in the core).
`PointersChanged` on a new or changed display, when a device's display turns on or off, on every `DevicesChanged`, when reachability
changes and when a device's Bluetooth standing changes. `PlacePointers(a(siiii))` (key, x, y, width, height in the
compositor's logical layout) replaces every placement; the shell's arrangement module sends it
at start, on each change, and when the service gets a new owner (kept in memory only).
`PairBluetooth(s) -> b` asks the device to bond over Bluetooth now (false when the route is
off). `BluetoothName() -> s` is the name devices list the laptop under in their Bluetooth
settings (the adapter's alias; "" while the route is off or no adapter is known).
`BluetoothAudio() -> as` (devices whose own sound may play on the laptop over
Bluetooth; empty while the route is off) and `SetBluetoothAudio(s device, b on) -> b` (false
when the route is off or the device owns no Bluetooth address; sends `PointersChanged`); the
rule behind it is in `../bluetooth/CONTEXT.md`. `PointerOn() -> s` (key of the device holding the pointer, "" for the laptop) and the signal
`PointerMoved(s)`; `PointerSharing() -> as` (paired devices the pointer may cross to),
`SetPointerSharing(s device, b on)` (sends `PointersChanged`; universal/CONTEXT.md).

Displays: `SetDisplay(s device, b on)`, `Displays() -> a(sbss)` (key, able, state, detail) and
the signal `DisplaysChanged`; the meanings are in `../display/CONTEXT.md`.

Sound: `Sound() -> a(ssssss)`, `Together() -> (ass)`, `SetTogether(as sinks, s description)`
(refused with words under `--state`), `SetSpeaker(s device, b on) -> b` (refused with words
under `--state`, for an unknown or unlinked device), `MicrophoneSource() -> s`, `SetMicrophoneSource(s)` (under
`--state` only kept, nothing aimed) and the signal `SoundChanged`; the meanings are in
`../audio/CONTEXT.md`.

Camera: `Cameras() -> a(ssssas)` (key, state, detail, lens, lenses; withheld paired devices
have a row even while unlinked), `SetCameraLens(s device, s lens)` (refused with words for a
device that isn't paired or a lens it lacks), `SetCameraOffered(s device, b on)` (refused for a
device that isn't paired; answers once applied) and the signal `CamerasChanged`; none of them starts a camera (only the camera service's `want`
does); the meanings are in `../camera/CONTEXT.md`.

Device info (`device_info.rs` reads it, the registry keeps it): `DeviceInfo() -> a(sa{sv})`
(key; battery u 0-100, charging b, fullIn i (-1 = not charging), temperature d (the battery's,
°C, from the packet's `batteryTemp` in tenths), storageFree t,
storageTotal t, model s, android s, title s, artist s, playing b; a key missing = not told; a
wrongly typed field drops the whole `mars.device.info` body), and from the registry lastLinked t
(unix seconds; missing until the device first linked) and unable as (above). Every paired device
the registry has a record of gets a row; an unlinked device's has only model, android,
lastLinked and unable. This is the paired-but-unlinked listing with its last link: `Devices()`
says which are linked, `DeviceInfo()` when each was last. `DeviceInfoChanged(s)` when it
differs, when the device links or unlinks (the stamp) and when its capabilities change what it
can't do; `AskDeviceInfo()` sends `mars.device.info.ask {}` to every linked device.

Faces: `Faces() -> a(sas)` (key, up to three "#rrggbb" wallpaper colours) for paired devices,
and the signal `FacesChanged`; `faces.rs`, the packet in `../app/CONTEXT.md`, "The device's
face". The `faces/` folder in the state folder (an older layout's `faces.json` and wallpaper
pictures) is read once into `devices.json` if that is missing, then deleted at every start.

Screens: `Screens() -> a(s(uuuddaua(iiii)a(siiiis)))` (key and the `PairingRequest` screen row,
in the same units as that device's `Pointers()` row) for every paired device whose screen is
known, linked or not, so an offline device can be drawn; `PointersChanged` covers it.

Files: `SendFiles(s device, as paths) -> t` (absolute paths of regular files; refused with
words when the device isn't linked or a path isn't a file), `CancelTransfer(t) -> b`,
`Transfers() -> a(tsbsttssa(st))` (the running ones) and the signal
`TransferChanged((tsbsttssa(st)))`: transfer, device key, sending, state ("sending",
"receiving", "done", "canceled", "refused", "failed"), done and total bytes, detail (at the
end: the sentence for "done" when sending, the saved file or folder when receiving, why
otherwise), what it is (the one file's name, or "3 photos" / "3 videos" / "3 files"), and the
files saved so far when receiving (path and size, in the order they arrived).

`SendText(s device, s text) -> b` puts text on that device's clipboard (`mars.text`: the app says "Copied from <laptop>"; the laptop's clipboard is left alone; a
linked device without `mars.text` is refused "has an app that can't take text yet");
`OpenUrl(s device, s url) -> b` sends `mars.url.open {url}` (http/https with a host, at most 8 KiB);
both refused with words otherwise or when it isn't linked (`open_url.rs`, `tests/send_to_device.rs`).

Setup: `StartSetup() -> s` (the pairing code the page links to; refused with words: no app, no
Wi-Fi radio, hotspot on), `StopSetup()`, `Setup() -> a{sv}` and the signal `SetupChanged(a{sv})`
(at most every 250 ms, the last state always sent). Keys, all always present: `state` ("off",
"starting", "on"), `closed` (why the last run ended: "", "paired", "timeout", "stopped",
"failed"), `detail` (the helper's words while starting, or why it failed), `ssid`, `password`,
`wifiQr`, `phones` (u, joined now), `sent` / `total` (t, bytes of the latest download and the
app's size), `downloads` (u, finished), `closesAt` (t, unix seconds; 0 when off).

## Tests

`tests/common/mod.rs` is the rig every test shares: the private `dbus-daemon` and daemon (`spawn`, torn
down on drop), the bus proxy, pairing by code, and the device side of the link
(`announce_and_be_dialled` reads and checks the core's networks message, always the laptop's
first, so tests see only their own packets). Each test file keeps
only its own `start` (the daemon's env and its temp folder name).

`tests/pairing_and_link.rs` plays the device with `mars-link-proto` by hand: pairs from the code,
sends one beacon, is dialled, pings both ways. Its device key is larger than the laptop's so the
laptop dials: the daemon on the same machine holds the beacon port.

A second test there sends a described pairing message: `PairingClosesAt` is 5 minutes out,
`PairingRequest` carries the model and the screen in logical px, and the device dropping its
connection ends the pairing (`PairingEnded`, AnswerPairing false, no window).

`tests/setup_network.rs`: `Setup()` off, `StartSetup` refused without the app and then without
the radio (`--state` turns radios off), `StartPairing` answering within a second. The page's
server, the network's name, passphrase and QR text, and a start waiting for the last run's teardown
have unit tests (`setup/`).

`tests/media_control.rs` does the same for media: a fake MPRIS player on the private bus; list,
status, PlayPause, Seek, volume, a metadata change pushed, the player leaving.

`tests/files.rs` plays the device by hand too and speaks the file packets itself: two
offers of the same names land as "boarding-pass.pdf" and "boarding-pass (2).pdf" ("../escape.txt"
stays inside), a 2^60-byte offer is refused for space, a cancel mid-file leaves no part; then
`SendFiles` of 24 MiB arrives whole (about 350-460 MB/s), and `CancelTransfer` reaches the device.

`tests/files.rs` also has the update: no offer while the version file is missing, for an
equal or newer app, or twice for one version; an older app gets an offer with `app` and the
APK whole, and nothing shows in `Transfers`. Unit tests in `files/app_update.rs`: the version
file, the once-per-version rules, the hash check.

`tests/pointers.rs`: the same device tells its display; `mars.display` is in the capabilities
answer, `Pointers` lists it and follows a rotation with its size in mm and corners, a bad body
is ignored, `Forget` drops it.

`tests/sound.rs`: see `../audio/CONTEXT.md` ("Tests"); its private-PipeWire run is ignored.

`tests/displays.rs`: a device whose capabilities list `mars.display.start` and that told its
screen is listed by `Displays` as able and off; the display packets are in the capabilities
answer; `SetDisplay` is refused under `--state` (on and off); `Forget` drops the row.

`tests/camera.rs`: a fake camera service on a Unix socket (`MARS_LINK_CAMERA_FEED`) and the
device by hand: its state brings the offer and a `ready` row, `SetCameraLens` keeps the lens and
sends nothing, the service's `want` sends `start` with that lens, 15 records reach the service
byte for byte, bring one `ack` and turn the row `on`, its `keyframe` and `want` off reach the
device, `SetCameraOffered` off sends `gone` and shows `withheld`, on offers again, the device
dropping its link sends `gone`, and withholding it then gives a `withheld` row with no lenses.
Withheld while streaming, it is sent `stop`, its frames go nowhere, and offered again it starts
only on a new `want`. A feed that closes as it opens is opened again 1 s, then 2 s later (2 to
4 opens in 3.5 s), and the next one that stays gets the offer. 120 frames of 32 KiB into a feed
that isn't read bring a `keyframe`; once the feed is drained, a frame more than a second later
brings another, and the keyframe after it is the next thing the feed hears. Without a feed,
lens and offer choices need a paired device's key (a key that isn't one is invalid arguments).
