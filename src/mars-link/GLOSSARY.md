# mars-link

Pairs phones and tablets with the laptop and moves files, clipboard, notifications, sound, the
camera, a screen and the pointer between them.

## Devices and pairing

**Device**:
A phone or tablet paired with this laptop. Identified everywhere by its key; the name it
sends is only a label.
_Avoid_: client, peer, node (the core's word for one running end of the link), phone (when
tablets count too)

**Key**:
A device's public key (base64url, 43 characters): its identity in the daemon, the shell's
topics and every command. Never shown to a person.
_Avoid_: id, serial, address (the last network address a device was seen at)

**Pairing**:
The one-time act of making a device known to the laptop and the laptop to it, by the device
scanning the pairing code and the person answering the request on the laptop. After it, the
device is paired for good until removed.
_Avoid_: bonding (a Bluetooth bond is a separate step, see Bluetooth route), registering,
adding

**Pairing code**:
The text in the QR code, a `mars-link:` link carrying the laptop's key, a one-time secret and
the ways to reach it. The phone's camera opens the app with it; it lives only while a pairing
window is open.
_Avoid_: pairing link (the setup page's word for the same text), QR (only its picture)

**Pairing window**:
The short time a pairing code is open (a countdown in Settings). Ends when a device is paired,
declined, the window runs out, or it is cancelled.
_Avoid_: pairing session, invite

**Paired / linked**:
Paired means known to the laptop; linked means a connection is up now. A paired device that
is not linked is "out of reach".
_Avoid_: connected, online (for linked); registered (for paired)

**Link**:
The one private, encrypted connection between the laptop and one device, over a network, a
cable or Bluetooth. Every feature rides on it. Not the Inbox's "Linking" (signing a messaging
account in by QR code), which is another act; the Inbox's phone link has nothing to do with
this one.
_Avoid_: session, socket, connection (in UI text)

**Link kind**:
A code word: how a device is linked right now, the shell's `link` field (cable, Wi-Fi or
Direct Wi-Fi link). A person sees it as the way the device is reached.

**Beacon**:
The small sealed UDP packet each side sends so the other can find it on a network without
anything on the wire naming the software or a device. Only paired devices (or a pairing code)
can read one.
_Avoid_: broadcast, announce (as a noun; "announce rounds" are the sending of beacons)

**Forget** (a device):
Taking a paired device away so it must be paired again. The panel's menu says "Forget This
Device"; Settings > Phones & Tablets says "Remove" for the same act.
_Avoid_: unpair, delete, unlink (unlinking is only a link ending)

## Reach: how a device finds the laptop

**Reach**:
Everything that lets a paired device and the laptop find each other when they are not on one
shared network: the direct group, the marker, the cable. The daemon runs it only while a pairing
is open or a paired device has no network link.
_Avoid_: discovery (the beacon part only), connectivity

**Out of reach / reachable**:
Whether the laptop can talk to a paired device now. An out-of-reach device shows dimmed with
"Last seen ..." and only offers Forget (Remove in Settings) and Look again. The pointer has its own, narrower
"reachable" (a route to take input).
_Avoid_: offline, disconnected, away (used loosely in arrangement code)

**Direct group**:
The Wi-Fi Direct network the laptop raises (`DIRECT-ml-<hostname>`, on `ap0`) so a device can
join it when no shared network exists. Its name and passphrase go in every pairing code. Shown
as "Direct Wi-Fi link" in the UI.
_Avoid_: hotspot (the user's own shared Wi-Fi, a different feature that takes the same
access-point slot), group alone outside the link

**Marker**:
The Bluetooth LE advertisement the laptop sends, carrying only its presence id, that tells a
paired device to join the direct group (or open the Bluetooth channel).
_Avoid_: beacon (UDP, on a network), presence (the id inside it)

**Presence id**:
A 16-byte id derived from the laptop's key, shown as a UUID, that only paired devices can
recognise as this laptop.
_Avoid_: laptop key (never sent in the clear)

**Look again**:
Asking the laptop to search for one out-of-reach device at once, past its waiting between
tries. Settles as found or "not found" within 20 seconds. The panel marks it with a refresh
badge on the picture.
_Avoid_: reconnect, rescan, retry

**Setup network**:
A short-lived Wi-Fi network (named "mars-link setup XXXXX") the laptop opens so a phone
without the app can download it through Android's sign-in sheet and then pair.
_Avoid_: hotspot, captive portal (only how the phone shows it)

**Cable**:
A USB connection to a device, used as a link that needs no network (and as the way the
pointer and a display reach it fastest). Plugging one in is announced by the app as
`mars.cable.plugged`.
_Avoid_: USB (in UI text), tether

