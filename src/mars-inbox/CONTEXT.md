# mars-inbox: crate notes

Words: see GLOSSARY.md. What it does and the bus surface: see README.md. Each folder under
`src/` has its own CONTEXT.md (`bus`, `store`, `gmail`, `slack`, `telegram`, `whatsapp`).

## Checks

`tools/check` (same as `make check`) is the standard: no comments, rustfmt, clippy pedantic
with `-D warnings`, tests. `clippy.toml` raises `future-size-threshold` to 24576 because
async-imap and grammers futures are about 22 KB; larger ones are `Box::pin`ned where awaited.

## How the parts fit

One binary, one process per account: `mars-inbox whatsapp`, `telegram`, `gmail`, `slack`.
Each service folder implements `bus::Backend` and runs a daemon; `bus/` is the only thing
the shell sees, `store/` the only thing on disk that history lives in. Nothing is kept in
memory to be shown later.

- An account's `id` names its unit and folders ("whatsapp2"); its `service` is where the bus
  name ends ("WhatsApp2"). The first account of an app has no number: `whatsapp` is
  `org.mars.Inbox.WhatsApp`, a second is `whatsapp2` and `org.mars.Inbox.WhatsApp2`.
- State lives under `~/.local/state/mars/inbox/<id>`, caches (what can be fetched again)
  under `~/.cache/mars/inbox/<id>`, and what the shell reads while it runs (a call's video)
  under `$XDG_RUNTIME_DIR/mars-inbox/<id>`.
- Exit codes 3 (logged out) and 4 (never linked) are the ones `mars-inbox@.service` does not
  restart on.
- Voice messages (`voice.rs`) are shared by WhatsApp, Telegram and Slack clips. Notifications
  (`notify.rs`, `chat_notes.rs`) are shared by all four; `lock.rs` is the one place a
  poisoned mutex is treated as impossible.
- `asked.rs`: a picture fetched in the background is asked for once at a time, and one that
  failed again after 5 minutes. `file_name.rs` cuts a sender's file name to what a folder
  can hold, keeping its extension; its `Part` is the half-fetched file beside it, removed
  unless put in place, and `write_whole` puts bytes already here in place through one.
- `public_agent.rs` fetches addresses somebody else chose (a link's page and picture, Slack's
  public pictures) and refuses those inside our own network: every name is checked where ureq
  resolves it, on redirects too. Behind an HTTP proxy ureq resolves only the proxy, so there
  the written address is checked before each connection, and a name without a dot is refused;
  what any other name leads to is the proxy's to know. Telegram makes its previews itself, Gmail fetches nothing a mail names, and
  WhatsApp's files and pictures come from WhatsApp's own servers.

## Notifications

- `notify.rs` talks straight to the notification daemon on the session bus. The body is plain
  text escaped here, since the daemon reads it as markup.
- `inline-reply` is the action that asks the server for a text field instead of a button
  press; the text comes back as NotificationReplied. Whether the server takes it is asked
  each time, because the shell that serves notifications can change.
- The key "default" is what a click on the notification does. `x-mars-reply-error` is the
  hint that shows why a reply typed into a notification didn't go (the typed text is kept).
- `watch` hands presses and closes on in the order the daemon sent them: a pressed button
  closes its notification right after, and the press must be seen while the notification is
  still known. When another daemon takes the name over (or none), ids the last one gave mean
  nothing (`ServerChanged`).
- `chat_notes`: one notification per chat, growing as messages come (the last 4 lines), gone
  when the chat is read anywhere, also while it is still being posted. A click opens the chat in the shell. Reply answers from
  the notification where its server takes the text, and opens the chat where it can't.
- One-time codes are only taken where the words say it is a code. "pin" counts only as
  upper-case PIN (a location pin or a pinned message is not a code). A number after a point
  or comma is not one (28.6129, 1,250). "123 456" and "123-456" are one code. Amounts (₹, Rs,
  INR, $, €, £ before it) and years (19xx, 20xx) are not codes. A code has 4 to 8 digits. The
  Copy button carries the newest line's code, a mail's from its whole text (`code_in_a_mail`, with fewer
  words, as a mail has many numbers): core offers it to Zen by that button's key.
  A mail made of HTML often has its code on a line of its own, below the words about it. A copied
  code goes to `wl-copy` on stdin (every program can read a command line), marked `--sensitive`
  so the clipboard history leaves it out.

## Voice messages

- Recorded as Opus in Ogg (what WhatsApp and Telegram both play) by `ffmpeg`, which ends when
  told so on its input ("q" finishes the file properly). Each service sends the file its own
  way.
- A recording nobody ended is ended after 10 minutes. Shorter than 700 ms was a slip of the
  finger: dropped, and its file is gone.
- The waveform is the loudness (root mean square) in `count` even parts, scaled so the
  loudest is 100 (all 0 for silence), values 0..=100.

## Call audio (`audio.rs`)

- 16 kHz mono; the microphone arrives in 60 ms frames, the speakers take what the call gives,
  20 ms at a time. Each side is its own PipeWire stream (`pw-record`, `pacat`; PipeWire
  converts rate and channels), open only while its channel lives, so no device is held
  between calls. Streams carry the media role "Communication" so other audio may duck.
- Speakers go through `pacat`, not `pw-play`: `pw-play` waits on its input when a frame is a
  moment late and holds nothing to cover it (a hole in the sound each time), where PipeWire's
  Pulse server holds `SPEAKER_AHEAD` of the stream and refills itself after running dry.
- The speaker step (20 ms) is the call's own step and so the ringback's: a bigger step would use
  up all the stream holds ahead between two of them.
- A stream that ends while its channel lives is opened again after 200 ms, doubling up to 2 s
  while it keeps ending (PipeWire's session manager restarting ends `pw-record` and `pacat`,
  and the call would go on deaf and mute). A stream that lasted 10 s has settled and starts
  from 200 ms again. Only 5 reopenings per stream are logged.
- Frames that come while the speakers are being reopened are dropped (a gap, not a delay). A
  full microphone channel means the call can't keep up: that frame is lost, not queued.
- `EchoCancel` loads PipeWire's WebRTC echo canceller for as long as it lives: a microphone
  and a speaker of its own in front of the session's, named for the account (one account's
  call never takes another's). The call's streams are aimed at it as they open, since one
  moved there afterwards would be taken back by whatever moves new streams (an equaliser).
  The session's defaults are never changed: whatever follows them (EasyEffects) would follow
  them into the canceller and around in a loop. One a crash left behind is cleared by the
  next start. `MARS_INBOX_ECHO_CANCEL=off` turns it off.
- An incoming call makes no sound here: core rings for it (its `inbox` module, from the `Call`
  property), so the sound chosen in Settings and the quiet times hold for every call. `Call.silent`
  is what core can't know: the chat is muted. The ringback the caller hears is ours: two 0.4 s
  buzzes of 400 + 450 Hz, then quiet, over a 3 s period.

## Screen share (`screen.rs`)

- Chosen the desktop's way: the ScreenCast portal asks (on Hyprland its share picker) and
  hands back a PipeWire stream, read by GStreamer (`pipewiresrc path=<node>`). The stream
  lasts as long as the `Screen` lives (dropped, its connection goes and the portal ends the
  session).
- Each portal ask is a call and then its answer, a Response signal on a request object of its
  own, listened for before asking. Response code 0 is done, 1 is "put away, nothing chosen",
  anything else fails.
- Source types asked for are monitor and window (1 | 2); the pointer is drawn into the
  picture (cursor mode 2) where the portal can.

## File types (`mime.rs`)

A file's type comes from how it starts, and only then from its name (a PNG called photo.jpg
is a PNG). `.m4a` with an mp4 header is audio, otherwise video.

