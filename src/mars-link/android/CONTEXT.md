# mars-link-android

`libmarslink.so`: `mars-link-core` for the Android app, through JNI. The app's Gradle build
makes it before every build (`cargo ndk -t arm64-v8a --platform 30 build --release -p
mars-link-android`, target folder `~/.cache/mars/link-android-target`), from the folder named by
`marsLink.dir` in the app's `local.properties`. Only a machine with the app's source and the Android SDK builds it; `tools/check` lints it
on the host.

## The Java side

One class, `com.marslinux.link.LinkCore`, all static:

- `void start(String stateDir, String name)`: starts the node on its own thread with a
  current-thread tokio runtime. One node per process, never stopped (the process ending stops
  it); a second call throws `IllegalStateException`, as does a failed start.
- `String nextNotice()`: blocks until the next notice, as JSON: `{"kind": "devicesChanged"}`,
  `{"kind": "pairingRequest", "name", "device"}`, `{"kind": "pairingEnded"}`,
  `{"kind": "pairingCodeChanged", "code"}` (laptops only),
  `{"kind": "message", "device", "message"}`. Null once the node has stopped. Run it on one
  thread of its own.
- `byte[] nextFrame()`: blocks until the next display frame (a link message whose first byte
  is 2, `../display/CONTEXT.md`), the whole message; null once the node has stopped. Frames
  never reach `nextNotice`. At most 16 wait; more are dropped (the laptop keeps only a few
  unacknowledged anyway). One thread of its own.
- `byte[] nextAudio()`: blocks until the next speaker record (a link message starting `3, 0`,
  `../audio/CONTEXT.md`), the whole message; null once the node has stopped. Clock pings are
  answered in Rust (below); microphone and pong records arriving here are dropped. Audio never
  reaches `nextNotice`. At most 32 wait; more are dropped. One thread of its own.
- `boolean sendRecord(String device, byte[] record)`: one record (a microphone record, or a camera record: kind 4)
  `try_send` on the device's live lane. False when the device isn't linked or the lane is full;
  never waits. The lane is cached per device and asked for again when it is gone or closed, so
  the first call after a link opens may take one trip through the node's task.
- `String call(String request)`: a JSON request, answered as `{"ok": value}` or
  `{"error": "reason"}`. Blocks (a join waits for the laptop's confirm, up to 5 minutes), so
  never on the main thread. Requests, by `op`:
  - `publicKey`; `devices` (each: `key`, `name`, `via` null/"network"/"cable"/"bluetooth", `address`,
    `presence`: the laptop's Bluetooth marker UUID, `directGroup`: `{name, passphrase}` or null);
  - `readCode` (`code`): `{laptop, presence, directGroup}` without joining, so the app can join
    the laptop's group (Wi-Fi Direct) before `join`;
  - `join` (`code`: the pairing code text; `description`, optional: `{"model", "screen"}`, the
    screen as the `mars.display` body, sealed into the pairing message for the laptop to draw);
  - `openCable` (`fd`: the accessory's descriptor from `ParcelFileDescriptor.detachFd()`, `laptop`:
    `UsbAccessory.getSerial()`, which is the laptop's key): links over the cable and answers the
    laptop's key. Rust owns the descriptor from then on and closes it when the link ends; the
    app must not close it (one left open blocks every later plug until the process dies);
  - `bluetoothChannel`: the PSM the laptop listens on for L2CAP channels;
  - `joinReaching`: whether a `join` is still looking for the laptop; `offerJoinCarrier` (`fd`:
    one end of a socket pair the app pumps to and from an L2CAP channel) hands that join a way to
    the laptop and answers whether it took it; `openBluetooth` (`fd`, `laptop`) links over such a
    channel, as `openCable` does. Rust owns each descriptor from the call on (`channel` wraps it
    as a Unix stream);
  - `send` (`device`, `message`: the packet as text), `forget` (`device`);
  - `networksChanged` (call it from the app's network callbacks, and when its Wi-Fi Direct group
    comes or goes: apps can't watch netlink), with `place`, optional: the Wi-Fi network it is
    on as `"<subnet> via <gateway>"`, the key the core keeps other subnets under
    (`../core/CONTEXT.md`, "Other subnets"); without it the core reads `/proc`, which Android
    doesn't let apps read, so it keeps and reaches nothing.
  - `lookNow` (`place`, as above): the person asked to look for a laptop now. The core reads the
    networks again and announces at once, its backoff back at 2 s (`NodeHandle::look_now`); the
    app restarts its own lookups beside it (the app's `Reach.lookNow`).
  - files (`../files` runs them; descriptors from `ParcelFileDescriptor.detachFd()`, owned and
    closed by Rust from then on, even when the request fails): `sendFiles` (`device`, `files`:
    `[{name, size, mime, fd}]`, readable with `pread`; `clipboard: {timestamp, connect}` makes it
    a clipboard picture, exactly one file) answers the transfer id; `acceptFiles`
    (`transfer`, `fds`: one writable descriptor per offered file, in order), `refuseFiles`
    (`transfer`, `free` when it is for space), `cancelTransfer` (`transfer`) answer a bool.
- `{"kind": "linkReplaced", "device"}`: a device's link gave way to another while it stayed linked;
  what was on its way may be lost.
- File notices: `{"kind": "fileOffer", "transfer", "device", "files": [{name, size, mime}],
  "app", "clipboard"}` (names already safe; `app` is null, or `{versionCode, sha256}` for a new build of the
  app the laptop pushes: see `../files` CONTEXT.md, "App updates"; `clipboard` is null, or
  `{timestamp, connect}` for a copied picture: `../files` CONTEXT.md, "Clipboard pictures"), `transferProgress`
  (`transfer`, `done`, `total`), `fileSaved` (`transfer`, `index`: that descriptor is written
  and closed), `transferEnded` (`transfer`, `outcome`: "done", "canceled" + `here`, "refused" +
  `free` when for space, "failed" + `reason`). File messages never reach the app as `message` notices.

The app holds a Wi-Fi multicast lock while it wants beacons: without one, Android drops
broadcast datagrams to save power. Logs go to logcat under the tag `mars-link`.

The cable's stream (`accessory_stream.rs`) is two `tokio::fs::File`s on the one descriptor
(dup'd), so a read waiting for the laptop never holds up a write. A zero-length read is a
zero-length USB packet, not the end: it reads again (64 in a row count as the end).

## Audio routing (`audio.rs`)

`pass_on` hands every message whose first byte is 3 (`mars_link_audio::record::is_audio`) to
`audio::route`, ahead of the file and notice paths:

- ClockPing: answered at once, on the notice router's task, with `pong_for(message, now)` over the
  peer's live lane (`NodeHandle::live_lane`, `try_send`; a busy lane drops the pong). `now` is
  `CLOCK_MONOTONIC` in ns through `rustix`, the same clock as `System.nanoTime()` and
  `AudioTimestamp.nanoTime`, read when the notice is taken off the router's queue.
- Speaker: pushed on the 32-record queue `nextAudio` reads (`try_send`; full drops).
- Anything else (microphone, pong, unknown kinds): dropped.

`audio::Lanes` is the per-peer live-lane cache the pong and `sendRecord` share.