**Bluetooth route**:
Bluetooth LE used when no network or cable reaches a device: a link channel, and the laptop
acting as the device's keyboard and mouse. A device bonds once and then "claims" its bond.
_Avoid_: Bluetooth link alone (it is a `LinkKind`, but the pointer route is a separate thing)

## The app

**The app**:
The Android app, "mars-link" (id `com.marslinux.link`), built from a fork of KDE Connect's
Android client. Every laptop carries the signed release APK and serves or pushes it.
_Avoid_: KDE Connect (only the packet style and plugin names come from it), mobile client

**App update**:
The daemon pushing a newer signed APK to a linked device, only ever a higher version code.
_Avoid_: upgrade, sideload

**Packet**:
One JSON message on the link (`{id, type, body}`) naming a feature, such as `mars.file.offer`.
Binary data (file chunks, audio, camera and display frames) is a record, not a packet.
_Avoid_: message (the link's bytes), event

**Capabilities**:
The packet types each side understands, exchanged when a link opens. The app shows only the
features both sides speak, so an older app or daemon degrades instead of breaking.
_Avoid_: permissions (what Android lets the app do)

## Features on a link

**Send files**:
Moving files, either way, from the shell's drag shelf, a device section's menu or the app's
share sheet. Shown as a transfer.
_Avoid_: share, upload

**Transfer**:
One send or receive of one or more files, with progress, a way to cancel, and a row in the
panel until Clear.
_Avoid_: job, download

**Clipboard**:
Text and pictures copied on one end and put on the other, sent by hand or, for a device,
automatically when its app is allowed to read copies. Copies a password manager marks are
never sent.
_Avoid_: pasteboard, sync

**Notifications from devices**:
A device's notifications shown by the laptop's own notification server, grouped by app,
device to laptop only. They are mars-shell's Notifications once shown (see **Notification** in
[mars-shell](../mars-shell/GLOSSARY.md)).
_Avoid_: mirroring, forwarding

**Opens links**:
The per-device switch for a link a device shares to the laptop: on, it opens at once; off, a
notification asks first.
_Avoid_: auto-open

**Sound** (a tile, and a feature):
A device's speaker as one more output of the laptop and its microphone as one more input,
as PipeWire nodes. The Sound tile turns the speaker on; Mic turns the microphone on.
_Avoid_: cast, audio (as the tile's name), bluetooth speaker

**Together**:
One combined output over any chosen outputs, the laptop's own included, playing in step. A
person finds it in the Sound panel, not among the Devices panel's tiles.
_Avoid_: group (the direct group), multiroom, combine

**Camera** (a device's tile):
A device's camera offered to the laptop's apps, one device at a time, its back or front lens.
To apps it is one more Camera (mars-camera's word).
_Avoid_: webcam (the code's control name), remote camera, camera feed (the wire), IP camera

**Extend**:
A device's screen used as one more screen of the laptop (the extended display): a headless
output the size of the device, shown on it, with touch and pen sent back. At most one device
at a time per free workspace (91-99).
_Avoid_: second screen, mirror (Arrangement's), display (alone)

**Pointer sharing**:
The laptop's pointer and keyboard crossing a screen edge onto a placed device and back. One
switch per device, the same as Settings > Arrangement's "Share pointer and keyboard".
_Avoid_: universal (the daemon module's name), remote mouse, KVM

**Hand back**:
The pointer returning to the laptop from a device: by leaving through the matching edge, by
idling 30 s, or by holding Escape 3 s.
_Avoid_: release, escape hatch

## In the shell

**Devices panel**:
The bar panel (its bar item and the Settings page are both labelled "Phones & Tablets"; the
Settings sidebar group is "Devices") with one section per device: head, details, five tiles (Sound, Camera, Mic,
Extend, Pointer) and the transfers.
_Avoid_: phone panel, link panel

**Devices icon**:
The bar's `devices` item, shown only while a device is linked. A ring around a glyph shows a
running transfer; a phone in front of a tablet means several devices.
_Avoid_: link icon, phone icon

**Tile**:
One switch in a device section. Greyed with a reason as its tooltip when it cannot work.
_Avoid_: button, toggle

**Drag shelf**:
The card of tiles, one per reachable device, that appears under the Devices icon while a
sendable drag is in progress, so a drop on a tile sends that to the device.
_Avoid_: drop zone, dock, drawer

**Face**:
How a device looks in pictures: its colours and optionally the picture the person chose for
it, drawn in a device outline. Remembered even while the device is away.
_Avoid_: skin, wallpaper (the phone's own), avatar

**Screen** (a device's):
The shape of a device's display as it told it: size, density, corner radii, cutouts and folds,
so the outline matches the real device. Same record as the arrangement uses.
_Avoid_: resolution, display (the Extend feature)

**Phones & Tablets**:
The Settings page listing paired devices, with pairing, Remove and Look again. The panel is
for use, this page for setup.
_Avoid_: Devices page, Mobile