## Cargo.toml: why each dependency

- `rusqlite` rides on the SQLite whatsapp-rust already builds in (libsqlite3-sys 0.40).
- `serde_json` reads PipeWire's graph (`pw-dump`) for the camera; it is the version
  whatsapp-rust already builds. `ureq` (rustls, no defaults) is likewise the version and
  features whatsapp-rust uses, so there is one copy in the binary.
- `whatsapp-rust` is pre-1.0 with breaking releases: pinned to a commit, moved deliberately.
  Feature `voip` brings its own call codec (MLOW) and the native relay; Opus is built in for
  peers that offer only that.
- `aes`, `cbc`, `hmac`, `sha2` check a video as it arrives (its streaming sidecar) so it can
  play before it's whole; the versions whatsapp-rust already builds.
- Telegram: `grammers-*` is pure Rust MTProto with its session kept in our own SQLite (no
  libsql); `grammers-client` takes only the `fs` feature.
- `async-channel` carries frames to and from a call (the microphone and the speakers are
  PipeWire's `pw-record` and `pacat`).
- Gmail: IMAP over the rustls (ring) already built in (`async-imap`, `tokio-rustls`,
  `webpki-roots`), mail read with `mail-parser` (1.0 wants a newer Rust), answers sent with
  `lettre`, HTML cleaned for the shell with `ammonia`. `chrono` gives the date an answer
  quotes, in local time.
- `tokio-websockets` is Slack's live socket: the version and features whatsapp-rust already
  builds, so it is one copy.
- `wayland-client` and `wayland-protocols` tell whether you are at the laptop
  (ext-idle-notify-v1), so Slack shows you active only then.

## Makefile

`setup.sh` runs `make install` detached: the first build compiles about 400 crates (minutes),
later ones only what changed. The build tree lives in the cache (`~/.cache/mars/inbox-target`),
not in the repo.
