# mars-link-camera

A linked phone or tablet camera as a camera of the laptop's. The device encodes H.264 and sends
each access unit over the link; the laptop daemon (`../daemon`, `cameras/`) passes them to the
system camera service (`src/mars-camera` in the dotfiles, `mars-camerad`), which decodes them
into that device's own camera (`link:KEY`), one of the cameras apps list. The device's camera
runs only while an app reads that camera: the service says so with `want`, and nothing else in
mars-link starts it (no D-Bus method, no other socket).

This crate is the wire only, with no dependencies, so the Android crate (`../android`) can use
`record` and `packets` too: `packets.rs` (names and the start numbers), `record.rs` (the
device's frames), `feed.rs` (the service's socket). The actor that joins them is the daemon's.

## Contract

### Packets (JSON, laptop and app)

- laptop → device `mars.camera.start {lens: "back"|"front", width: 1920, height: 1080, fps: 30}`:
  sent on the service's `want` on, and again with a new lens when `SetCameraLens` changes it while
  it runs. A device that goes (`gone`: unlinked, no lenses, withheld) loses its `want`, so it
  starts again only on the service's next `want` after the new offer.
- laptop → device `mars.camera.stop {}`: on `want` off, when the feed closes, when the device's
  camera stops being offerable or is withheld (`SetCameraOffered` off).
- laptop → device `mars.camera.keyframe {}`: the service asked (start, decoder error, gap), or the
  daemon dropped a frame (the feed's queue or its own record queue full, or an access unit
  larger than a feed message can carry), or the lens changed while the camera ran (the new
  lens's frames wait for its first keyframe, so no delta reaches the decoder before one). While it waits for that keyframe it drops the device's
  other frames and asks again at most once a second.
- laptop → device `mars.camera.ack {frame}`: every 15th frame received since the start, with that
  record's frame number (lets the device see its backlog).
- device → laptop `mars.camera.state {state: "idle"|"streaming"|"allow"|"denied"|"busy",
  lenses: [...]}`: when a link opens and on every change. "allow" means the in-use Allow tap is
  waited for, as for the microphone. Empty `lenses` = no camera to offer.
- Capabilities: the daemon answers with `mars.camera.state` incoming and start, stop, keyframe,
  ack outgoing. Frames are records, never a packet.

### Frames (binary, device → laptop, `record.rs`)

A link message whose first byte is 4 (0 a file chunk, 1 the core's own, 2 a display frame,
3 audio, `{` a packet). Big-endian, on the live lane; on overflow the device drops until the
next keyframe and asks its encoder for one.

| bytes | field |
|---|---|
| 0 | 4 |
| 1 | flags: bit 0 keyframe |
| 2..4 | rotation (u16), degrees clockwise to upright |
| 4..8 | frame number (u32) |
| 8..16 | captured at (u64, µs, the device's clock) |
| 16.. | one H.264 access unit, Annex B |

### Feed socket (daemon ⇄ camera service, `feed.rs`)

`/run/mars-camera/feed` (the service's runtime folder, root-made, so no session program can stand
in for it), `AF_UNIX` stream; the service listens, the daemon connects. Each message: u32 LE
length (type byte + payload), u8 type, payload. Messages over 16 MiB or of length 0 close the
feed.

| type | way | payload |
|---|---|---|
| 1 offer | daemon → service | utf-8 `key\tname\tlenses` (lenses comma-separated; control characters in the name become spaces) |
| 2 gone | daemon → service | utf-8 key: unlinked, no camera any more, or withheld |
| 4 frame | daemon → service | u16 LE key length, the utf-8 key, u8 flags, u16 LE rotation, u64 LE capture µs, one access unit |
| 5 want | service → daemon | u8 on/off, utf-8 key |
| 6 keyframe | service → daemon | utf-8 key |

Types 3 (use) and 7 (state) were the single-camera source choice; they are gone, and a type the
daemon doesn't read is skipped. Each frame names its device, so several devices can stream at
once; the daemon forwards only frames from a device it has started (wanted on).

### D-Bus (`org.mars.Link1`, the daemon's)

- `Cameras() -> a(ssssas)`: one row per linked device whose app told lenses, and one per withheld
  paired device (lens "" and no lenses while it isn't linked or told none): key, state, detail,
  lens (the chosen one, else front, else the first), lenses. A paired device with no row is
  offered. State: `withheld` (the user turned the device's camera off here: not offered), `off` (no feed: the camera service isn't running,
  or `--state` without a test feed; detail says which), `allow`, `denied`, `busy` (as the device
  tells, with a sentence), `starting` (wanted, no frame yet), `on` (frames arriving), `ready`.
- `SetCameraLens(s device, s lens)`: the lens kept per device in `camera.json` ("" forgets the
  choice), used for the next start; a running device restarts with it. Refused with words: a
  device that isn't paired, a lens that isn't back/front or that the device lacks; a device that
  isn't a key is invalid arguments. It never starts a camera.
- `SetCameraOffered(s device, b on)`: off withholds the device's camera (kept in `camera.json`
  as `withheld`): `gone` to the service, a running camera stops; on offers it again. Default on.
  Refused as `SetCameraLens` for a device that isn't paired. Both answer once the change is
  applied and `Cameras()` shows it.
- `CamerasChanged()` on every change of a row.

## The daemon's actor (`../daemon/src/cameras/`)

- `mod.rs`: one task owning the devices (key → name, told state and lenses, what was offered,
  the lens started), the keys the service wants and the choices. Every change runs
  `follow`: offers, `gone`s, starts and stops are whatever differs from what was last sent. A
  device that unlinks is forgotten here and must tell its state again on the next link; a
  `mars.camera.state` from a device that isn't linked is dropped. Every `gone` drops the
  device's `want`. Camera records come through their own queue of 30 (full: dropped, a keyframe
  asked). `camera.json` is written off the actor, by one task that always writes the latest.
- `monitor.rs`: one connection: a reader task (parses, posts to the actor) and a writer task
  (control messages first, then frames from a queue of 30; a full queue drops the frame, asks the
  device for a keyframe and forwards nothing until one comes). A closed feed (either task) stops
  every started device, forgets the offers and `want`s, and opens again after the backoff: 1 s,
  doubling to 30 s for every connection that closed within 5 s with nothing heard on it (the
  service refusing it, or another feed client taking its place); one that lasted or was heard
  from resets it to 1 s. Only the first reopen after a good connection logs at info. The timer
  runs only while a device has a camera to offer. On reconnect every device is offered again.
- `device.rs`: one device's state, its row (`CameraRow`, a named struct with the signature
  `(ssssas)`) and the keyframe re-ask limit; pure, unit-tested.

## Tests

Unit tests: `record.rs` and `feed.rs` (every message both ways, split reads, several messages
in one read, bad lengths, the largest frame), `../daemon/src/cameras/device.rs` (default lens,
rows, the ack count, the keyframe re-ask limit). The end-to-end test is
`../daemon/tests/camera.rs` (`../daemon/CONTEXT.md`, "Tests").
