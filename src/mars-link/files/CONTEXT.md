# mars-link-files

Sending files over the link, both ways, written once for both ends: the laptop daemon
(`../daemon`, `files/`) and the Android app (`../android`, JNI) run this same engine over
`mars-link-core`. It knows the file packets and nothing about D-Bus, JNI, MediaStore or
notifications: callers hand it open files and hear back through `TransferEvent`s.

## Shape

- `Transfers::new(node)` gives the engine and its event receiver. Callers pass every link
  message through `on_message(peer, bytes)` first; `true` means it was a file message and is
  handled. `send(peer, files, sources)`, `accept(transfer, sinks)`, `refuse(transfer, refusal)`
  and `cancel(transfer)` drive it; each transfer runs in its own task.
- `Sources::open(index)` and `Sinks::{create, keep, discard}(index)` hand over `std::fs::File`s,
  opened lazily, one file at a time (a few thousand photos never hold a few thousand descriptors on
  the laptop). `ReadyFiles` wraps files already open (the app's descriptors, tests). `keep`
  returns where the file now is; the daemon renames its `.part` there, the app answers "".
- Events: `Offered { transfer, peer, files, app }` (names already made safe: no `/`, `\`, control
  characters, `..`, at most 200 bytes with the extension kept), `Progress { done, total }` (bytes,
  at most every 250 ms each way), `Saved { index, location }` (receiving: one file is complete and
  kept), `Ended { outcome }`: `Done`, `Canceled { here }`, `Refused(NoSpace { free } | Declined)`,
  `Failed(Failure)`. `Ended` comes after the writer has closed and discarded everything.
- Names, contents and paths are never logged; counts, sizes and speeds are.

## Wire

Control packets are the KDE-style JSON packets (`{"id", "type", "body"}`); data is binary, so
it never goes through JSON or base64. A binary message starts with byte 0 (no JSON packet can).

- `mars.file.offer` `{transfer, files: [{name, size, mime}]}`. Transfer ids are random, below
  2^53 (JSON numbers stay exact in Kotlin and JS), chosen by the sender.
- `mars.file.answer` `{transfer, accepted, refused?: "space" | "declined", free?}`.
- data: `0`, transfer (u64 BE), file index (u32 BE), offset (u64 BE), then up to 65 472 bytes:
  one message is exactly one link record. Every file sends at least one chunk (an empty file one
  empty chunk), so positions are `(file, offset)` and `(count, 0)` is the end.
- `mars.file.ack` `{transfer, file, offset, resend}`: the receiver has everything before that
  position on disk (sent every 512 KiB written or second, so a link under 64 KB/s beats the sender's 8 s
  rewind, at each file's end, and `(count, 0)` at the end).
  `resend: true` asks the sender to go back to it.
- `mars.file.cancel` `{transfer, reason}`: "canceled" (a person), "failed" (couldn't read or
  save), "stalled" (no data for a minute), "unknown" (a chunk for a transfer this side doesn't
  have: it restarted).

## Flow control and fairness

- The sender keeps at most 8 MiB past the last ack in flight and reads 16 chunks at a time with
  `pread` on a blocking thread, so nothing is buffered beyond that; the receiver's writer thread
  writes with `pwrite` and only acks what is written, so a slow disk slows the sender.
- Chunks go through the core's bulk lane (`NodeHandle::lane`, see core CONTEXT.md): a small
  queue the link writer drains only when its normal queue is empty. Clipboard, media, display and
  pings keep their place; measured during a full-speed transfer on loopback, small messages
  arrived in at most 25 ms with it and 8 ms against it.

## App updates

`send_app_update(peer, file, source, AppUpdate { version_code, sha256 })` sends one file (the
app's APK) like any other, with `app: {versionCode, sha256}` on the offer; `Offered.app` carries
it on the other side, so the receiver puts it aside instead of in Downloads (the daemon refuses
one, the app installs it). It runs at low priority: while any other transfer is live on this side
(sending, receiving or offered), it sends one chunk per 500 ms (about 128 KB/s), enough to keep the
other side's one-minute stall check and the sender's 8 s rewind quiet, then full speed again.

## Clipboard pictures

What a transfer is for is its `Purpose`: `Files`, `AppUpdate` or `Clipboard`.

`send_clipboard(peer, file, source, ClipboardCopy { timestamp, connect })` sends one copied
picture like any file, with `clipboard: {timestamp, connect}` on the offer (ms of the copy;
`connect` when it is the link-open sync, which the receiver takes only if newer than its own
copy). `Purpose::Clipboard` carries it; the receiver keeps it off Downloads, notifications and
transfer lists and puts it on its clipboard (`../daemon/CONTEXT.md`, "Clipboard"). Normal
priority: a copy is something a person waits for.

## Moving between cable and Wi-Fi

Resumed, not failed: the core keeps a network link and a cable link up at once and the two are
not ordered against each other, so every chunk carries its position and the receiver takes only
the next one it expects. Duplicates are dropped; a gap (chunks raced ahead over the new link)
asks once a second for a resend from the expected position. The sender asks the core for the
best lane every 250 ms, so a plugged cable is used at once; a lane whose link ended means
"resend from the last ack" over whatever link is left. With no ack for 8 s it resends from the
last ack too; with no progress for a minute (no link at all) the transfer fails as "the link
was lost". A peer that restarted answers chunks with "unknown", so that side fails at once.
Ended transfers are remembered for 10 minutes: a lost final ack is answered again.

## Tests

`tests/transfers.rs`, two nodes in one process (needs a private network up, as core's):
300 MiB plus an empty, a 1-byte and a 70 KB file with a hash check (about 600 MB/s on loopback
here); 20 pings each way during a transfer that can't end first (64 GiB sparse, into
`/dev/null`); cancel from each side (the partial file discarded); a refusal for space; a
transfer that moves to a cable (a throttled in-memory pipe, its bytes counted) and back to the
network mid-way; an app update offered beside a 300 MiB transfer says so (`app`), takes under
4 MiB until that one ends, then arrives whole.

Loopback is faster than the tests can react, so nothing races the transfer: each side's pump can
hold chunks after a number of bytes (`hold_chunks_after`, `release_chunks`). The cancel test
holds after 8 MiB, so the cancel always lands mid-transfer; the cable test holds the network
while the cable is plugged, so the rest goes over the cable. Every wait has a limit (a test
fails, never hangs). Each side's folder is under `CARGO_TARGET_TMPDIR` (on disk in the target
dir, not tmpfs), so a killed run leaves its few hundred MB there and not in RAM; the other
crates' integration tests do the same.
