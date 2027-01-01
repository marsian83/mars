# mars-core: the interface between core, ui and locker

The contract between core, ui and locker: the wire protocol, every topic and command of every
module, and the process model. `mars-idle-sleep` checks the host is alive through
`$XDG_RUNTIME_DIR/mars-core.pid`.

Names used below: **core** = the Rust daemon `mars-core`; **ui** = the bar and panels process;
**locker** = the ext-session-lock process; **ctl** = `mars-core-ctl`, a small command line client.

---------------------------------------------------------------------------------------------------

## 0. The decisions in short

1. Transport: core's own Unix stream socket, **one JSON object per line** (not length-prefixed),
   one connection per client, everything on it in one order.
2. Four kinds of topic: `state` (an object; changes are JSON merge patches), `list` (rows with ids;
   changes are index operations the core computes by diffing), `stream` (latest value only, may
   drop), `events` (moments, no state). Every topic starts with a snapshot.
3. Commands carry an id and get exactly one reply. A command's state changes are sent **before**
   its reply. Commands without an id are fire-and-forget (sliders, typing).
4. Binary data travels as **file paths** (cache files, or files in `$XDG_RUNTIME_DIR/mars/`). No fd
   passing in version 1. The lock screen's frames are designed out: the locker draws its own Now Bar
   from core's topics.
5. Prompts (polkit, Wi-Fi passphrase, Bluetooth codes) are **rows of a list topic**, not events, so
   a ui that restarts sees them again.
6. The ui tells core which surfaces are shown (`ui.shown`). It decides the "only while the panel is
   open" behaviours.
7. Core owns the front door `$XDG_RUNTIME_DIR/mars-shell.sock`, a datagram socket of words, which
   key bindings, scripts, setup.sh and mars-dictate send to.
8. Core: tokio on one thread, no blocking calls on it, blocking work on a small pool, every module
   supervised (a panic restarts that module only).
9. Power and VPN logic live in core. The inbox daemons stay separate processes; core bridges them.
   Root helpers stay separate.

---------------------------------------------------------------------------------------------------

## 1. Transport and wire format

### 1.1 What the link must carry

| need | size and rate | notes |
|---|---|---|
| bar state (workspaces, Wi-Fi, sound, battery, VPN, media title, Claude, inbox count) | a few KB, a handful of changes a second at most | must be right at first frame after connect |
| key press -> OSD | 1 message per key, held keys repeat ~30/s | must stay in order |
| typing in the launcher -> rows | 1 query per key, at most 8 rows back | ranks on every key |
| notification list | up to 50 rows, pictures | pictures are big (screenshots) |
| chat thread | thousands of messages, paged 50 at a time | daemon already pages (`ListMessages(chat, before, limit)`) |
| clipboard history | unbounded | ~400 chars preview each |
| emoji table | 1,923 + 150 rows, static | |
| visualiser | 5 floats at 20 fps | only while shown and playing |
| touchpad swipe | ~100-125 updates/s during a swipe | lossy is fine, latest wins |
| dictation level | ~31/s | lossy |
| album art, avatars, thumbnails, stickers | files already on disk or downloaded to a cache | |
| call video | H.264 in named pipes made by the inbox daemon | the ui decodes |
| prompts with secrets | polkit password, Wi-Fi passphrase, PIN | same uid only |

### 1.2 Alternatives that lost

- **D-Bus on the session bus** (`org.mars.Shell1`). QtDBus has no QML side, and nested `a{sv}`
  values need hand-written demarshalling per shape; lists would need per-row objects or custom
  signals. Subscribe-then-GetAll races unless done with care, and there is no snapshot-plus-patch
  idea. A dev core beside the live shell would need every bus name renamed. Its plus: `busctl`,
  `gdbus` and introspection, and a clean `Shell1` to `Shell2` version bump.
- **varlink**: a connection carries one call at a time, and a streaming ("more") reply occupies
  it, so several subscriptions need several connections and the single ordered stream is lost. No
  Qt client.
- **A hybrid** (D-Bus for scripts, own socket for the ui): not now. If scripts outside this repo
  ever need core, a thin D-Bus facade can be added as one more client of the hub without touching
  the ui protocol.

### 1.3 Decision

Own Unix stream socket, one JSON object per line, topics with snapshot-then-changes, commands with
ids and replies, events, and binary data as file paths. It is less glue than D-Bus on the Qt side
(where nested variants hurt most), it gives an atomic snapshot and coalescing under load which D-Bus
cannot, and it keeps a dev core next to the live shell trivially apart.

Details:
- **Lines, not length prefixes.** Compact JSON never contains a raw newline, so `\n` is a safe
  frame end; it makes `nc -U` + typing a test, and `QLocalSocket::readLine` / `BufRead::read_line`
  the parsers. Limit: 16 MiB per line; longer closes the connection.
- **No fd passing in version 1.** `QLocalSocket` cannot pass fds without native `recvmsg` code, and
  nothing needs it once the locker draws its own Now Bar and the visualiser is 5 floats.
- **Core computes list diffs.** Modules publish whole values; the hub turns them into merge patches
  and keyed list ops. Modules stay simple; ui models get minimal changes.
- **Lossy `stream` topics** for swipe, wave and mic level, so a busy ui never queues stale frames.
- **The "one ordered stream" is not the main win** (D-Bus also orders per connection). The wins are
  the atomic snapshot, coalescing under back-pressure, and simple generic models in both toolkits.

### 1.4 Measurements (`bench/`; median, p95, worst of 5 runs)

- **M1 encode/decode**: serde_json encode and Qt `QJsonDocument::fromJson`+`toVariant` decode of
  (i) the real `cliphist list` output as list rows (expect a few hundred KB), (ii) a 2,000-row
  synthetic launcher list, (iii) the emoji table, (iv) one small patch. 200 runs each. Budget:
  largest snapshot under 5 ms decode, a small patch under 50 microseconds.
- **M2 round trip**: `core.ping` command to `ok`, 10,000 times, idle and under load (one busy loop per CPU);
  and the same through a zbus method call via dbus-broker for comparison. Budget: p99 under 1 ms.
- **M3 key to pop-up**: timestamp in `mars-shell-send`, at core receive, at `osd.show` send, at ui
  receive. Budget: under 2 ms added.
- **M4 idle wake-ups**: core with ui connected, 10 min idle, `/proc/<pid>/task/*/sched` switches.
  Budget: only module timers (power 30 s, VPN 10 s while connected, watchdog 5 s, stall
  detector 7.5 s).
- **M5 memory**: core PSS idle and with every topic subscribed.
- **M6 connect burst**: hello to all bar snapshots received. Budget: under 10 ms.

---------------------------------------------------------------------------------------------------

## 2. The protocol

### 2.1 Socket, roles, framing

- Stream socket `$XDG_RUNTIME_DIR/mars/core.sock`, directory mode 0700, socket 0600. Core checks
  `SO_PEERCRED` uid equals its own and closes otherwise. Path override: `MARS_CORE_DIR`.
- Front door: datagram socket `$XDG_RUNTIME_DIR/mars-shell.sock`, owned by core (2.10).
- Core binds both sockets itself. It also takes sockets passed by systemd (`LISTEN_FDS`, named
  `core` and `front`); the shipped units start core directly and don't pass any.
- One JSON object per line, UTF-8, `\n` ends a message. Every message has `"t"`.
- Integers above 2^53 travel as strings (QML numbers are doubles). All ids are strings.
- Times: wall clock as `ts` = integer ms since the epoch; durations as float seconds.
- Paths are strings in one encoding (`util/wire_path.rs`). The modules that carry file paths
  use it everywhere (commands, replies, rows, topic segments, helper calls, journal): `files`
  (picker and portal answers included), `fileops`, `trash`, `props` (`link_target` is text to show), `explorer` (FileManager1) and `spawn.cmd`'s `folder`. Other
  modules' paths (settings, theme, camera, ...) are plain UTF-8 text. A path that is valid UTF-8 is itself; any other is a
  NUL (`\u0000`, which no path holds) then its bytes, `%` and each byte of a broken UTF-8
  sequence written `%XX` (`/a/caf\xe9 %.txt` → `"\u0000/a/caf%E9 %25.txt"`). Core accepts any
  `%XX` after the NUL. The ui passes paths and ids back as they came and shows `name` (U+FFFD
  where a byte isn't UTF-8); it never builds a path from a shown name or joins a typed name to
  a path (a save answer sends the folder and the name apart). `Shell.parentPath`/`pathWithin`/
  `shownPath` (ui) read the same encoding byte for byte; `shownPath` puts one U+FFFD per
  maximal invalid run, exactly as core's `to_string_lossy` does for `name`.
- Roles: `ui` (one at a time; a new one replaces the old: `bye why=replaced`), `locker` (one),
  `ctl` (any number: ctl, scripts, tests). Only `ui` may answer prompts. Only `ui` gets `ui.*` events.
  A live core gives `ui` and `locker` only to `mars-ui.service`'s main process (the peer's pid);
  anyone else gets `bye why=role`. Dev and test cores take the role as claimed.

### 2.2 Handshake and version check

```
-> {"t":"hello","proto":1,"role":"ui","build":"3f2a9c1","pid":4242}
<- {"t":"welcome","proto":1,"build":"3f2a9c1","session":"8c1e…","profile":"live",
    "topics":[{"name":"audio","kind":"state"},{"name":"notify.list","kind":"list"}, …]}
```
- `proto` is one integer. It bumps only for breaking changes. Additions (new topics, fields,
  commands) never bump it; both sides ignore unknown fields, and core answers unknown commands with
  `err unknown`.
- Mismatch: `<- {"t":"bye","why":"proto","proto":2}` and core closes. The ui exits with **status
  3**; its unit has `RestartPreventExitStatus=3`, so it does not restart-loop. Core posts one
  notification: "The shell's UI is older than its core · Super+Shift+R updates both". setup.sh
  restarts core first, then the ui, so this only shows if a build failed half-way.
- Same `proto`, different `build`: logged once, works.
- `session` changes when core restarts. A ui that sees a new session must re-send `ui.shown` and
  forget everything it cached (it gets fresh snapshots anyway).

### 2.3 Topics

Kinds:

| kind | value | change message | on subscribe |
|---|---|---|---|
| `state` | one JSON object | `set`: a JSON merge patch (RFC 7396: objects merge, `null` deletes a key, arrays are replaced whole) | `snap` |
| `list` | ordered rows, each an object with a string `id` | `list`: ops by index | `snap` |
| `stream` | latest value only | `val`; core keeps only the newest unsent value per client | `snap` (last value or null) |
| `events` | none | `ev` | nothing |

Names are `module.name`. A topic can take arguments as path segments, percent-encoded:
`inbox.thread/whatsapp/12036302%40g.us`, `calendar.events/2026-10-26/2026-12-06`. A topic with
arguments exists while someone subscribes to it, and core drops it (and its work) after the last
subscriber leaves.

```
-> {"t":"sub","id":"s1","topics":["audio","notify.list","osd"]}
<- {"t":"snap","topic":"audio","seq":1,"data":{"ready":true,"sink":{…},"source":{…}}}
<- {"t":"snap","topic":"notify.list","seq":12,"data":[{"id":"7","app":"Firefox",…}]}
<- {"t":"ok","id":"s1"}
<- {"t":"set","topic":"audio","seq":2,"data":{"sink":{"volume":0.5}}}
<- {"t":"list","topic":"notify.list","seq":13,"ops":[{"op":"insert","at":0,"rows":[{…}]},
                                                    {"op":"remove","at":50,"n":1}]}
<- {"t":"val","topic":"media.wave","data":[0.31,0.12,0.4,0.05,0.0]}
-> {"t":"unsub","topics":["notify.list"]}
```

- `seq` counts per topic per core session. The next change of a topic has `seq` one higher than
  the last. A client that sees a gap, or an op that does not fit (an `update` whose `id` differs
  from the row at `at`), sends `{"t":"resync","topic":"…"}` and gets a fresh `snap`.
- **A `snap` can come at any time** and replaces the topic's value (back-pressure uses this).
- **A big list comes in parts.** A `list` topic's `snap` holds rows up to about 256 KiB of JSON;
  with `"more":true` the rest follows as `{"t":"rows","topic":"…","seq":S,"data":[…],"more":true}`
  lines with the snap's own `seq`, each appended at the end, the last without `more`. No list line
  topic's line is over about 1 MiB (only a single row bigger than that). Changes queued after the snap come
  after its last part. A `rows` whose `seq` is not the topic's current one is stale (the client
  asked for a resync meanwhile): drop it, or resync if none is pending. A change whose ops would
  take over 1 MiB, or that is a whole `reset`, comes as a fresh `snap` (in parts) at the change's
  `seq` instead. A `set` or `list` while parts are still due means parts were dropped: resync.
  On a first load the ui shows the first part at once, appends the rest, and turns `ready` only
  at the last; a list already shown stays as it is until the new one is whole. `unsub`
  drops the parts not yet sent (leaving a huge folder doesn't make the next one wait).
- List ops, applied in order, each index meaning the list as left by the ops before it:
  `{"op":"insert","at":i,"rows":[…]}`, `{"op":"remove","at":i,"n":k}`,
  `{"op":"update","at":i,"id":"…","set":{merge patch}}`, `{"op":"move","from":i,"to":j}`,
  `{"op":"reset","rows":[…]}` (core picks reset when it is smaller than the ops).
- Unknown topic: `err` with `code: "unknown"` and `detail.topic`.

### 2.4 Commands, replies, errors

```
-> {"t":"cmd","id":"c41","do":"wifi.join","args":{"network":"/net/connman/iwd/0/3/6d61…_psk"}}
<- {"t":"set","topic":"wifi.networks", …}          (its effects first)
<- {"t":"ok","id":"c41","data":{}}
<- {"t":"err","id":"c42","code":"failed","msg":"Out of range","detail":{"dbus":"net.connman.iwd.NotFound"}}
```
- `do` is `module.verb`. `args` is an object. Exactly one `ok` or `err` per command with an `id`.
- Without `id` (fire-and-forget): no reply. Used for high-rate input: `audio.set` while dragging,
  `launcher.query` per key. Core keeps **latest wins** per (command, target) for these.
- Replies can come out of order between modules; commands to one module run in the order sent.
- **Effects before reply**: everything a command changed that core knows of when it replies is
  sent before the reply. A ui that gets `ok` already has the new state.
- Error codes: `bad_request`, `unknown`, `not_found`, `busy`, `denied` (permission, or a dev core in
  observe mode), `unavailable` (backend not running: iwd, BlueZ, PipeWire), `unreachable` (a
  server on the web didn't answer: no internet, or the server is down), `timeout`, `canceled`,
  `failed` (the backend said no; `msg` is the user-facing text), `internal`.
  **As built (camera):** `exists` (a preset's name that is taken: `camera.save`, `camera.rename`, `audio.effects.save`, `audio.effects.rename`).
  **As built (files):** `exists` (a path that is taken: a pick's save answer without `replace`,
  `files.rename`, `fileops.new_folder`, undo).
  **As built (arrangement):** `unknown_thing` (no connected screen has that id),
  `last_screen` (the change would leave no screen lit), `trying` (a risky change while another
  waits to be kept).
  `disconnected` is made up by the client for commands lost when the socket dropped.
- `msg` is the exact string the panel shows for that error ("That password didn't work. Try
  again.", "Bluetooth is held off, maybe by a switch on this computer"). The mapping lives in core, once.
- Timeouts are per command, default 30 s; `wifi.join` 180 s,
  `wifi.wps` 130 s, `bluetooth.pair` 150 s, `bluetooth.connect` 60 s, `inbox.*` file sends 300 s,
  commands that wait for a password (VPN import) none.

### 2.5 Events

`{"t":"ev","channel":"osd","ev":"osd.show","data":{…}}`. An event is self-contained (it carries
what it needs, it does not point into state). `channel` is the one it was sent on: a client hands
the event to that channel's subscribers, and a channel's name need not be its events' first word
(`settings.events` carries `settings.raise`). Events are for moments that mean nothing after a
reconnect: an OSD pop-up, "toggle this panel". Everything else is state, so a ui that reconnects
loses nothing.
Event channels are subscribed like topics (kind `events`): `osd`, `ui` (only to the active ui),
`session.events` (**As built:** was `session`; topics and channels share one name space, and
`session` is the state topic), `inbox` (`inbox.signal {service, name, args}`, every
signal of the inbox daemons).

### 2.6 What the ui tells core

- `ui.shown {"surfaces":["bar","wifi","notifications"]}`: the full set, sent on every change and
  after every (re)connect. Released when the connection closes. Core uses it for every rule
  that says "while the panel is open": Wi-Fi passphrase asks, Bluetooth discovery and pairing
  prompts, toasts held back while the notification center is open, an extension's parts (`ext.ID.PART`),
  power's details, media stream
  tracking and auto-sync, refresh of clock-dependent text.
- `ui.pref.set {key, value}`: the few view preferences that are stored
  (`media.lyrics_open` -> `media.json`, `power.details_open` -> `power.json`), same files.
  `panes.NAME` (a side pane's width in px, `PaneEdge`) -> `$XDG_STATE_HOME/mars/panes.json`,
  kept by the `core` module; a `null` value removes the key, so the pane is back at its default.
- The locker sends `ui.shown {"surfaces":["lock"]}`; `session.locked` follows from it.

### 2.7 Back-pressure

- Each client has one writer task and a queue of ready lines. Core never blocks a module on a
  client.
- Over 4 MiB queued: core stops queueing changes for `state` and `list` topics of that client and
  marks them dirty; `stream` values keep only the newest; events still queue. When the queue drains
  under 1 MiB, core sends one fresh `snap` per dirty topic. So a slow ui catches up with the present,
  not with history.
- Over 32 MiB, or a write blocked for 10 s: `bye why=lagging`, close. The client reconnects.
  A list snapshot doesn't count: the queue holds the list itself (shared, not copied) and makes
  each part's line as the writer gets to it, so a 100,000-row folder never nears the limit.
  Instead, a list change that would go out as a snapshot while one is still queued marks its topic
  dirty, and dirty topics get their `snap` only once no list snapshot is queued, so a slow reader
  holds at most one list per topic it asked for plus one.
- Core reads each client's commands in order but runs slow ones as tasks, so one slow command does
  not hold up the next. A module's mailbox holds 64 commands; full means `err busy`.

### 2.8 Reconnects

- **Core restarts** (crash, update): clients see EOF. The ui keeps drawing its last state, marks it
  stale after 1 s (panels show their "loading" look), reconnects with backoff 50 ms doubling to 1 s,
  forever, sends `hello`, `sub` (all topics it had), `ui.shown`. Commands that were out fail locally
  as `disconnected`; the ui never re-sends them by itself.
- **Ui restarts**: core keeps all state. Things tied to the old connection end: discovery stops, the
  Wi-Fi ask is refused, holds are released. Prompts stay (2.9).
- The locker reconnects the same way; while core is down it shows the clock and the password field
  only (unlocking never depends on core).

### 2.9 Prompts: when core needs the user

Topic `prompts` (list). A row never contains a secret.

```
<- {"t":"list","topic":"prompts","seq":3,"ops":[{"op":"insert","at":0,"rows":[{"id":"p7",
    "kind":"auth","message":"Authentication is needed to run `/usr/bin/true' as the super user",
    "program":"/usr/bin/true","user":"u","as_other":null,"phase":"starting",
    "ask":null,"info":null,"error":null,"failed":0}]}]}
<- {"t":"list","topic":"prompts","seq":4,"ops":[{"op":"update","at":0,"id":"p7",
    "set":{"phase":"asking","ask":{"text":"Password","echo":false}}}]}
-> {"t":"cmd","id":"c9","do":"prompt.answer","args":{"id":"p7","text":"…"}}
<- {"t":"list", … "set":{"phase":"checking"} …}   <- {"t":"ok","id":"c9"}
<- {"t":"list", … "set":{"phase":"asking","error":"Incorrect password, try again","failed":1} …}
-> {"t":"cmd","id":"c10","do":"prompt.cancel","args":{"id":"p7"}}
```

Kinds: `auth` (polkit, the keyring and GnuPG, one sheet: `requester` names the process asking, 3.5, 3.5a, 3.5c), `wifi.passphrase` (`network`, `name`, `note`), `bt.confirm` (`device`,
`name`, `code`), `bt.pin`, `bt.passkey`, `bt.passkey_shown` (`code`, `entered`), `bt.pin_shown`
(`code`), `files.archive_password` (`archive`, `name`; owned by `files` while browsing or
unpacking, by `fileops` for an extract job, then with the job's `window`; `phase` asking/checking,
`error` and `failed` after a wrong password; `prompt.cancel` leaves the archive `encrypted`; an
extract from an archive unlocked while browsing doesn't ask again), `group.added` (a group the
account gained, 3.5b; answered `prompt.answer {id, choice}`, never by a timeout; set aside only once the root side couldn't take its answer). The `*_shown` kinds are
display-only; they end when BlueZ says so. The ui shakes on a rising `failed`.

`share` (the screen share picker, 3.5d).

`open.install` (`files`, `mime`, `noun`, `app`, `app_name`, `can_show`): no app opens a file whose
type has a suggested app (`handlers.open`, `spawn.open`; `noun` is how people say the type, "spreadsheets"; `app` a Store catalog id). Raised only while a ui is connected; owned by `handlers`,
which removes it on `prompt.cancel`; the ui installs through `store.plan` / `store.run` and then opens the files with `handlers.open {without_offer: true}`. It has no `prompt.answer`.

Polkit rows have one more phase, `touching`: the helper is in Mars's fingerprint step (the
administrator prompts switch, 3.1o4). `ask` is null and `touch {misses: i}` is set; each
PAM_ERROR_MSG in it (a no-match or one of pam_fprintd's retry hints, which can't be told apart)
raises it and sets `error` "Try again". `touch` is null in every other phase.
Leaving it for `asking`, `info` says why: "Fingerprint didn't match. Enter your password." (tries
ran out), "Enter your password to continue" (timed out), null (Use Password, or the step ended
at once). A match is SUCCESS: the row goes.

What happens when there is no ui, or it goes away:

| kind | no ui connected | ui connected, surface not shown | ui leaves mid-prompt |
|---|---|---|---|
| `wifi.passphrase` | iwd gets `Canceled "not now"` | same, unless `wifi` is in `ui.shown` | ask canceled, join fails (closing the panel cancels) |
| `bt.*` | `Canceled "the panel closed"`; only a pair or connect a command started is asked about | same unless `bluetooth` shown | prompt canceled, `CancelPairing` |
| `auth` | wait 10 s for a ui (it may be restarting), then reply `Cancelled` to polkitd **before PAM starts**, so faillock does not count it | the sheet is its own surface; it shows | if PAM has not asked yet: cancel (free). If it has: keep the conversation 30 s for a ui to come back (the prompt is in its snapshot); after that cancel, which counts as one failed login. Logged loudly |
| `auth` from `gnupg` | `pinentry.begin` is refused, so another pinentry asks | the sheet is its own surface; it shows | kept 30 s for a ui to come back, then the ask is canceled |
| `group.added` | stays; the root side keeps it, so it is asked again at the next login | the sheet is its own surface; it shows | stays; a new ui shows it from its snapshot |

The PAM conversation (polkit helper) starts only once a ui is connected. Requests queue in the list
in arrival order; the ui shows the first.

### 2.10 The front door (key bindings and scripts)

Core binds `$XDG_RUNTIME_DIR/mars-shell.sock` (datagram, words joined by NUL, max 4096 bytes), which `mars-shell-send`, the shims, Hyprland
bindings, setup.sh and mars-dictate send to.

| words | goes to | with no ui connected |
|---|---|---|
| `ping`, `--daemon`, empty | nothing | same |
| `toggle\|open\|close PANEL [ARGS]` | ui: event `ui.toggle\|ui.open\|ui.close {panel, args}` | core starts `mars-ui.service` and holds the message up to 5 s, then drops it (logged). |
| `send osd volume\|mic\|brightness\|kbd\|player\|show\|switch\|level …` | core `osd` | the action happens, no pop-up |
| `send notifications dismiss-latest\|dismiss-all\|dnd …\|clear` | core `notify` | acts |
| `send bar toggle\|show\|hide` | ui (`ui.send {panel:"bar", args}`) | dropped |
| `send bar recording` | core `record` | acts |
| `send bluetooth connect\|disconnect\|pair\|forget WHO` | core `bluetooth` | acts (no prompt surface: a code asked during pair or connect is refused) |
| `send dictate state\|level\|live\|learned\|done\|hide …` | core `dictate` | state kept; the pill shows if a ui connects while it is still live |
| `send setup step\|pause\|done\|problems EPOCH [TEXT]` | core `setup` | state kept; the ending becomes a notification if no ui showed it |
| `send sounds play EVENT` | core `sounds` | plays |
| `send power idle-sleep\|back` | core `power` (hypridle's sleep step and its resume) | acts |
| `lid` | core `arrangement` (`arrangement.front`; Hyprland's lid switch binds) | acts |
| `open setup` | core clears `setup.dismissed`, then ui | as `open` |
| `toggle\|open\|close settings` | core `settings` (starts, raises or closes the Settings process) | same |
| `toggle\|open\|close welcome` | core `welcome` (`welcome.toggle\|open\|close`, which sends the ui `ui.open\|ui.close {panel: "welcome"}`) | as `open` |
| `send polkit preview` | ui | dropped |
| `send tripwire preview` | ui | dropped |
| anything else | logged `unknown message` | |

Order: datagrams are handled in arrival order, so held keys stay in order. The CLIs that need an
answer (`mars-vpn status`, `mars-power mode`, `mars-media`, the timers' `ring`) use ctl over
`core.sock` instead (section 3, "Command lines").

### 2.11 Five flows

Volume key (core acts, ui shows):
```
Hyprland: mars-osd volume up -> datagram "send\0osd\0volume\0up"
<- {"t":"set","topic":"audio","seq":812,"data":{"sink":{"volume":0.5}}}
<- {"t":"ev","ev":"osd.show","data":{"kind":"level","icon":"audio-volume","control":"sink",
    "value":0.5,"before":0.45,"muted":false,"push":0,"number":true}}
```
Launcher typing:
```
-> {"t":"cmd","do":"launcher.query","args":{"gen":14,"text":"bri 40"}}
<- {"t":"set","topic":"launcher.results","seq":90,"data":{"gen":14,"pending":false,"rows":[
    {"id":"thing:display.brightness","title":"Brightness 62% → 40%","caption":"Display",
     "lead":{"glyph":"\udb80\udcde"}}]}}
-> {"t":"cmd","id":"c77","do":"launcher.activate","args":{"gen":14,"row":"thing:display.brightness"}}
<- {"t":"ok","id":"c77","data":{"close":true}}
```
A notification arrives (`notify-send` -> core's D-Bus server):
```
<- {"t":"list","topic":"notify.list","seq":40,"ops":[{"op":"insert","at":0,"rows":[{"id":"7",
    "app":"Firefox","group":"firefox","icons":["firefox"],"picture":"/run/user/1000/mars/notify/7-1.png",
    "summary":"…","body":"…","actions":[["reply","Reply"]],"default":true,"urgency":1,
    "code":null,"ts":1763100000000}]}]}
<- {"t":"list","topic":"notify.toasts","seq":9,"ops":[{"op":"insert","at":0,"rows":[{"id":"7"}]}]}
(6 s later, core: toast expires) <- remove from notify.toasts
-> {"t":"cmd","id":"c3","do":"notify.invoke","args":{"id":"7","key":"default","token":"<xdg-activation token>"}}
```
Wi-Fi join that needs a password: `wifi.join` -> iwd calls the agent -> core inserts a
`wifi.passphrase` prompt (only because `wifi` is in `ui.shown`) -> `prompt.answer` -> the join
command's `ok` or `err` comes when iwd's `Connect` returns.

Ui restart during a polkit prompt: the prompt row stays; the new ui subscribes to `prompts`, sees
`p7` in the snapshot with `phase: "asking"`, and shows the sheet again.

---------------------------------------------------------------------------------------------------

## 3. Module map

Notation: `s` string, `i` integer, `f` float, `b` bool, `ts` ms since epoch, `path` absolute path,
`T?` may be missing, `[T]` array, `a|b` one of. List rows always have `id: s`. "Shown" means the
surface is in `ui.shown`. A module that names no root need uses none beyond what the user already
has (`wheel` for iwd, BlueZ and the polkit rules; logind's session rights for brightness).

Strings: core makes every user-facing string that depends on system data (subtitles, error
lines, "Joining NAME…", ETA). Core never words an age: it publishes `ts` (ms since the epoch) and
the ui words it with `Format.ago`, which a minute tick keeps fresh. The same goes for byte sizes
and m:ss clocks that only the ui shows: core publishes the number, `Format.bytes` / `Format.clock`
word it. The ui also formats the bar's clock and the numbers it draws while the user drags.

Icons: core sends freedesktop icon names, or an ordered `icons: [s]` list of candidates, or an
absolute path. The ui picks the first its icon theme has.
Glyphs are sent as Nerd Font code points.

### 3.0 `core` (the host part)
- Owns: `core.sock`, the front door, the hub (topics, diffs, fan-out), roles, `ui.shown`,
  `ui.prefs`, prompts list, module supervisor, sd_notify (READY, and WATCHDOG=trigger when the
  loop hangs), the dev profile switch, `$XDG_RUNTIME_DIR/mars-core.pid`.
- Shared services used by modules (not topics): `apps` (desktop entries index, display names, icon
  candidates, `by_class`; inotify on the application dirs instead of `Gio.AppInfoMonitor`),
  `spawn` (launch in its own systemd scope with `LD_PRELOAD`/`PYTHONPATH` removed;
  terminals through `xdg-terminal-exec`; `XDG_ACTIVATION_TOKEN` when the ui gave one), `http` (ureq with
  User-Agent, timeout, 8 MB cap, replay dir for tests), `files` (atomic write via tmp+rename with a
  mode, `flock`), `bus` (session and system connections).
- State `core.info {proto: i, build: s, profile: "live"|"dev"|"test", started: ts}`.
  List `core.modules {id, status: "starting"|"running"|"restarting"|"crashed"|"off"|"observe",
  restarts: i, error: s?}`. List `prompts` (2.9). State `ui.prefs {key: value}`.
- Commands: `core.ping`, `ui.shown {surfaces}`, `ui.pref.set {key, value}`, `prompt.answer {id,
  text?, ok?}`, `prompt.cancel {id}`, `spawn.app {desktop_id, action?, parameter?, token?}`,
  `spawn.open {uri, token?}` (its default app), `spawn.cmd {argv: [s], terminal?: b, cwd?: path}`.
  The ui never forks.
  **As built (core small items):** the spawn commands are a module `spawn` of their own (so `--allow
  spawn` lifts observe mode for them alone; in observe mode every one answers `denied` before its
  arguments are looked at). `spawn.cmd {argv, app?: b, slice?: s, terminal?: b, cwd?: path, token?: s}`: `app`
  runs ARGV in a new scope `app-DESKTOP-PROGRAM-HEX8.scope` (`slice` puts it in that slice, a name ending `.slice`, instead of app-graphical), else as it is;
  `terminal` runs `xdg-terminal-exec` (the terminal `handlers.defaults` names) `-e ARGV` as an app in a scope named after that terminal's entry, and with an empty argv and no folder starts the terminal's entry as `spawn.app`. `folder` (only with `terminal`, absolute) puts
  `--dir=FOLDER` after its name (the launcher's project in a terminal:
  `{argv: [], terminal: true, folder: PATH}`, which runs `$SHELL`, else the passwd login shell,
  else `/bin/sh`; Files' Open in Terminal sends the same). `folder` is a path in the one encoding
  above and also the started process's own folder, so a name `--dir=` can't carry (a newline, a
  final `=`, bytes that aren't UTF-8) goes by that alone. A folder that is gone answers
  `not_found`, one the user can't open `failed`, each with a sentence to show. `spawn.open {uri, token?}`
  opens URI in its default app, found as `handlers` finds it (3.1o): an absolute path
  or a local `file://` URI by the file's type (`inode/directory` for a folder), any other
  `SCHEME:` URI by `x-scheme-handler/SCHEME` (scheme lowercased). That app starts exactly as
  `spawn.app {desktop_id, files: [PATH or URI]}` would (scope named after the entry, launch
  placeholder). A path that doesn't exist is `not_found`. With no default app (or a relative path,
  or text that is no URI) `xdg-open URI` runs as an app, as before, found on PATH past
  `$MARS_PREFIX/lib/mars/shims` (no xdg-open there is `failed`), because the shim there asks this
  command. A file no app opens whose type has a suggested app (handlers/CONTEXT.md) raises the
  `open.install` prompt (2.9) instead of showing its folder, while a ui is connected; `without_offer: true`
  skips that and shows the folder as before. The `xdg-open` shim
  (`$MARS_PREFIX/lib/mars/shims`, first on every app's PATH) sends `spawn.open` for one link or path
  (relative paths made absolute, `XDG_ACTIVATION_TOKEN` as `token`) and runs the xdg-open past
  its own folder when the core is down, answers `not_found`, or the arguments aren't one link or
  path; a core refusal other than `not_found` is exit 4 with the reason, as xdg-open's "action
  failed".
  `spawn.app {desktop_id, action?, files?, token?, from?, place?}` runs the entry's (or the action's) Exec line
  with its field codes expanded (one start per file for `%f`/`%u`), inside `xdg-terminal-exec -e` for a
  Terminal=true entry, in its `Path`, in a scope `app-DESKTOP-ID-HEX8.scope` described as
  "Name - GenericName" with `SourcePath` the entry file, as `uwsm-app -- ID[:ACTION] FILE...` did.
  `not_found` for no such entry or action; `failed` for an Exec line that can't take the files.
  `from` ([x, y, w, h] in global logical px, `bad_request` otherwise) is the icon the launch
  came from (the dock's): its launch card grows out of it (`reserve`'s `from`). `place` (mars-float's
  `aimed()` as it is, for `reserve`'s `place`) is where on the screen the app is to open.
  Every scope is in `app-graphical.slice`, made over D-Bus (StartTransientUnit) while the program
  is held before exec, so it never runs outside it; a refused scope is `failed` and nothing runs.
  Every start: setsid, stdio on /dev/null, cwd `cwd` or $HOME, no `LD_PRELOAD`/`PYTHONPATH`, no
  inherited `XDG_ACTIVATION_TOKEN`/`DESKTOP_STARTUP_ID` (the ui's `token` becomes
  `XDG_ACTIVATION_TOKEN`), a dev/test core's scratch XDG_STATE_HOME/XDG_CACHE_HOME given back as the
  user's; no parent-death signal; reaped by core. Reply `{}` once exec'd; a program that isn't there
  is `failed` "NAME: No such file or directory". `mars-app` (mars/bin) is the same launch from a
  key binding or a script.
  An entry with `DBusActivatable=true` whose bus name has a session service file or an owner
  is called on the session bus instead, as the Desktop Entry spec says:
  `org.freedesktop.Application` `ActivateAction` (action), `Open` (files, as URIs) or `Activate`,
  with the `token` in `platform_data` (`activation-token`, `desktop-startup-id`). `parameter` (a
  string, only with `action`, else `bad_request`) is the action's one parameter on the bus; an
  Exec line has no place for it, so a start that runs the Exec line drops it. Reply `{}` once
  the app answered; `failed` for an error or no answer within 15 s; a name nobody can take runs
  the Exec line as above. An action with files runs the Exec line.
  `spawn.adopt {pid, desktop_file: absolute path}` moves a running process that is
  about to exec an app into a new scope named after the installed entry whose file is
  `desktop_file` (the same unit, slice, description and `SourcePath` `spawn.app` gives it) and
  starts a launch for it (3.1t), as if core had started it. Core never runs, signals or reaps
  that process. `not_found` when no installed entry has that file; `failed` when the process is
  gone or the scope is refused. Reply `{}` once the scope's job is done. `mars-gio-launch`
  (src/mars-gio-launch, `GIO_LAUNCH_DESKTOP` for the session) sends it for every app GLib starts,
  with its own pid, then execs GLib's own helper.
- Events (`ui` channel, active ui only): `ui.toggle|ui.open|ui.close {panel, args: [s]}`,
  `ui.send {panel, args}`.

### 3.1 `theme`
- Owns: inotify watch on `~/.config/mars/theme/colors.css` (written by `mars-theme`).
- State `theme {mtime: ts, dark: b, colors: {name: "#rrggbb"}}` (`@define-color` lines parsed;
  `dark` from the luminance of `bg`).
- No commands.
- **As built (Settings):** `theme` also has `scheme`, `accent` (from
  `~/.config/mars/settings.toml`, or the trial) and `palette` (the 17 role colours in effect,
  the chosen accent in the accent's place). While a choice is tried (`trying`), `saved` is
  `{dark, colors, scheme, accent, palette}` for the saved choice, worked out from the scheme
  files as mars-theme would render them, so the Settings preview can draw the saved look beside
  the tried one; null otherwise. State `theme.schemes {schemes: [{id, name, colors, palette,
  wallpapers}], recolour}` from the repo's `theme/schemes/*.toml` and `base.toml`. Command
  `theme.set {scheme?, accent?}` (acting; writes settings.toml and publishes the new colours
  at once; mars-theme runs behind it, coalesced), `theme.try`, `settings.save`, `settings.revert` (a tried choice lives in `<core dir>/trial-settings.toml` until `settings.save`). Schemes carry `tags`, `syntax`, `ansi`.

### 3.1a2 `depth`
- State `depth {model}`: `off` (Depth effects switched off), `downloading`, `offline` (curl
  couldn't reach the host: Activity's row `detail` says "Connection needed"), `failed` (any other failure), `ready`, or
  `missing` (a dev core, which never downloads). `offline` and a failed transfer are tried
  again when the network comes online or after 1 min, doubling to 1 h; a wrong sha256 only
  when the feature is switched on again or core restarts. Command `depth.switched {}`, sent by
  `activity` when the feature really changes. Module notes: `daemon/src/modules/depth/CONTEXT.md`.

### 3.1b `portal`
- Serves `org.freedesktop.impl.portal.Settings` for xdg-desktop-portal: `org.freedesktop.appearance reduced-motion`, 1 while Reduce motion
  (3.1i1) is on, else 0, pulsed to the other and back after each theme
  apply so GTK 4 apps re-read their colours. State `portal {name, owned}`. Commands
  `portal.pulse {}` (the theme module sends it) and `portal.reduce_motion {}` (the accessibility module, after a
  change: reads the choice again and says so once), also FileChooser (3.1l). modules/CONTEXT.md has why.

### 3.1a `wallpaper` and `settings` (Settings app)
- State `wallpaper {origin, name, recolour, follow, darken, blur, strength, default_strength, busy, bytes, depth,
  favourites, yours, recolours: {made_for_scheme, other}, shipped, saved}`. `shipped` is the picture the scheme in
  effect ships, `{scheme, origin, made_for: [scheme], shown}` (`shown`: it is what is in effect, none
  picked), or null when that scheme ships none; `saved` has none. `strength` is the shown picture's; `default_strength` is what a pick that sends none is placed at. `saved` is the same shape (without `saved`, `busy`
  false) for the saved choice while one is tried, else null. `recolours` says whether a picture picked now is
  recoloured: one made for the scheme in effect (inside one of its collections), or any other. `recolour` says whether the picture shown is a recolour (what is on screen, not the rule:
  the next apply brings it in line with the rule where the rule can be asked). `depth` is
  `{file, verdict}` for the wallpaper in effect: `verdict` is `ready` (effects may use `file`,
  the depth map: 8-bit grey PNG, near is bright, covering the whole original), `flat` (`file`
  is there, but no effect uses it), `working` (the model is still coming, or the map is being
  worked out or waits for a set to finish) or `failed` (the model or the run failed; retried
  when `depth.model` changes or core restarts); the last two have no `file` (null, so absent)
  and are given only on a core that acts. `depth` is null (absent)
  while Depth effects are off (`depth {model: "off"}`, 3.1a2), for a wallpaper not set through
  core and on a dev core, whenever
  no map is on disk. A theme's shipped picture is `ready` with the map shipped beside it.
  Commands `wallpaper.catalog
  {repo}` (`owner/repo` or `owner/repo/folder`) → `{pictures: [{name, url, bytes, origin,
  made_for: [scheme id]}]}` (GitHub, one listing per repo cached an hour), `wallpaper.set
  {url|path, strength?}` (core decides the recolour, as `recolours` says; without `strength` the picture is placed at `default_strength`)
  or `{shipped: true}` (alone: back to no picture picked, the scheme in effect's own; `not_found` when it ships none), `wallpaper.follow {on}`, `wallpaper.choose {}` → `{path}` (portal),
  `wallpaper.thumb {url}|{scheme}` → `{path}` (a small JPEG, kept in core's cache; `scheme` names that scheme's shipped picture, shrunk from disk), `wallpaper.strength {value}`, `wallpaper.favourite {scheme, url, on}` (references only), `wallpaper.save {url}` → `{path}` (a copy in Downloads/wallpapers),
  `wallpaper.effects {darken?, blur?}` (each a strength from 0, off, to 100; always saved, even during a trial: effects are not part of a theme; the UI draws both), `wallpaper.yours_remove {path}`
  (`yours` is `[{path, name, strength}]`, newest first, `strength` the picture's own, `default_strength` until one
  is sent with it; a kept picture shown has `origin` `file:` + its `path`).
  Recolouring runs in the child `mars-recolour`. Exact shapes: modules/theme/CONTEXT.md, "Wire shapes".
- `settings.open|close|toggle {}` and the front door's `open|close|toggle settings`: core starts
  `mars-ui --app settings` (it says hello as `ctl`) or sends it `settings.raise` /
  `settings.close` on the `settings.events` channel. `settings.open {page?, row?, app?}` names a page key
  (`"activity"`, `"game"`, ...) and a row's title as shown: core sets the state topic
  `settings.page {page, row?, app?, opens}` (`opens` counts them from 1,
  again from 1 after a core restart: the window tells a restart by `Core.session`) before
  it starts or raises the window, and the window shows that page (an unknown key changes
  nothing; no `page` leaves the window where it was or on its first page), scrolls the row
  into view and flashes it once (a title not on the page only opens the page). `app`, a desktop id, is for the `apps` page:
  that app's own page opens, and `row` is one of its rows.
- `settings.search {query}` → `{results: [{page, page_name, title, score}]}`, reading, best
  first, at most 30: the rows and pages of `ui/qml/settings/index.json` matched by the
  launcher's text matching (typos forgiven in titles). A page's own result has `title` equal
  to `page_name`. The launcher offers the same rows (modules/settings/CONTEXT.md).
- State `settings.window {open: b, generation: n, pid: i?}`: whether a Settings window runs (core's
  child, or one found by `settings.pid`). `generation` grows by one each time `open` changes
  (also when a window ended while the settings module restarted), never when one started before
  this core is found, so two changes read together still differ. Modules that hold something for the window (a tried theme, an arrangement
  trial, a pairing) undo it when `generation` changes, or when `open` reads false at their start.
- `settings.commands {}` → `{groups: [{name, commands: [{name, summary, search, runs, usages: [{usage,
  pieces: [{text, blank: b}], description}], sample: {command, prints: [[{text, tint: "plain"|"blue"|
  "green"|"dim"}]], ends_in}}]}], keys: [{caps: [s], does}], zsh: b}`, reading: the terminal commands
  for the Learn > Commands page, read each time from the scripts in `$MARS_PREFIX/lib/mars/bin` and
  the alias files in `$MARS_PREFIX/share/mars/zsh` (modules/settings/CONTEXT.md). `zsh`: the
  person's shell is a zsh that loads our setup, so a command can be typed for them.
- `settings.type_command {command, usage: i, token?: s}` *acts* → `{}`: opens a terminal with that usage (its
  position in `usages`) typed up to its first blank, not run. `bad_request` for a command or a usage
  that isn't listed, `unavailable` when `zsh` is false.

### 3.1c `sounds`
- State `sounds.catalog {events: [{id, label, kind: "alert"|"typing", group: "notifications"|"system",
  follows_theme: b}],
  themes: [{id, name, sounds: [s]}]}` (the events in core's order; the themes from the repo's
  `theme/sounds/*.toml`, the Mars theme `mars-belen` first, then by name). An event with `follows_theme` false
  plays nothing unless picked. State `sounds {theme, volumes:
  {notifications: f, system: f}, picks: {event: id|"none"}, effective: {event: id|"none"}, defaults: {event: id|"none"},
  busy: [event], bytes: i}`. `effective` and `defaults` can name a theme `sounds.catalog` no longer
  lists: its sounds stay in use until another is chosen.
- Commands `sounds.theme {id}`, `sounds.pick {event, id: s|"none"|null}` (both acting; they
  answer once the files are in place), `sounds.volume {group: "notifications"|"system", level: 0..1}`
  (acting; latest wins per group),
  `sounds.preview {event, id: s|"none"|null}` (plays; null is the effective choice),
  `sounds.play {event}` or `{file: path}` (other modules' `hub.tell`; no answer needed),
  `sounds.ring {event}` (that sound over and over, one copy at a time, until
  `sounds.ring {event, stop: true}`; each event rings on its own).
- Tells `clicks.set {key: Cuts|null, click: Cuts|null, volume}`, Cuts = `{press: [path], release:
  [path], space|enter|backspace|right: path}` (clicks/CONTEXT.md). Applied files in
  `~/.local/share/sounds/mars/` (a freedesktop sound theme for GTK). sounds/CONTEXT.md has the rest.

### 3.1d `apps`
- Other programs' options that mars-theme renders, kept in settings.toml. Every
  app's colours: table `[apps]`, key `follow_theme` (the Theme apps switch; browsers and terminals
  don't go by it). The browser (the Firefox family): table `[browser]`, keys `follow_theme`, `translucent` and `sites`, and table
  `[browser.site]`, one key per site id, and `[browser.feature]`, one per feature id;
  all true when absent (`automatic_picture_in_picture` does nothing while `picture_in_picture` is off).
  There too `scroll_to_top`: `"bottom_center"`, `"top_center"`, `false` for
  none, or absent for the bottom right.
- App icons in the shell: `[apps] icon_color`, `"tinted"` or absent (the Icon colour setting;
  only the ui reads it, mars-theme doesn't).
- State `apps {theme_apps: b, icon_color: "original"|"tinted", tinted_icons: s, browser: {installed: b, zen_installed: b, follow_theme: b, translucent: b, sites: {on: b, list:
  [{id, name, on: b}]}, features: {able: b, list: [{id, on: b}], scroll_to_top: "bottom_right"|"bottom_center"|"top_center"|"none"}}}`. `features`: what Mars adds to Zen
  (`share/mars/browser/features.sys.mjs`), `able` when Zen is installed; the ui words them. `installed`: one of `zen-browser`, `firefox`, `librewolf`, `floorp` or `waterfox` is on PATH,
  `zen_installed`: `zen-browser` is (both looked up each time the state is published). `translucent` and `sites.on` are what mars-theme makes of them: false while
  `follow_theme` is off, whatever the file says, and `translucent` also while Reduce transparency
  (3.1i1) is on: `translucent: true` then turns that off. `list` is the repo's `theme/browser-sites/*.css`
  (found as the schemes are, theme/CONTEXT.md), sorted by name: `name` is the file's stem,
  `id` its lowercase, `on` that site's own key (kept while `sites` is off). The folder is
  watched, so a site file added or removed shows at once.
- `tinted_icons`: the file of one-color app icons Tinted draws, empty while `icon_color` is
  `original` or none is downloaded. It is mars-tinted-icons' `icons.json`
  (`{version: 1, icons: [{ids: [s], paths: [{d: s, evenodd: b}]}]}`, on a 24 x 24 grid), kept in
  `$XDG_CACHE_HOME/mars/tinted-icons/`; new contents come under a new name. Fetched when Tinted
  is on and the kept one was last checked a week ago or more, and 15 minutes after a fetch fails. The set
  is always fetched whole, so nobody is told which apps are installed. A set with anything but plain paths is
  refused.
- Command `apps.theme_apps {on: b}` → `{}`: writes `[apps] follow_theme` and applies the theme as
  `apps.browser` does. Acting.
- Command `apps.icon_color {color: "original"|"tinted"}` → `{}` once settings.toml has it
  (`original` takes the key out) and the state shows it; anything else is `bad_request`. Acting.
  No theme apply.
- Command `apps.scroll_to_top {place}` → `{}`: where Zen's button to the top is, a name of
  `features.scroll_to_top`; anything else is `bad_request`. Acting; applies the theme as `apps.browser` does.
- Command `apps.browser {follow_theme?: b, translucent?: b, sites?: b, site?: {id, on: b}, feature?: {id, on: b}}` → `{}`
  once settings.toml (and a tried choice's file, while one is on) has them and the state shows
  them. At least one key; anything else is `bad_request`; a `site.id` or `feature.id` not in its `list` is
  `not_found` and nothing is written. Acting. A theme apply (coalesced, theme/CONTEXT.md) runs
  behind it: a running Zen takes the colours and the sites' styles at once; its window turns
  see-through or solid only at its next start.
- Topic `apps.installed` (list, Settings > Apps): every installed app by name, whatever installed
  it; Steam's games are left out. `{id, name, icon: s?, came: "asked"|"with_others"|"hidden",
  mars: b, package: s?, version: s?, bytes: n?, shares: [s], removable: b,
  terminal: b, themed_browser: s?, from: "package"|"flatpak"|"web"|"hand"}`. Read only while someone follows it, and
  again once an install, a removal or a launcher file has come or gone (not while pacman runs: only
  the first answer after someone starts following doesn't wait for it).
  - `came`: `hidden` is a launcher menus don't show (`NoDisplay`). `with_others` is an app nobody
    asked for (apps/CONTEXT.md has the rule); everything else is `asked`.
  - `mars`: part of Mars, so it has no Remove. `removable`: a package that isn't; something else can
    still need it, which the Store's plan says.
  - `package`, `version` (as people read it) and `bytes` (what pacman says the whole package
    takes) are left out without a package, the last two also for Mars's own apps, which share theirs
    with the rest of Mars. `shares`: names of the other apps in the same package, so `bytes`
    counts for all of them.
  - `from: "web"`: a website that is an app of its own in Zen. `removable` is false, as no package goes:
    `apps.remove_web_app {id}` → `{}` takes its launcher (anything else is `not_found`). Acting.
  - `themed_browser`: `apps.browser` changes this app; the program that says which browser it is
    (`zen-browser`, `firefox`). `terminal`: it runs in the terminal, so its window is the terminal's.

### 3.1e `gamemode`
- While a game Steam started is the focused window, the shell does a few things, each a switch
  kept in settings.toml's `[game_mode]` (keys as in `choices` below; absent means the default).
  A window is a game's when its class starts with `steam_app_` (Proton) or its process descends
  from a Steam launch, or was started by Heroic or Lutris (gamemode/CONTEXT.md).
- State `gamemode {on: b, game: s?, holds_notifications: b, mutes_clicks: b, performance: b,
  choices: {hold_notifications: b, mute_clicks: b, keep_awake: b, performance_on_battery: b},
  playing: {id: s, name: s, since: i?, pid: i}?, upscaler_installed: b, overlay_installed: b,
  steam_installed: b}`.
  `game` is the window's title while `on`. Each of `holds_notifications`, `mutes_clicks` and
  `performance` is `on` and its switch (`performance` is `performance_on_battery`'s).
  `playing` is the game Steam has open, focused or not: its app id, Steam's name for it, when it
  started (epoch seconds) and the pid of its launch, the process every other of the game's
  descends from. It is null again when that process ends (nothing is polled). A game that never
  had the focus and wasn't open when core started or `gamemode.games` was first followed is not
  noticed until its window gets the focus.
  `upscaler_installed`: GE-Proton's package is installed (`/usr/share/steam/compatibilitytools.d/
  proton-ge-custom`); `overlay_installed`: `mangohud` is on PATH; `steam_installed`: the
  `steam` package is installed. All three are read at start, on a focus change and when a pacman
  transaction ends. Defaults: the first three switches on, the fourth off.
- State `gamemode.games` (made only while followed, `{}` otherwise; Settings > Games):
  `{every: Picture, frame_limits: [i], chips: [{key: "dedicated"|"built_in", name}], latest_dlss: b,
  overlay_app: s, steam_ready: b, tools: [{key, name, upscales: b}], default_tool: s?, games: [Game], changing:
  {set_up: b, run_with: {game: s?}?}?, playing: Playing?}`.
  - `Picture {upscale: "off"|"quality"|"balanced"|"performance", latest_dlss: b, frame_limit: i (0
    none), overlay: "off"|"frame_rate"|"all_stats", graphics_chip: "dedicated"|"built_in"}`.
  - `Game {id, name, last_played: f?, cover: s? (a file), linux_build: b, set_up: b, pinned: s?,
    own: Picture's changed keys?}`, last played first. `set_up`: `mars-game` is in its launch
    options in every account. `pinned`: the tool Steam runs only this game with.
  - `frame_limits`: a quarter, half and all of the fastest screen's refresh rate, 30 and up. `chips`:
    empty unless there are two. `latest_dlss`: the graphics can use it. `overlay_app`: the Store id
    that installs MangoHud, with its 32-bit half where that repository is on and the Store has its
    list of apps. `steam_ready`: Steam has written the file that says what runs each game, which it
    does at its first start.
  - `tools`: the Windows compatibility tools installed, by key (`ge_proton` is GE-Proton's package,
    whatever Steam calls it). `default_tool`: what games without a choice run with, null for
    Steam's own.
  - `Playing` is `playing` with `restarting: b` and, unless that is true, `window: b` (it has one to
    go back to: known once it had the focus)`, live: b` (it takes a frame limit and overlay at
    once)`, waits: [s]` (Picture's keys that differ from what it started with and need a restart;
    none while that isn't known).
- With Steam installed and GE-Proton not, one notification (app `Play`, action "Open Play
  settings") offers it, once per account (`$XDG_STATE_HOME/mars/ge-proton-offered`), never
  while a Store job runs. Its answer `gamemode.ge_offer_answered {}` → `{}` opens Settings on
  the `game` page.
- Command `gamemode.set {hold_notifications?, mute_clicks?, keep_awake?, performance_on_battery?: b}
  and/or Picture's keys` → `{}` once settings.toml has them and the state shows them. With `game: ID`
  only Picture's keys, kept for that game alone; a game keeps what it changed and follows every
  game for the rest. At least one key; anything else is `bad_request`. An open game that is `live`
  gets it at once. Acting.
- `gamemode.reset {game}` → `{}`: the game follows every game again. Acting.
- `gamemode.change_steam {set_up?: b, run_with?: {game?, tool?}, then?: gamemode.set's args}` →
  `{}`, acting, timeout 150 s: what needs Steam closed. `set_up` puts `mars-game` before every
  game's launch options that lack it (others are kept); `run_with` sets the tool of one game, or of
  every game without a `game`, and without a `tool` takes the choice away; `then` is saved once Steam's
  files are written. `playing` "Close the game first" while a Steam game runs; `unavailable`
  without Steam; `busy` while a change or a restart runs; `not_found` for a tool that isn't
  installed. A running Steam is closed (`steam -shutdown`, waited for up to 2 min, else `steam_busy`
  and nothing changed) and started again afterwards (`steam -silent` in an app scope of its own).
  Each file is backed up once beside it (`*.vdf.mars-backup`) and replaced whole. One that can't be
  read (`failed`), or files that say it already (`{}`), end it with Steam left as it is.
- `gamemode.restart_game {pid: playing.pid}` → `{}`, acting, timeout 60 s: ends that open game and has
  Steam start it again; `playing.restarting` meanwhile. `not_found` when it isn't the open game any
  more. A game that hasn't come back 30 s later is still `{}`: Steam may be asking something first.
  `gamemode.back_to_game {}` → `{}`: focuses its window
  (`not_found` without one). gamemode/CONTEXT.md has the why of all of these.
- Followers: no module is told anything and nothing is restored afterwards. `notify`, `clicks`
  and `power` follow this state and each reads its own flag; no `gamemode` state means every
  flag is false. `keep_awake` is this module's own: a logind idle inhibitor (`idle`, `block`)
  held while `on`, in a core that may act.
  - `notify`, while `holds_notifications`: one of its quiet times (3.4). `notify {dnd, dnd_from}`
    doesn't change, toasts already up stay, and nothing is replayed when the flag drops.
  - `clicks`, while `mutes_clicks`: as while `session.locked`, the sound thread is stopped and
    the device freed; the chosen sounds are kept.
  - `power`, while `performance` and on battery: the power mode is `performance`, as the
    daemon's own change (not saved as power.json's `profile`, no OSD). When the flag drops the
    mode is what the power source asks for. A mode picked by hand on battery during the game
    (`power.mode`, Fn+F11, the saver's) is kept and remembered as usual, and isn't forced over
    again until the flag has dropped and risen. On the charger the flag changes nothing.
- Picture's keys are read by the `mars-game` script, which a game's Steam launch options run
  (`mars-game %command%`).

### 3.1f `fonts`
- Two choices that reach every app: the text font and the coding font (`kind` `"text"` or
  `"code"`). The catalog is the repo's `theme/fonts.toml` (found as the schemes are,
  theme/CONTEXT.md; watched, so an edit shows at once; an edit that doesn't parse keeps the
  catalog as it was). Fonts come from one pinned commit of `google/fonts` on
  raw.githubusercontent.com; the first font of each kind is the default and is installed by
  packages.txt, so it has no files.
- State `fonts.catalog {text: [{id, family, preview: url|null, easy_to_read: b}], code: [...]}`, in the file's
  order, the default first. `easy_to_read` is the file's own, for letters made hard to mix up. `preview` is the raw URL of the font's upright face (its first
  file); null for a font with no files.
- State `fonts {text: {id, family, file: path?}, code: {...}, busy: "text"|"code"?, yours:
  {text: [{id, family, file}], code: [...]}, size: {factor, shown, steps: [{factor, name}]}}`.
  `yours` is the font files added under each kind, newest first: kept in
  `~/.local/share/mars/fonts/<kind>/SHA1.EXT` (fontconfig doesn't read it), id `file:SHA1`. `file` is
  the applied upright face in `~/.local/share/fonts/mars/<kind>/`; missing for a font installed
  system-wide (the default) or when the file isn't on disk. id `"file"` is a font picked from
  disk before files were kept (adopted into `yours` at the next acting start). `busy` is the kind being installed, missing when idle. Nothing chosen (no table in
  settings.toml) shows the catalog's default. `size` is Text size: `factor` the saved one,
  `shown` what the shell draws now (a preview, else `factor`), `steps` the five stops in order
  (0.9 Smaller, 1 Default, 1.15 Large, 1.3 Larger, 1.5 Largest).
- settings.toml: `[fonts.text]` and `[fonts.code]`, keys `id` and `family` (both, else the
  default), and `[fonts] size` (a factor; absent, or not one of the stops, is 1). Core writes
  them (and a tried choice's file too, while one is on); mars-theme reads `family` and `size`
  and renders every app's font configuration.
- Command `fonts.set {kind, id}` → `{}`, acting, timeout 5 min. Every file of the font is
  fetched into a hidden `.NAME.incoming` beside its place and checked (an sfnt header and a
  family from `fc-scan`), then settings.toml is written, then the files are moved in (one
  already there with the same content stays; the default: no files, and its table's keys
  removed). The replaced font's files stay until the next login, for the programs that still use
  them; other files of the new font's family are deleted. Then `fc-cache --force` runs on `~/.local/share/fonts/mars`, then a theme apply runs
  (theme/CONTEXT.md); the state changes, then the answer comes. A failed fetch or check, or a
  settings.toml that can't be written, changes nothing. Changes run one at a time, in order.
  An id from `yours` installs that kept file as `fonts.choose` does.
  Errors: `bad_request` `kind: "text" or "code"`, `id: a font id from fonts.catalog or from
  yours in fonts`;
  `not_found` `no KIND font ID`; `unreachable` when the font's server didn't answer; `failed` `Couldn't download FAMILY`,
  `FAMILY: FILE isn't a font file`, a settings.toml error, or an fc-cache or theme apply
  failure (after one of those last two the font is in place and the state shows it).
- Command `fonts.choose {kind, path?}` → `{family}` or `{cancelled: true}`, acting, no timeout
  (the portal file chooser, `.ttf`/`.otf`, as `wallpaper.choose`; `path`, a dropped file, skips
  it). The file is kept in `yours` (checked as above; a file already kept is only moved first),
  then installed as `fonts.set` does with id `file:SHA1` and `fc-scan`'s family. Error: `failed`
  `NAME isn't a font file`.
- Command `fonts.yours_remove {kind, id}` → `{}`, acting. Deletes the kept file; when it is the
  font in use, the kind goes back to the default as `fonts.set` of the default does, and the
  answer comes after. Error: `not_found` `no KIND font ID of yours`.
- Command `fonts.size {factor}` → `{}`, acting. Writes `[fonts] size` (removes it at 1), drops
  any preview, publishes, answers, then asks a theme apply. Not queued behind font installs.
  Error: `bad_request` `factor: one of 0.9, 1, 1.15, 1.3, 1.5`.
- Command `fonts.size.preview {factor}` → `{}`. Changes only `size.shown`: no file, no apply.
  Not acting. The preview ends at the next `fonts.size` or when the Settings window's
  generation changes (closed or crashed mid-drag). Error: as `fonts.size`.
- A dev core answers `denied` to `fonts.set`, `fonts.choose`, `fonts.yours_remove` and
  `fonts.size`. fonts/CONTEXT.md
  has the why.

### 3.1g `camera`
- The Settings > Camera page's choices and the cameras' live facts. The cameras belong to the
  system service `mars-camera.service` (`src/mars-camera`), reached on `/run/mars-camera/control`
  (`watch`, reconnected when the socket comes back and, after a loss or refusal, every 1 s
  doubling to 5 s; a missing socket is waited for, not polled); core neither starts nor stops it
  (camera/CONTEXT.md).
- settings.toml `[camera]`: own presets `[camera.presets."NAME"]` (the
  values and `fps`), `order` (preset names as arranged; names missing from it follow, built-ins
  first in their own order, then own ones by name); per camera `[camera.cameras."KEY"]`:
  `preset` (a name; absent = `Natural`; "" once its preset was forgotten), `fps`, `mirror`,
  `effects` and `framing` (Auto framing; absent: the service's default, effects on for all
  but USB, framing for the builtin camera alone), `[...values]` (integers). Values missing read as neutral, out of range as clamped.
  The old flat `preset`, `fps`, `mirror`, `effects`, `[camera.values]` move, once, to the builtin
  camera (else the selected one, else the first; unless it has a table) in one write that removes
  them. An old `selected` goes to the service as `select` once its camera is in a snapshot, and
  is removed only when the service answered `ok` (or already had it selected).
- Each camera's choices go to the service as `set KEY name=value…` (every value, `fps`,
  `mirror`, and `effects` and `framing` when chosen): for every camera with a table, whenever it shows in a
  snapshot it wasn't in, on every (re)connection, and after each command that changes them; a
  refused or failed one is sent again with the next snapshot (never by a dev core).
- State `camera {service: b, off: b, cameras: [{key, kind: "builtin"|"usb"|"link", name, device, live: b,
  readers: i, effects: b, engine: "intel"|"libcamera"|"v4l2"|"remote"|"failed"|null,
  framing: "on"|"off"|"unavailable", apps: [s]}],
  selected: s|null, on: b, source: s|null, recording: b, preset: s|null, edited: b, values:
  {shadows, warmth, saturation, contrast, brightness, skin, sharpness: i}, undoable: b,
  flags: {mirror: b, effects: b, framing: b, low_light: b}, presets: [{name, own: b, values: {...}}],
  ranges: {KEY: {min, max, neutral, step}}}`.
  - `service`: core has the service's snapshot (false before the first, while it is unreachable
    or refusing this session).
  - `off`, and each camera but `apps`, from the service's latest snapshot; no service: no
    cameras, `off` false. `engine` "failed": the camera's stream ended with an error and the
    service is trying it again; null: no stream. `off`: the camera key (or `camera.switch`) has
    every camera off. Camera `name`s are unique. `framing`: whether Auto framing runs, "off"
    while it or the camera's effects are off, "unavailable" while it is chosen but its face
    finder (the model in `/usr/lib/mars-camera` or onnxruntime) isn't there, so the picture
    stays whole.
  - `selected`: the camera Settings edits and the Inbox captures from, the service's (its
    snapshot's `selected`; its default the builtin one, else the first); null with no camera.
  - `apps`: the apps reading that camera, by name (an unnamed one is left out).
  - `on`: the selected camera is `live` and not `off`; `source` its `engine` while on (never
    "failed"), else null.
  - `preset`, `edited`, `values`, `flags` are the selected camera's. `flags`: the
    choices of `mirror` and `low_light` (never chosen: off), `effects` and `framing` (never chosen: the service's
    default for the camera's kind: effects on for all but usb, framing for builtin alone); `{}` with no camera. They are
    choices: the camera's own `effects` and `framing` say what runs. `preset`: the
    chosen one while it exists, `edited` when the values differ from it; else the first
    preset with exactly these values (`edited` false); else null
    (`edited` true).
  - `presets`: built-ins, then own ones in the order they were made, shared by every camera.
  - `undoable`: `camera.undo` has something to bring back.
  - `ranges`: shadows / warmth / sharpness -100..100, saturation 0..200 (neutral
    100), contrast 50..150 (100), brightness -50..50, skin 0..100; neutral 0 unless
    given; step 1.
  - `apps` per camera, only while someone follows `camera` (else empty): programs other than
    mars-camera's and core's own captures with the camera's `device` open (a
    `/proc/PID/fd` link to it), named by a Hyprland window of the process or an ancestor (its
    desktop entry's name, else its class), else `comm`; deduplicated.
- `notice blocked KEY` from the service (an app opened a camera while `off`) posts a
  notification, "Camera is off" / "Press the camera key to turn it on." ("An app opened NAME.
  …" with several cameras), once per notice, by an acting core only.
- Commands, each acting (a dev core answers `denied`). The choice commands answer `{}` once
  settings.toml is written and the state shows it; the choice goes to the service after the
  reply (a service that isn't there gets it when it comes; its refusal is logged and tried again
  with the next snapshot):
  - `camera.set {values?: {KEY: n}, mirror?: b, effects?: b, framing?: b, low_light?: b}`: the
    selected camera's; numbers rounded and clamped to `ranges`; none of the keys, an unknown key,
    a non-number or a non-boolean switch
    is `bad_request`; no camera is `unavailable` "there's no camera". The switches are no
    preset's: presets neither set nor compare them. The chosen preset stays (so `edited` turns true). Fire-and-forget
    calls are latest-wins per set of keys.
  - `camera.preset {name}`: the selected camera's values become the preset's, and it is its
    chosen one; `not_found`.
  - `camera.save {name}` (trimmed): a new own preset from the selected camera's values, which
    becomes its chosen one. A name that is taken, by a built-in or an own one (any case), is
    `exists`; empty is `bad_request`.
  - `camera.update {name}`: an own preset takes the selected camera's values and is its chosen
    one; other cameras keep theirs. Not an own one: `not_found`.
  - `camera.rename {name, to}`: own only, else `not_found`; `to` as for `save`. It keeps its place
    and every camera that had it chosen follows.
  - `camera.forget {name}`: own only, else `not_found`. Every camera that had it chosen keeps its
    values and gets `preset = ""`.
  - `camera.undo`: takes back the last `update`, `forget`, or `preset` that dropped edits, until
    any other choice command; nothing to take back is `not_found`.
  - `camera.select {key}`: `select KEY` to the service; `{}` once it took it, `selected` already
    the key. A key not among `cameras` is `not_found`; no service `unavailable`; its refusal
    `failed`.
  - `camera.switch {on: b}`: `on` / `off` to the service; `{off: b}` once it took it (the switch
    after it), the state follows with its next snapshot. No service: `unavailable`; its
    refusal `failed`.
- Capture, for the Inbox's camera: the ui holds the selected camera live (its `preview`
  connection to the service) while its viewfinder shows and attaches the answered `path`
  (`inbox.send_file`). Both read the selected camera's `device` (look and mirror applied), each
  acting (`denied` in a dev core). Files are in `$XDG_CACHE_HOME/mars/camera/`, named "Photo
  YYYY-MM-DD HH.MM.SS.jpg" / "Video ….mp4" (" 2", " 3" on a clash); files there older than a
  day are deleted before each capture.
  - `camera.snap {}` → `{path}`: the current frame as a JPEG. A photo and a kept clip's finish
    run beside other commands; their answers come when they are done.
  - `camera.record {on: true}` → `{}` once `recording` is true: a 720p H.264 + AAC MP4 (about
    20 MB a minute) with sound from the default microphone. While one runs: `busy`
    "a clip is already recording".
  - `camera.record {on: false, keep: true}` → `{path}` once finished; `{on: false, keep: false}`
    → `{}`, the file deleted. None running: `not_found` "no clip is recording". `on` or `keep`
    missing or not a boolean: `bad_request`.
  - A photo or a clip while `off`: `unavailable` "the camera is off (the camera key)"; with no
    camera: `unavailable` "there's no camera"; while the selected camera isn't live:
    `unavailable` "the camera isn't on". The program failing: `failed` with gst's own words
    (its first element error, else its last stderr line); a photo with no frame in 5 s, or a
    clip not finished 10 s after the stop: `failed`.
  - A clip is dropped (stopped, file deleted, `recording` false) when the camera it reads goes
    off, stops being live or leaves; once its camera has shown more readers than the clip
    alone, when it falls back to the clip alone (the viewfinder gone); when it stops by itself,
    and when the module restarts. The running clip is not in `apps`.

### 3.1h `arrangement`
- Where the screens sit and how each is used: the core of Settings > Arrangement (replaces
  nwg-displays). arrangement/CONTEXT.md has the why.
- State `arrangement {things: [Thing], mirroring: b, trying: {left: i}?, choices: {lid:
  "keep"|"sleep", new_screen: "ask"|"extend"|"mirror", remember: b, quiet_while_mirroring:
  b}}`. `things`: every real connector with a screen on it, lit or off, always in the same
  order (the built-in screen first, then by connector), so a page may key tiles by index. Thing `{id, connector, name, label, detail, internal, use:
  "main"|"extend"|"mirror"|"off", x, y, width, height, sizes: [{scale, width, height}], size,
  best, resolutions: [{key, width, height}], resolution, rates: [n], rate, rotation, smooth:
  {capable, on, at_next_login}, colour: "vivid"|"true", depth: 8|10, hdr: {capable, on},
  profile?, workspaces: "any"|"1-5"|"6-10", backlight}`. `x, y` are logical, the lit
  unmirrored screens' top-left at 0,0; a mirror carries its main screen's `x, y`. `sizes`:
  at most 5 whole-pixel scales around `best`, largest text first. `resolutions`: the preferred
  first. `rates`: at the current resolution, highest first. `profile`: the ICC file's name.
  `trying` counts down each second from 10; it stays at 0 while going back fails and is
  tried again each second. `mirroring`: a screen is shown mirroring now (a mirror of the
  built-in panel under a shut lid is shown on its own, so it is false then). Defaults: keep,
  ask, true, true.
- Commands, all acting (a dev core answers `denied`), each `{}` after the new state is
  published:
  - `arrangement.place {id, x, y}`: the dropped screen stays; the others are moved to their
    nearest free place where they overlap or touch nothing; the origin moves. `bad_request`
    for a mirror or a screen that is off.
  - `arrangement.main {id}`: the old main becomes `extend`; a screen that was off or mirroring
    is lit right of the others first.
  - `arrangement.use {id, use}`: `mirror` mirrors the main screen; turning the main screen off
    or making it a mirror hands `main` to an extended screen, else to a mirror, else
    `last_screen` (so is `extend` on the only lit screen). Lighting puts the screen right of
    the others, bottoms level. `mirror` and `off` are tried.
  - `arrangement.set {id, size: i | resolution: s | rate: n | rotation: 0|90|180|270 | smooth:
    b | colour: s | depth: 8|10 | hdr: b | workspaces: s}`, exactly one key besides `id`.
    `resolution`, `rate`, `depth` and `hdr` are tried. A new resolution keeps the rate if
    offered, else the highest, and the scale if it still gives whole pixels, else the best.
    `hdr: true` needs `hdr.capable` and sets depth 10; depth 8 turns HDR off. A workspaces
    range has one owner: claiming it sets the other screen's to `any`.
  - `arrangement.profile {id, path?}`: an absolute path; none clears it.
    `arrangement.profile.choose {id}` → `{path}` (null when cancelled; no timeout): the portal's
    file chooser (`*.icc`, `*.icm`), then as `arrangement.profile`.
  - `arrangement.keep {}`, `arrangement.revert {}` (no trial: nothing to do). A trial also goes
    back at 0, when `settings.window` turns open or closed, and at core start. Changes
    made while a trial waits join it.
  - `arrangement.choose {lid?, new_screen?, remember?, quiet_while_mirroring?}`, at least one.
  - `arrangement.answered {id, key}` is `notify.post`'s `answer_to` for the new-screen note
    (key `extend:ID` or `mirror:ID`).
  - Errors: `bad_request`, `unknown_thing`, `last_screen` (also: no screen would show a
    picture, the lid counted), `trying`, `failed` with Hyprland's answer to `eval` (8 s). After
    a failed or timed-out `eval` the state shows what Hyprland shows; when that isn't the saved
    layout, or the change was a tried one, a trial is on and goes back by itself.
  - `place`: `x` and `y` within 100000 of the origin, else `bad_request`.
- Files: `~/.config/mars/arrangement.toml` (one layout per set of connected screens, the
  choices, rules waiting for a connector), `~/.config/hypr/monitors.lua` rewritten after every
  saved change in nwg-displays' shape plus workspace rules, and `<core dir>/arrangement-smooth`.
  First run imports monitors.lua. A file that can't be read is never
  overwritten (arrangement.toml is kept as `.broken`).
- Applies through Hyprland's `eval` at start, after each command and when the connected
  screens or their ports change (monitor events, 1 s settle), sending only rules Hyprland
  doesn't already show. A known set gets its remembered layout; a new
  screen follows `new_screen` (`ask` extends and posts a note with Extend and Mirror).
- The lid: the front door's `lid` (Hyprland's lid switch binds) reads the lid and applies the
  layout for it. Under a shut lid with `choices.lid` `keep`, the built-in panel goes dark while
  another screen is lit, and a screen mirroring it stands alone; then, unless another screen
  carries on, a shut lid (or a screen unplugged under it) locks and darkens the screens and
  tells power sleep is due when a hold keeps the lid (3.14), else sleeps (`choices.lid`
  `sleep`, or `idle`'s `lid` for the power source in use `sleep`), locks and darkens (`lock`) or darkens (`nothing`). An
  opened lid always lights the screens and redraws them, and so does a resume (`session`'s
  `resumed`), unless the lid is shut with no other screen lit. State `arrangement.lid {shut: b}`, which power follows. Only a live core locks or sleeps.
- Followers: `notify` holds new notes (3.4) while
  `mirroring` and `choices.quiet_while_mirroring` are both true.
- Devices: `devices: [Device]` beside `things`, every device mars-link (3.1j's
  service) has linked and that told it its display, with or without a way for input to reach
  it, sorted by id. Device `{id, name, label, route: "cable"|"bluetooth"|"", link:
  "cable"|"wifi_direct"|"wifi", x, y,
  width, height, beside, pointer: b, screen: Screen, face: {colours: [s], picture: s}?}`, and
  `Screen` (the one device screen record; also `link.pairing.asking.screen` and
  `link.devices[].screen`) `{width, height, rotation: 0|90|180|270, shape: {width_mm: n?,
  height_mm: n?, corners: [n, n, n, n]?, cutouts: [{x, y, w, h}], folds: [{x, y, w, h, line:
  "vertical"|"horizontal", state: "flat"|"half_opened"}]}}`: `id` is the device key (as
  `link`'s ids); `link` how the link itself runs now (the UI names it with `Format.linkName`); `width, height` its
  physical size at the px per mm of the screen at the root of its chain (else its own logical
  size), as it is turned now; `x, y` in the things' space (may be negative); `beside`
  `{kind: "screen"|"device", id}`, the lit screen or the placed device its place hangs on; `pointer` the "Share pointer and keyboard" switch (default on): the saved choice, and false
  while mars-link's `PointerSharing()` leaves the device out (an older mars-link without it
  never does). The Devices panel's Pointer tile is this same switch.
  `screen.width, height` are the device's logical size as it is held now (turned: swapped) and
  `rotation` how it is turned; everything in `shape` is in that same turned frame, so a drawing
  takes the record's aspect and needs no turning of its own. In `shape`, mm are null when unknown; corners (top-left, top-right, bottom-right, bottom-left)
  are fractions of the shorter side, null when unknown; cutouts and folds are fractions of
  the width and height. A device
  always touches a lit screen or another device with at least a fifth of the shorter edge
  shared and never overlaps a screen or another device; screens never move for it. It keeps its
  place (screen or device, side, offset along it) when what it hangs on moves or it turns; when
  that would overlap it sits at the nearest free spot meanwhile. A new device goes right of the
  rightmost thing in the main screen's row with nothing on its right, bottoms level.
  - `arrangement.place {id, x, y}` with a device's id: where it was dropped; it lands at the
    nearest spot beside a lit screen or another device that is free of screens and devices;
    the devices hanging from it are left out and move with it. Not tried.
  - `arrangement.device {id, pointer: b}`: saves it, then `SetPointerSharing(id, b)`.
    `unknown_thing` when the id is no shown device.
  - `arrangement.display {id, on: b}`: the device becomes (or stops being) an extra screen,
    by mars-link. `unknown_thing` when the id is no shown device; mars-link's refusal comes back
    as `failed` with its words. Not remembered. While `display.state` is not "off", mars-link
    ignores `pointer` for that device.
  - Saved in arrangement.toml as `[devices."KEY"] {name, beside | beside_device, side, along,
    pointer}`, for
    every set of screens. Core sends mars-link `PlacePointers` with every shown device whose
    `pointer` is on, after each change and to each new owner of `org.mars.Link`; a dev core
    never does.

### 3.1i `windows`
- How windows behave, kept in settings.toml's `[windows]`: `spacing` ("none", "compact" or
  "roomy"; absent or anything else is "compact"), `focus_follows_pointer`, `press` and `throw` (all
  true when absent), and `throw_carry` ("short", "medium" or "far"; absent or anything else is
  "medium"), `layout` ("tiling", "scrolling" or "floating"; absent or anything else is "tiling"),
  `tiling_new_window` ("after" or "before": right or below, left or above; else "after"),
  `scrolling_focus` ("fit" or "centre": the focused column fully in view or centred; else "fit")
  and `floating_snap` (true when absent: a dragged floating window snaps to edges, in Floating
  only), `switcher` ("dock", "orbit" or "pictures": how Alt+Tab shows the windows, 3.1y3; "none": it
  shows nothing and each Tab goes to the next window; else "dock"), plus the Glass keys below. Floating is Hyprland's dwindle with every window floated by
  a window rule, placed by the mars-float plugin (src/hypr/plugins/mars-float). `press` is the mars-press Hyprland plugin's dent where a window is clicked or tapped
  (src/hypr/plugins/mars-press); `throw` is the mars-fling2snap plugin's glide of a floating
  window let go quickly, which stays where it is thrown at an edge
  (src/hypr/plugins/mars-fling2snap), and `throw_carry` how far that glide carries.
- Glass keys in `[windows]`, all integers except where noted, always the values in effect:
  `glass` ("solid", "frosted", "clear" or "custom"; absent or anything else is "frosted"),
  `glass_focused` 50-100 and `glass_others` 40-100 (window opacity, %), `glass_blur` 0-100,
  `glass_darken` 0-60, `glass_bend` 0-100, `glass_rim` (bool), and `solid_apps` (window classes
  separated by spaces, absent = the classes in `$MARS_PREFIX/share/mars/hypr/solid-apps`, one
  per line, "" = none). Solid is 100/100/0/0/0/false, Frosted (today's look) 93/84/90/0/0/false, Clear
  78/70/50/55/100/true; a missing number reads as Frosted's, one out of range at its nearest end.
- Panel glass keys in `[windows]` (Settings > Bar & Panels), likewise the values in effect:
  `panel_glass` ("follow", "solid", "frosted", "clear" or "custom"; absent or anything else is
  "clear"), `panel_ground` 10-100 (the shell's glass ground, %),
  `panel_darken` 0-60, `panel_bend` 0-100, `panel_rim` (bool). Solid is 100/0/0/false, Frosted
  85/0/0/false, Clear 10/50/100/true; a missing number reads as Clear's (the windows' while
  following). Panels have no blur of their own: they use the windows'.
  Following, the numbers are the windows': darken, bend and rim as they are, the ground from `glass_focused`
  (clamp(85 + (focused - 93) * 3.6, floor, 100), rounded); core writes them whenever they change.
  The floor is 10 with the mars-glass plugin and 45 without; any panel ground under it reads at it.
  Beside the ground core writes `panel_edge` 0-100, for Hyprland only: the share of the lens
  edge the mars-glass plugin draws on panels, so a thin panel face shows as much rim and bend
  as a Clear window's face lets through (100 × (100 - 78) / max(100 - ground, 100 - 78), rounded).
- State `windows {press: {on: b, installed: b}, throw: {on: b, installed: b, carry: s,
  carry_seconds: n?}, shake: {on: b, installed: b}, focus_follows_pointer: b, switcher: s, layout: {choice: s,
  tiling_new_window: s, scrolling_focus: s, floating_snap: b, float_installed: b}, spacing: {choice:
  s, inner: n?, outer: n?}, glass: {choice: s, focused: n, others: n, blur: n, darken: n, bend: n,
  ground: n, others_ground: n, rim: b, bend_installed: b, presets: {solid, frosted, clear:
  {focused, others, ground, others_ground, blur, darken, bend, rim}}}, panel_glass: {choice: s,
  ground: n, darken: n, bend: n, rim: b, blur: n, least_ground: n, presets: {solid, frosted,
  clear: {ground, darken, bend, rim}}}, transparency_reduced: b, own_glass?, lens_draws: b, solid_apps: [{class: s, name: s, icon:
  s, app: s|null}], solid_shipped: [the same]}`.
  `ground`/`others_ground`: the ground the shell's own windows draw at that opacity (the panel
  formula above); `least_ground`: the floor; `panel_glass.blur`: the blur the compositor puts
  behind panels and the bar (the windows', or Frosted's while they have none). `bend_installed`: `hypr.plugins` lists
  mars-glass. `transparency_reduced`: Reduce transparency (3.1i1) is on, so `glass` and
  `panel_glass` read as Solid whatever `[windows]` holds; `own_glass`, there only then, has the numbers of `glass` as they were chosen. `lens_draws`: the plugin's lens is drawing (its status says `drawing`: its hooks are
  in), so it lights the rims; false while it falls back to Hyprland's plain blur. `presets`: the numbers each preset choice
  writes (the UI draws its samples from them). A `solid_apps` row is named as `apps` names a
  window class: `name` the desktop entry's (else the class), `icon` its icon name ("" when none), `app` its
  desktop id (null when none), looked up again when `apps.installed` changes. `solid_shipped`: Mars's own list, whatever was chosen: classes known without a window.
  `shake` is the mars-shake plugin's pointer that grows when shaken
  (src/hypr/plugins/mars-shake); its choice is not in settings.toml but the file
  `$XDG_STATE_HOME/mars/shake-off` (present = off), which mars-shake.lua and the `mars-shake`
  script read too. Each `installed`: `hypr.plugins` lists the plugin (mars-shake, mars-press,
  mars-fling2snap for `throw`, mars-float for `layout.float_installed`), published again when that changes; `carry_seconds`: Hyprland's
  `plugin:mars_fling2snap:carry`, the seconds of release speed a throw carries;
  `inner`/`outer`: Hyprland's `general:gaps_in`/`gaps_out` in px (null when they can't be
  asked). All are asked each time the state is published.
- Command `windows.set {press?: b, throw?: b, shake?: b, focus_follows_pointer?: b, spacing?: s,
  throw_carry?: s, layout?: s, tiling_new_window?: s, scrolling_focus?: s, floating_snap?: b, switcher?: s, glass?: s, glass_focused?: n, glass_others?: n, glass_blur?: n, glass_darken?:
  n, glass_bend?: n, glass_rim?: b, solid_apps?: [s], panel_glass?: s, panel_ground?: n,
  panel_darken?: n, panel_bend?: n, panel_rim?: b}` → `{}` once settings.toml has them and Hyprland has run
  `hypr/.config/hypr/window-choices.lua` again (`eval dofile`). `shake` writes or removes
  `shake-off` and sets the plugin's `enabled` at once (`eval`, only while it is loaded). At least
  one key; anything else is `bad_request`. `glass` "solid", "frosted" or "clear" writes the choice
  and that preset's numbers; "custom" writes only the choice, so the numbers stay as they are. Any
  number or `glass_rim` writes itself (with the preset's numbers beside it when `glass` came too)
  and sets `glass` to "custom"; a number out of its range or not whole is `bad_request`.
  `panel_glass` and the `panel_*` numbers follow the same rules, except that every choice,
  "follow" and "custom" too, writes the numbers in effect beside it; while following, a change
  to the windows' glass writes the panel numbers it gives.
  `solid_apps` is a list of window classes (letters, digits, `.`, `_`, `-`; none empty), deduped,
  at most 32, else `bad_request`. A refused `eval` is `failed` with Hyprland's answer, the file already
  written. Acting. The pixel sizes of each spacing and the seconds of each carry live only in
  that Lua file, which also runs at every config load, so a reload or login keeps the choices.
- Command `windows.open_apps {}` → `{apps: [{class, name, icon, app}]}`: the apps of Hyprland's open
  windows (`clients`), each class once, not those already in `solid_apps`, sorted by name; named
  as `solid_apps` rows are. `failed` when Hyprland can't be asked. Asked on each "Add app…"
  click, not a topic: Settings is a `ctl` client, so no `ui.shown` says when the page shows.

### 3.1i1 `accessibility`
- State `accessibility {reduce_motion: b, zoom_keys: b, same_sound: b, reduce_transparency: b,
  flash: b, flash_colour: "yellow"|"white"|"orange"|"green"|"blue"|"pink"}`: Reduce motion, Super + Ctrl with
  Plus, Minus and 0 zooming the screen, the same sound in both ears, nothing the desktop shows through, and
  the screen flashing for a notification or a ring. Each switch is kept as `true` under its own name in
  settings.toml's `[accessibility]` and absent when off; the colour is absent when yellow, and an unknown one reads as
  yellow. Off unless the file says `true`: a missing
  file, another value or a file that can't be read are all off.
- Command `accessibility.set {KEY: value}`, one key at a time, writes it and publishes it before the reply.
  Asking for what is already so writes nothing. Another value is `bad_request`; a file that
  can't be read or written is `failed`, and the switch stays as it was. Acting.
- `zoom_keys`: Hyprland runs `hypr/.config/hypr/bindings/zoom.lua` again, which binds the keys or gives
  them back to the apps. Turned off while a screen is zoomed, it goes back to its normal size.
- `same_sound`: the audio module is told (`audio.same_sound {}`: it reads the choice again) and plays half of
  each side in both, on the default output. The reply doesn't wait for the sound to change; what goes
  wrong is `failed` in `audio.effects`.
- `reduce_transparency`: the windows' and the panels' glass and the launch card are Solid at once, and Zen's
  grounds at once too, its window from Zen's next start, while `[windows]` and `[browser]` keep what was chosen. `windows` and `apps` publish what is in
  effect. Another glass than Solid (`windows.set`), or `apps.browser {translucent: true}`, is saved and turns it
  off; Solid, or nothing about glass, leaves it on and what was chosen as it is, and `translucent: false` is saved as asked.
- Events `accessibility.flash {colour}`: one flash, now, on every screen. Sent for each new pop-up of an app that may
  make a sound (3.4), each ring's start and every 3 s until it stops (two minutes after the last timer or call that rang, at most), a timer that sounds once,
  and a `flash_colour` just picked; never two within 1.1 s: a ring's start waits for that, the rest are dropped. Nothing
  but a pick while `flash` is off.
- `accessibility.flash {}` and `accessibility.ring {event, stop?}` (from modules only) tell of them; `sounds.ring`
  passes itself on, whoever asked for it.
- `reduce_motion`: Hyprland runs `hypr/.config/hypr/motion.lua` again after every set, for its
  animations and the plugins' `reduced_motion`.
- When Hyprland can't be reached the answer to `zoom_keys` or `reduce_motion` is `failed` and the
  choice is kept: asking again, or Hyprland's next start or reload, reads it.
- Apps are told through the portal (3.1b) and two dconf keys, `enable-animations` and the
  accessibility `reduced-motion`; the keys follow the reply, which doesn't wait for them. A person's
  own values come back when it goes off; what they changed while it was on stays.

### 3.1i2 `input` (Settings > Keyboard & Mouse)
- Kept in settings.toml's `[input]`: `kb_layout`, `kb_variant`, `kb_options` (xkb lists, comma
  separated), `kb_model` (never written here), `repeat_rate` (keys a second), `repeat_delay` (ms),
  `num_lock` (on at login), `swap_alt_super` (keyboards by Hyprland's names, comma separated),
  `sensitivity` (-1..1, the mouse; the touchpad too without its own `touchpad_sensitivity`),
  `mouse_acceleration`, `left_handed`, `middle_click_paste`, `natural_scroll_mouse`,
  `natural_scroll_touchpad`, `tap_to_click`, `right_click_corner`, `scroll_speed` (the touchpad's
  `scroll_factor`), `mouse_scroll_speed`, `copilot_key` ("dictation", "right_ctrl",
  "super" or "super_shift"), `number_pad` (a built-in number pad was pressed once; written by core). `hypr/.config/hypr/input.lua` (keymap), `input-feel.lua`
  (repeat, pointer) and `copilot-key.lua` (the Copilot key) read them; a key missing is that
  file's default (repeat 40/600, touchpad natural scrolling and tap on, acceleration and middle-click paste on,
  Num Lock off, factor 0.4 and the mouse's 1, the system's
  keyboard from vconsole.conf / the X11 file, the key record's `default` for the Copilot key).
- State `input {layouts: [{layout, variant, name}], options: [s], switch_with: s?, caps: s,
  repeat_rate: i?, repeat_delay: i?, sensitivity: f?, natural_scroll_mouse: b?,
  natural_scroll_touchpad: b?, tap_to_click: b?, scroll_speed: f?, sensitivity_default: f?,
  scroll_speed_default: f?, touchpad_sensitivity: f?, mouse_acceleration: b?, left_handed: b?,
  middle_click_paste: b?, mouse_scroll_speed: f?, mouse_scroll_speed_default: f?,
  right_click_corner: b?, accent_key: s?, accent_keys: [s], num_lock: b?, number_pad: b,
  keyboards: [{key, name, built_in: b, swapped: b}], has_touchpad: b?, clickpad: b?, has_mouse: b?,
  copilot_key: {choice, default, wanted, holds: b,
  installed: b, rewrites: b}?, copilot_watch: s?}`: what Hyprland
  has (`getoption`, asked while followed: at follow, after each `input.set`, after each config
  load and about a second after a device comes or goes), so null when it can't be asked. `layouts` in Hyprland's order (the first is the one in use at login),
  named from `/usr/share/X11/xkb/rules/base.lst` (a variant missing there takes its layout's name,
  an unknown layout its code in capitals). `switch_with` is "alt_space", "alt_shift", "ctrl_shift"
  or "caps" (`grp:*_toggle`), null for none or another `grp:` option; `caps` is "caps", "ctrl",
  "escape" or "off" (`ctrl:nocaps`, `caps:escape`, `caps:none`). `has_touchpad`, `clickpad`
  (its surface is the button) and `has_mouse` are the kernel's (`/proc/bus/input/devices`), null
  when it can't be read. `accent_key` is "off", "right_alt" or "right_ctrl" (`compose:*`), null for
  another `compose:` option; `accent_keys` are the ones to offer (no "right_alt" while a layout
  types letters with it). `number_pad`: a connected keyboard claims one, a built-in one was
  pressed, or `num_lock` is set. `keyboards`: the ones Alt and Super can be swapped on, the
  connected ones and an Apple laptop's own. `copilot_key` is copilot-key.lua's
  `mars_copilot_key`, null while it has no key record (`$XDG_STATE_HOME/mars/copilot-key.json
  {version: 1, device, press: [code], holds: b, burst_ms, default?: "dictation"|"right_ctrl"}`):
  `choice` what the key does now, `wanted` the stored choice or else the record's `default`
  (dictation when missing or unknown), `holds` the record's, `installed` whether mars-copilot is
  loaded. `choice` and `wanted` differ while mars-copilot isn't loaded or refused the key: the key
  stays on dictation's binds meanwhile. `rewrites`: mars-copilot's `status().rewriting`.
  `copilot_watch`, only without a key record: "listening" while a press of the Copilot key would be
  heard and make one, "too_slow" after a press too slow for one; null when keys can't be heard.
- Topic `input.copilot_press` (state, never has a value): following it is asking for that press. While
  it is followed and Settings is the active window, the next press of the key makes its key record
  without starting a dictation; the one after it dictates again.
- Command `input.set {layouts?: [{layout, variant?}], switch_with?: s, caps?: s, repeat_rate?: i,
  repeat_delay?: i, sensitivity?: f, natural_scroll_mouse?: b, natural_scroll_touchpad?: b,
  tap_to_click?: b, scroll_speed?: f, copilot_key?: s, accent_key?: s, num_lock?: b,
  swap_alt_super?: {keyboard: key, on: b}, touchpad_sensitivity?: f, mouse_acceleration?: b,
  left_handed?: b, middle_click_paste?: b, mouse_scroll_speed?: f, right_click_corner?: b}` → `{}` once settings.toml has them and
  Hyprland has run again the part they touch (`eval dofile`): input.lua for keymap keys (layouts,
  switch_with, caps, accent_key, num_lock, swap_alt_super), copilot-key.lua for `copilot_key`, input-feel.lua for the rest; each runs
  even if one before it fails. `copilot_key` is "dictation", "right_ctrl", "super" or "super_shift", and
  `bad_request` on a machine with no key record (core reads it as leniently as the Lua: any
  number from 1 up to 2 is version 1, an unknown `default` is dictation); the record's
  default removes the key from settings.toml instead of writing it, so a later default applies. At least one key; anything else is
  `bad_request`. `layouts`: 1 to 4 different pairs, each listed in base.lst. `repeat_rate` 10..80, `repeat_delay` 150..1000
  (whole numbers), `sensitivity` and `touchpad_sensitivity` -1..1, `scroll_speed` 0.1..2,
  `mouse_scroll_speed` 0.25..5 (kept to hundredths). The first `sensitivity` on a machine with a
  touchpad also writes `touchpad_sensitivity`, the speed until then. `swap_alt_super` for a
  keyboard not in `keyboards` is `not_found`; `accent_key` "right_alt" is `bad_request` while a
  layout types letters with it, and new layouts that do drop it. Any keyboard
  key writes `kb_options`: Hyprland's options with the switch and Caps Lock ones replaced; two or
  more layouts keep the `grp:` option in effect or get Alt+Space (Super+Space opens the
  launcher), one layout drops it, and Caps Lock switching layouts drops its other use. `layouts`
  also writes `kb_layout` and `kb_variant`. A refused `eval` is `failed` with Hyprland's answer,
  the file already written. Acting.
- Command `input.layouts {}` → `{layouts: [{layout, variant, name}]}`: every layout and variant in
  base.lst (variant "" for the layout itself), sorted by name. Read on each ask, never kept.
- Command `input.letters {layout, variant?}` → `{rows: [[s]]}`: what the four letter rows of a US
  keyboard type in it, capitals where there are any, a dead key as its mark, "" for nothing.
  `not_found` for no such layout.
- While the topic is followed, a number pad key let go on a built-in keyboard is remembered and a
  Copilot key pressed for the first time gets its key record; the topic then has their rows' fields.
- Followed or not: switching the layout on one keyboard switches the others with the same keymap
  (layouts and `kb_options`, so not one with Alt and Super swapped) once their Caps Lock and Num
  Lock match, and one just connected takes the layout in use. `input.set` keeps the layout in use.

### 3.1j `link`
- Every topic that shows a device (`link`, `link.devices`, the pairing's `asking`) uses snake_case
  fields, `key` for its identifier and `link` (""|"cable"|"wifi"|"wifi_direct") for how it is
  reached; the wording of a link is the UI's.
- Phones and tablets paired with mars-link (`src/mars-link`, session bus `org.mars.Link`): the
  core of Settings > Phones & Tablets. link/CONTEXT.md has the service's facts.
- State `link {present: b, devices: [{key, name, link: ""|"cable"|"wifi"|"wifi_direct"|"bluetooth", look:
  ""|"looking"|"not_found", opens_links: b, notifications: b, seen: unix s?}]?, preferences:
  {share_copies: b, direct_wifi: b, chosen_folder: s, usual_folder: s}?, pairing:
  {rows: [s], closes_at, asking: {name, model, screen: Screen?, answered: b}?, ended:
  ""|"paired"|"declined"|"expired"|"failed"}?, setup: {state, closed, detail, ssid, password,
  rows: [s], phones, sent, total, downloads, closes_at}?}`. `present`: the service has an owner
  on the bus; while false `devices` is empty and `pairing` and `setup` null. `key` is the device's key (never
  shown); `name` is "Unnamed device" when the device gave none; `link` is how it is linked now
  ("" when not nearby; the UI words it, `Format.linkName`). Linked devices come first, and
  the newest pair first among them and among the rest (the service lists them in the order they
  were paired). `look` is a look asked for with
  `link.look`: "looking" from the command until the device is linked or `LOOK_LIMIT` (20 s)
  after mars-link took the call, then "not_found" until the device is linked or another look
  for it starts; "" otherwise, and always "" on a linked device. Kept in core's memory only.
  `ring`: see `link.ring`.
  `opens_links`: a link the device shares opens here at once (the default); false, it waits in
  a notification with Open (kept by mars-link, the device's `SetOpensLinks`). `notifications`:
  the device's notifications show here (the default; `SetShowsNotifications`). `seen`: when it
  was last linked or unlinked (null when never).
  `devices` is null while a mars-link that just started hasn't told them yet.
  `preferences` is what mars-link keeps for every device (its `Preferences()`), null until read:
  `share_copies`: a copy made here goes to the linked devices; `direct_wifi`: mars-link may
  raise its direct Wi-Fi group; `chosen_folder`: where received files go, "" for `usual_folder`
  (`mars-link` in Downloads), which also takes them while the chosen one can't be written to.
  `pairing` is null unless
  this core opened one: `rows` is the QR code's modules (`#` dark, one string per row, no
  margin), empty while the service is still making the code; `closes_at` is when the code
  stops working (unix seconds, from the service; 0 when it can't say or once ended);
  `asking` is the device that scanned it and waits for an answer: `model` as the device
  gave it ("" from an app that predates it), `screen` 3.1h's Screen record (null when the
  device told none: draw the fallback phone shape),
  `answered` once Pair was pressed (until the service answers). `ended` says why a pairing
  this core opened is over; it stays shown (rows and asking kept) until `link.cancel`,
  `link.pair` or `settings.window` turning open or closed. On "paired" core also closes the
  service's pairing window and the setup network this core opened, but keeps the ended pairing
  shown, so a client that sees only the latest state still sees "paired": "paired";
  "declined" (`link.answer` false); "expired" (the window ran out with
  nobody asking); "failed" (the device left before an answer, or was gone by the time Pair
  was pressed). Re-read on `DevicesChanged` and whenever the service (re)appears.
- `setup` is the service's setup network (a phone without the app joins it and installs the app
  from the page that opens; null until first read). `state` "off", "starting" (the network is
  coming up; `detail` has the helper's words, such as "Waiting for Wi-Fi to connect") or "on";
  `closed` is why the last one ended: "" (none yet), "paired", "timeout" (10 minutes), "stopped"
  or "failed" (`detail` says why). `ssid` and `password` are the network's, fresh each time;
  `rows` is its Wi-Fi QR code (the same form as the pairing's, empty while off or being made).
  `phones`: devices on it now; `sent`/`total`: bytes of the latest app download and the app's
  size; `downloads`: finished downloads; `closes_at`: unix seconds it closes by itself (0 when
  off). Shown whoever started it; follows the service's `SetupChanged` (at most 4 a second).
- Commands; all but `link.cancel` and `link.setup_stop` are acting (a dev core answers
  `denied`), and answer `unavailable` while `present` is false. Each `{}` after the state shows the result.
  - `link.pair {}`: opens pairing (the service's `StartPairing`, at once) and answers once
    `rows` are in the state; `{}` at once when a pairing is already open. `failed` with the
    service's words, or "Couldn't make the QR code" (the pairing is closed again). The rows are
    redrawn when the service's code changes (its Wi-Fi group came up a few seconds later, so the
    code now carries the group's address).
  - `link.answer {accept: b}`: the service's `AnswerPairing`; `not_found` when no device waits
    unanswered. `{}` once `pairing.ended` shows the outcome.
  - `link.cancel {}`: closes the pairing this core opened (`pairing` null), also one whose code
    is still being made or one that ended, and the setup network this core opened; nothing
    when none is open. Core does the same when `settings.window` turns open or closed. `link.pair` on an ended pairing opens a new code
    (only once core's own close of an earlier window is done).
  - `link.setup {}`: opens the setup network (the service's `StartSetup`) and, unless one is
    open already, a pairing beside it: the page on the phone links to that pairing's code, and
    the device that pairs from it shows up as `pairing.asking` like any other. Answers once
    `pairing.rows` are in the state; `setup` follows as the network comes up. `failed` with
    the service's words: "the app isn't available on this laptop" (no APK in
    `~/.local/share/mars/link`), "the hotspot is on; turn it off to set up a phone",
    "setting up a phone needs this laptop's Wi-Fi". The service keeps the pairing open while
    setup runs (a new code arrives as a redraw, not an end) and closes setup once a new device
    is paired.
  - `link.setup_stop {}`: closes the setup network, whoever opened it; not acting (like
    `link.cancel`). The pairing stays open.
  - `link.forget {key}`: unpairs; the reply follows the re-read list. `not_found` for a key not
    in `devices`.
  - `link.open_links {key, on: b}`: whether links from the device open at once; the reply
    follows the re-read list. `not_found` for a key not in `devices`.
  - `link.notifications {key, on: b}`: whether the device's notifications show here; off also
    takes down the ones shown. Replies as `link.open_links`.
  - `link.rename {key, name: s}`: the name the laptop shows for the device, kept over a new
    pairing; "" goes back to the device's own. Trimmed, at most 64 characters (`failed` over
    that). Replies as `link.open_links`.
  - `link.share_copies {on: b}`, `link.direct_wifi {on: b}`, `link.default_folder {}`: change
    `preferences`; the reply follows the re-read ones.
  - `link.choose_folder {}`: opens the file picker for a folder (no time limit) and keeps the one
    chosen; `{}` with nothing changed when the picker is closed. `failed` with mars-link's words
    for a folder it can't write to.
  - `link.ping {key}`: sends the device a ping (it shows a notification); `failed` "NAME isn't
    connected" when it can't be reached.
  - `link.ring {key, on: b}`: makes the device ring, or stops it (the service's `Ring`). `{}`
    once the packet was sent; `failed` with the service's words when the device isn't linked or
    its app can't ring. What it does is read back: `devices[].ring` is "" (not linked, or its app
    can't ring), "ready" or "ringing", as the device says.
  - `link.look {key?}`: looks for the paired devices out of reach now (the service's
    `LookNow()`, which skips the announce and direct-group backoffs for every unlinked device),
    and shows `look` "looking" on the device named, or on every unlinked one without `key`. `{}` once the service took the call;
    `failed` with its words (the look is dropped again), `not_found` for a key not in
    `devices`.

### 3.1k `link.bar`, `link.devices`, `drag`
- The Devices bar icon, its panel and the drop shelf (link/CONTEXT.md, "Devices").
- State `link.bar`: null while no device is linked (the icon and its QML don't exist). Else
  `{glyph: "phone"|"tablet"|"devices", tooltip, progress, finished}`: `glyph` is the one linked
  device's kind (tablet when its `screen`'s short side is ≥ 600 logical px), "devices" for
  several; `tooltip` their names, ", "-joined; `progress` 0..1 over
  the running transfers' bytes, -1 when none runs; `finished` counts transfers that ended done
  since core started (the icon pops when it grows).
- State `link.devices`, built only while `ui.shown` has `devices` (panel) or `devices.shelf`
  (shelf); either keeps it live. On becoming shown it asks every device for fresh info.
  `{devices: [{key, name, link: ""|"cable"|"wifi"|"wifi_direct", look: ""|"looking"|"not_found"
  (as in `link`), reachable: b, seen: unix s?,
  screen: Screen?, battery: i?, charging: b, low: b, critical: b, seconds: i? (to full while
  charging), storage_free: i?, storage_total: i?, model, android, temperature: f?, hot: b,
  playing: {title, artist, playing: b}?, face: {colours: [s], picture: s}?, extend: {able: b,
  on: b, state: "off"|"starting"|"on"|"paused"}, sound: b, webcam: b, microphone: b, pointer: b,
  blocked: {sound: s?, webcam: s?, microphone: s?, pointer: s?, extend: s?}, silent: b,
  used: unix s?}],
  transfers: [{id: i, key, device, sending: b,
  state: "sending"|"receiving"|"done"|"canceled"|"refused"|"failed", done, total (bytes),
  sized: b, name, detail, path: s?, file: i?, ended: ts?}]}`. A transfer is one row (`name`: the
  file's, or "3 photos" / "3 videos" / "3 files"); a received one that is `done` becomes a row per
  saved file instead, all with its `id`, each with `file` (its index), its own `name`, `path` and
  size as `done` and `total`. Devices: the linked ones (`reachable` true), last used first
  (`used`: last send or transfer, memory only), then the paired ones out of reach, last seen
  first: those have `link` "", every info field null (as never told), and no `extend`, `sound`,
  `webcam`, `microphone`, `pointer`, `blocked`, `silent` or `used`. `seen`: unix seconds the device was
  last linked or unlinked (mars-link keeps it across restarts; null when never). `temperature`:
  the battery's, °C, one decimal; `hot` from 40 °C (`util::charge::HOT_AT_CELSIUS`).
  `webcam`: the device's camera is offered to the laptop's apps as a camera of its own (false
  until mars-link's `Cameras` has answered, then true unless its row for the device says
  `withheld`; mars-link lists every withheld paired device, so a device with no row is offered). `pointer`: `arrangement`'s `pointer`
  for the device (false with no row there). `blocked`: per control,
  null when it can be used, else why not: `"app"` (the device's Mars Link is too old to do it;
  for `extend` and `pointer` also a device that never told its screen), `"route"` (pointer only: neither a
  cable nor Bluetooth carries input to it, `arrangement`'s `pointer_able` false), `"silent"` (the
  device hasn't answered the last ask). `silent`: the same for the device as a whole, on linked
  devices only; its other fields stay as last told. The ui words every code, naming the
  device. `extend.able` is `blocked.extend == null`. `screen`, `face` and `extend.state` come
  from `arrangement`, `screen` and `face` copied as they are (null screen and face / off extend
  for a device that never told its screen). `?` fields are null until the device tells them. Transfers newest first, finished
  ones kept until `link.clear_transfers`; `name` is the file ("a.jpg and 2 more"), "" while a
  received one is running; `detail` is the second line without its size or time: "To Tab",
  "From Tab" while running, "" once done, "Cancelled", "Tab said no", "Failed · <why>"; when
  `sized` the ui appends the size (`Format.bytes(total)` once done, else
  `Format.bytesOf(done, total)`), then `ended` (`Format.recent`). `ended`: when core first saw
  the row finished, null while it runs. `path`: where a received `done` file (or folder) was
  saved, null for every other row.
- State `link.lenses`: `{KEY: {lens, lenses: [s]}}`, the camera of every linked device that offers
  one, by the device's key: `lens` the one in use ("front"|"back"), `lenses` those it has. Kept
  while no panel is shown, for Settings > Camera.
- State `drag {active: b, sendable: b, what: "files"|"url"|"text"|null, image: b, x: f?, y: f?}`
  (hypr module, from the mars-drag plugin; nothing happens between drags). `x, y`: the pointer
  in the global layout's logical px from `marsdrag>>move` (null until the first move of this
  drag; moves only count while active, at most one publish per batch of events). The end sets
  only `active` false.
- Commands; all acting but `link.clear_transfers`, `unavailable` while mars-link has no owner,
  `not_found` for a key that isn't a paired device:
  - `link.send {key, urls?: [s], text?: s}`: file:// URLs go in one `SendFiles`; an https URL
    while `drag.image` is true is downloaded (50 MB cap) and sent as a file; other http(s) URLs
    go to `OpenUrl`; `text` to `SendText`. Neither urls nor text: the portal file chooser
    (several files) and `SendFiles` of the pick; `{}` when cancelled. `bad_request` when nothing
    in it can be sent; `failed` "NAME isn't connected" or the service's words. No timeout.
  - `link.extend {key, on}` (`SetDisplay`), `link.sound {key, on}` (`SetSpeaker`),
    `link.webcam {key, on}` (`SetCameraOffered(key, on)`), `link.lens {key, lens}`
    (`SetCameraLens`, kept per device; a running camera switches at once), `link.microphone {key, on}`
    (`SetMicrophoneSource(key or "")`). The pointer has no `link` verb: it is
    `arrangement.device {id, pointer}`.
  - `link.cancel_transfer {id}`: `CancelTransfer`; `not_found` unless it is running.
  - `link.clear_transfers {}`: drops finished rows.
  - `link.reveal {id, file?, token?}`: opens the folder of a received file (`file`: its index in
    that transfer, 0 when left out); `not_found` for anything else.

### 3.1l `files`

Browsing files and folders, and the file picker's sessions. Everything here exists only
while followed: no watch, cache or reader runs while no picker (or later explorer) is open.
The MIME database (`/usr/share/mime/globs2`, `aliases`, `subclasses`, in `XDG_DATA_DIRS`
order) is loaded with the first followed topic or pick and dropped 30 s after the last one
ends. files/CONTEXT.md has the facts behind it.

Paths in topic names are one percent-encoded segment (`mars_core_proto::encode`).
`ORDER` is `name|modified|size|kind`, with `-desc` for descending; folders always first;
names compare case-insensitively with digit runs as numbers ("IMG_2" before "IMG_10").
`HIDDEN` is `shown|hidden` (whether dot files are listed). `FILTER` is `all`, or
`PICK.N` (filter N of pick PICK, 2.9 row id), or `folders`.

**A file row** (every list below):
```
{id: name, name, path, kind, mime, size: int|null, modified: ts, link: bool,
 broken: bool, matches: bool, image: bool, thumb: "/abs.png"|null, browsable: bool,
 textual: bool, where?: "~/Documents", special?: KEY}
```
- `id` is the name: unique within a folder. A rename is a remove and an insert. In
  `files.recent` and `files.search` rows `id` is the file's full path instead (names repeat
  across folders).
- `kind`: `folder image video audio pdf document spreadsheet slides text code archive other`
  (from the MIME type; the ui maps each to a glyph). `size` is null for folders.
- `special`: only on a folder that is one of the user's standard folders from
  `~/.config/user-dirs.dirs` (`desktop download templates publicshare documents music
  pictures videos projects`, the key lowercased, any other key as written), wherever the row
  appears (folder, recents, search). A key whose path is `$HOME` is disabled and never
  marked. The ui draws the matching folder glyph. In `files.folder` rows for `$HOME` sorted
  by plain `name` (ascending), the special folders come first, in name order; any other
  `ORDER` sorts as for every folder.
- `matches`: the file passes FILTER (folders always do; under `folders` only folders do).
  Rows that don't are dimmed and can't be chosen, never hidden.
- `image`: a JPEG, PNG, WebP, GIF or BMP under 64 MB: the ui may decode the file itself.
- `thumb`: a fresh thumbnail from the shared cache (`user_cache()/thumbnails/SIZE/`
  `md5(file URI).png`, newer than the file; SIZE tried in the order `large`, `x-large`,
  `xx-large`, `normal`), looked up for image, video and pdf kinds only.
  Core never writes thumbnails in v1.
- `browsable`: a regular file (not a link) whose type is a multi-file archive, so its path
  can be opened as a folder (`files.place` below). False inside archives.
- `textual`: the type is `text/*` or inherits from one (logs, configs, scripts, JSON, XML,
  CSV, source, any unknown `text/*`), and isn't an image, video, audio or PDF type. Said by
  name only; `files.details` checks the contents.
- Names that aren't valid UTF-8 are listed: `name` is the shown name (U+FFFD for each broken
  byte), `id` and `path` carry the exact bytes, and `image` is false (Qt opens files by text path).
- `where` only in recents and search rows: the parent folder, `~` for home.

**Topics**

- State family `files.places/MODE` (`MODE`: `open|save|folder`): `{sections: [{kind, title,
  places: [{id, name, path|null, glyph, removable: bool, home: bool}]}]}`. `kind` is
  `recent|places|pinned|devices`: the ui finds sections by `kind`; `title` is for display only.
  `home` is true only on the Home row. `glyph` is a word: `recent home
  desktop documents downloads music pictures videos templates public folder drive network
  phone`. Sections in order, each left out while empty except Pinned: recent (save and folder
  only: the 5 newest folders picks were answered in that still exist), places (Recents only for
  `open`; Home, then Desktop, Documents and Downloads from `user-dirs.dirs` when they exist and
  aren't Home; Music, Pictures, Videos and the others are reached by pinning), pinned (`~/.config/gtk-3.0/bookmarks`,
  `file://` lines only, in file order; label after the space, else the folder name; missing
  folders left out; always sent, empty or not), devices (mounted drives under
  `/run/media/$USER/` and gvfs mounts under `$XDG_RUNTIME_DIR/gvfs/`, named from the gvfs
  folder name: `smb-share:server=S,share=X` → "X on S", `mtp:host=H` → H with underscores as
  spaces). Read when the family opens; the bookmarks file and the two mount folders are
  watched while it is followed (a mount folder that doesn't exist yet is waited for through its
  nearest existing parent, as is a followed folder that is deleted or not made yet).
- `files.templates/all` *(state)*: `{templates: [{name, path}]}`, the files in the user's templates
  folder (`XDG_TEMPLATES_DIR` from `user-dirs.dirs`; none when unset or `$HOME`) that a new
  file can start from: regular files (links followed), not hidden, not in subfolders, `name`
  without its extension (the whole file name when two would read the same), natural name
  order. Watched while followed, waited for while missing; on a mount that can stall it is read
  once per follow through a helper and not watched. A new file from one takes its name,
  contents and permissions.
- `files.choices/all` *(state)*: `{order, hidden: bool, preview: bool}`, the choices a new explorer
  window starts with. The explorer opens no window before it has them, so its first
  `files.folder` topic already names the remembered order; open windows don't follow it.
- State family `files.place/PATH`: `{path, name, crumbs: [{name, path}], exists, readable,
  writable, trash: "home"|"drive"|"none", free: int|null, total: int|null, live: bool, view: "list"|"grid"|"columns", loading, count,
  truncated: bool, error: null|"missing"|"denied"|"failed", archive}`. `crumbs` start at `~`
  for paths under home, else `/`. `view` is the remembered one (default list). `trash` says
  where a trashed file would go (files/CONTEXT.md). `free` and `total` are the bytes available
  to the user and the size of the file system holding PATH (`statvfs`), null when it can't be
  read; measured with each read of the folder and each coalesced change, never on a timer.
  `live` is false when the folder isn't watched: it is on a mount read by a helper (fuse,
  gvfs, network), or its watch was refused for another reason than not existing (the inotify
  watch limit used up, no permission); its rows stay as first read. A flip is republished.
- Archives browse as folders: PATH may continue below an archive file (`/a/b.zip/dir`; the
  archive is the first regular file on the path whose type is a multi-file archive). Then
  `archive` is `{path, format: string|null, writable: bool, loading: bool, fraction:
  float|null, encrypted: bool, skipped: int, error: null|"unreadable"|"encrypted"|"missing"}`
  (null outside archives; `archive.writable` true once read for zip, 7z and tar, plain or
  with gzip, bzip2, xz, zstd, lz4, lzip, lzma or compress), `writable`
  false, `trash` `none`, `free`/`total` null. Rows inside
  have the same shape (`link` true for symlink entries, `thumb` null). The index is read in a
  helper process when the first folder inside the archive is followed and dropped with the
  last (files/archive/CONTEXT.md); while it reads, `loading` is true with `fraction`, and
  the rows read so far are already listed (they grow as the read goes on; a folder not met
  yet has no rows until it is, and is `missing` only once the read is done).
- `files.unpack {path}` → `{path}`: copies one entry of an archive to a read-only file under
  `$XDG_RUNTIME_DIR/mars/files/archives/` (entries over 64 MiB, of unknown size, or that
  unpack past 64 MiB: `$XDG_CACHE_HOME/mars/files/archives/`; a dev or test core: its `--dir`), for opening in
  an app, previews and Quick Look. An encrypted entry waits on a `files.archive_password` prompt
  and answers once it opens (`encrypted` when the prompt is canceled or the archive closes);
  `bomb` when it unpacks to over 1000x the archive. Encrypted 7z needs the `7z` tool.
  `{path, preview: true}` (previews) refuses an entry past 64 MB with `too_big`, the same
  bound as `image` (not kept across a password prompt). A refused or failed unpack leaves no
  partial file, and the path answered is always a whole file. A path whose inner part has an
  empty, `.` or `..` part is `not_found`.
- List family `files.folder/ORDER/HIDDEN/FILTER/PATH`: the folder's rows, sorted. One
  snapshot, then list diffs from inotify (`dir_changes()` plus `ATTRIB`), coalesced for
  150 ms. A first read publishes its rows in parts (the first within 150 ms or 256 entries),
  each part placed in sort order; `loading` stays true in `files.place` until the last part, and
  `count` grows with each. A re-read of a listed folder keeps the old rows until it is done.
  A local folder left less than 120 s ago (up to 5 such, 20,000 rows) shows its last rows at
  once, then is read again as a re-read.
  A folder followed less than 70 ms after another new one waits 70 ms before its read starts, so
  one passed through (a held arrow key in columns) is never read. One read
  runs per folder at a time: changes during it wait and are read when it lands. At most
  100,000 rows (`truncated`). A watch exists per PATH while any of the two families on it is
  followed, so the columns view watches each visible column and nothing else. Folders on
  `fuse.*`, gvfs and network mounts are read by a helper process instead and get no watch
  (their rows refresh on the next follow); one silent for 2 s answers `error: "failed"`.
- List family `files.recent/FILTER`: the 60 newest files (not folders) in the user dirs
  (Desktop, Downloads, Documents, Pictures, Videos, Music, top level) and one level below
  Pictures and Videos (Screenshots, Recordings…), newest first; extra field `fresh: bool` on
  at most the first 6 rows that match and are under 24 h old (the "Just now" strip). Read once
  per follow, not watched. Also the newest files on each mounted drive and gvfs mount from
  `files.places` (its top level and one level below, 200 entries per folder read at most):
  local folders first in the snapshot; each device's rows join as list diffs when its scan
  ends, with a 3 s limit per device. A scan that hit the limit ends the list with a row
  `{id: "", partial: true}`. Device scans run concurrently in `spawn_blocking` and are dropped
  with the follow.
- List family `files.search/FILTER/PATH/QUERY` (PATH is the folder to search, one encoded
  segment as in `files.folder`): the 1,000 rows at most whose names match QUERY closest, folders first then by
  modified, those in caches (`node_modules`, a folder with `CACHEDIR.TAG`) after all others. Core walks PATH's tree once and answers every query on it from the names: local disks
  only (no network share, removable drive or `/proc` below PATH), no symlinked folders followed,
  no hidden folders unless hidden files are shown (`files.hidden` searches the open topics again). Rows join as list diffs while it walks; a last
  `{id: "", walking: true}` row says it is still walking, `{id: "", capped: true}` that it stopped
  when the names took an eighth of the free memory (1 GiB at most), `{id: "", closest: 1000}` that more names matched than the rows it has. `files.search/FILTER/PATH`, with no query, starts the walk ahead of the
  first letter and has no rows. The walk stops 2 s after the last search topic is dropped. QUERY
  is trimmed by the ui; a new query is a new topic (the ui waits 50 ms after the last key).
- List family `files.renaming/ID` and state family `files.renaming_state/ID` (ID: a token the
  ui picks, e.g. its window token and a counter): the preview of renaming many items at once,
  set by `files.renaming_set` below. They exist while followed; nothing is read before a
  rule arrives, and the session (its work and detail cache) goes once neither is followed.
  Rows, in the order the items were given (a chosen path that is gone has none; with
  `inside`, each folder's contents follow it, depth first, by name):
  ```
  {id: path, path, where: "" | "Receipts/2024/" (inside items: their folder from the chosen
   folder's parent), kind: file|folder|link, mime, name, new_name, changed: bool,
   bad: s|null, warns: [s], note: s|null}
  ```
  State: `{ready, revision: n, items, changed, bad, error: s|null, inside: n|null, capped: bool,
  examples: {KEY: s}, have: {KEY: n}}`. `revision` names the finished preview the rows show
  (set with `ready: true`, new for every rule); `fileops.rename_many` runs it. Every row is listed from the first publish; while `ready` is
  false a row not named yet shows `new_name` = `name`. `inside` counts what `inside` added
  (null when it is off; it grows while the folders are walked). `capped`: past 10,000 added
  items, the walk stopped and the run is refused. `error`: "Names inside an archive are
  changed one at a time" (a path through an archive file; no rows) or "That pattern isn't
  valid: ..." (a `regex` find that doesn't compile; every row unchanged). KEY is a piece kind
  (`name number taken modified folder camera picture_size artist album title track`);
  `examples` holds the first non-empty value of each, for pieces in the rule over all items,
  for the rest over the first 8 items that can have it (photos for `taken`, `camera`,
  `picture_size`; songs for the tags); `have` counts the items with a value, for the rule's
  pieces only. `name` and `new_name` are for display: bytes in a name that aren't text show
  as U+FFFD, and the run keeps them as they were. `bad`, `warns` and `note` are sentences for display; any `bad` row refuses the
  run. Bad: empty, `.`/`..`, `/` or NUL, over 255 bytes, characters a vfat/exfat/NTFS drive
  can't hold (`" * : < > ? \ |`, control characters, a trailing dot or space), two rows
  ending on one name in a folder, a name already in the folder outside the batch (both
  compared without case on vfat and exfat). Warns: becomes hidden, a space at either end, a
  name Windows keeps for a device (`CON`, `nul.txt`, `COM1`...) on such a drive, the
  extension changes or goes (`change: both`), a missing detail ("No camera for this file"), "No date taken, used date modified". Notes: "Folders
  have no extension" (`change: extension`), "Nothing to name it from" (every piece missing).

**Commands** (rows marked *acts* answer `denied` in observe mode)

- `files.pick {mode: open|save|folder|save_many, app: {id?, name?, icon?}, key?, pick?: s,
  title, accept?, multiple?, filters?: [{name, patterns: [{glob}|{mime}]}], filter?: i,
  folder?, name?, file?, names?: [s], choices?: [[id, label, [[id, label]], default]]}` →
  `{paths: [s], filter: i|null, choices: [[id, value]]}`; `canceled` when cancelled; bad args
  `bad_request`. `app` with a `name` is shown as given;
  else the name and icon come from `id`'s desktop entry (no `id`: the class of `hypr.active`),
  else the id, else "An app". `accept` loses its mnemonic underscores (`__` is a literal
  `_`); the prompt row's `accept` is always set, defaulting to Open / Save / Select by mode;
  `unavailable` when no ui came. Never times out. Not acting: it opens a window and changes
  nothing. `pick` is a token the caller chooses, unique among open picks (the portal sends its
  Request handle; in-shell callers leave it out). `choices` (the portal's a(ssa(ss)s); no
  options is a check, valued `"true"`/`"false"`) answer as `[[id, value]]`: one pair per given
  choice in its order, the ui's value when the answer carries one the choice takes, else the
  initial value (the given default when it is one of the options, else the first option, or
  `"false"` for a check). Ids it didn't give are dropped. The portal keeps at most 16
  choices of 64 options each, labels cut at 200 characters, and drops a choice or option with an
  empty id or an id already given. `save_many`'s
  `paths` are the chosen folder joined with each of `names`; an empty `names` or a name with
  a `problem` (`/`, NUL, `.`, `..`, too long) is `bad_request` before any prompt. The first folder shown: `file`'s
  folder, `folder`, the app's remembered folder, Downloads (open) / Documents (save), Home.
  When no ui is there (`ui.shown`'s ui flag false) for 10 s, every waiting pick answers
  `unavailable`.
- `files.pick_cancel {pick}` → `{}`: ends the pick that named that token, which answers
  `canceled` (the portal's Request.Close). Unknown token: `{}` (it already ended).
- `files.check_name {folder, name, original?}` → `{exists, is_folder, problem:
  null|"empty"|"slash"|"dot"|"too_long", extension: null|{was, now}, writable}`. `extension` is
  set when `name`'s extension differs from `original`'s ("" for none; a compressed tar's is the
  pair, `tar.gz`); the ui words it. `exists` is lstat (a dangling link exists); `is_folder`
  follows a link; `writable`: `folder` is a folder this user can make files in.
- `files.resolve {text, under?}` (the path box: `~/…` or `/…`) → `{folder: path|null, rest, target:
  path|null, target_is_folder, folders: [{name, path}], address: s|null}`: the deepest existing folder, the
  unmatched rest, an exact case-insensitive match for the whole text, and up to 6 folders in `folder` starting
  with `rest` (case-insensitive, hidden ones only when `rest` starts with a dot). `text` is
  what the user typed or sees: a part holding U+FFFD stands for the one entry shown that way (a
  name that isn't UTF-8). A shown or case-insensitive name two entries share picks neither: the
  answer stops at the folder holding them (`target` null) and suggests both. `under` (an exact
  path, e.g. a picked suggestion) makes `text` relative to it, so a pick is never re-read from
  its shown form. Only a first part that is exactly `~` means home (`~notes` is a name, so
  without `under` it is no path: `folder` null; a text that starts with a share scheme,
  `sftp://` and the others of `drives.connect`, comes back trimmed in `address`, else it is null). `..` and `.` fold lexically (`..` never above
  `/`), so `folder` and `target` never hold them.
- `files.details {path}` → `{kind_text, mime, kind, textual: bool, size, modified, items:
  int|null, items_more: bool, width?, height?, animated?, photo?}`. `kind_text` is the `<comment>` of
  `/usr/share/mime/TYPE/SUB.xml` (no `xml:lang`). `items` counts a folder's entries up to
  10,000. `width`/`height` from a PNG or JPEG header; `animated` (images only) when a GIF,
  WebP or PNG header says it has frames. `photo` (images
  with EXIF: JPEG, HEIF, PNG, WebP, TIFF and TIFF-based RAW) holds what is there of `{taken:
  "YYYY-MM-DDTHH:MM:SS" (the camera's clock, no zone), camera, lens, aperture (f-number),
  shutter (seconds), iso, focal (mm), orientation (EXIF 1-8)}`; missing when none is. For a `textual` row and a file of no known type, the
  first 32 KiB are read: text (UTF-8, no NUL) keeps `textual` (an unknown type becomes
  `text/plain`); anything else is typed by its contents through shared-mime-info's `magic`
  (`mime`, `kind`, `kind_text` follow it, so a video named `.log` is `kind` video).
- `files.peek {path, whole?: bool}` → `{text, more: bool, markdown: bool}`: the start of a
  `textual` file or one of no known type, cut at a character boundary: 16 KiB, or 256 KiB with
  `whole` (Quick Look); reads only those bytes. `more` when the file goes on. `markdown` when
  the name says `text/markdown`; then `text` is that start as HTML (pulldown-cmark: CommonMark
  with tables, strikethrough and task lists) with raw HTML left out and pictures shown as their
  alt text, so nothing in it loads from anywhere. `failed` for anything else and for contents
  that aren't text.
- `files.page {path}` → `{picture}`: a PNG of a PDF's first page, longest side 1024 px, made by
  `pdftoppm` (10 s limit) into `$XDG_CACHE_HOME/mars/files/pages/MD5(uri).png` and reused while
  newer than the PDF. A newer `files.page` from the same client ends an earlier one still
  being made (`canceled`, its `pdftoppm` killed). mars-cleanup's job `pdf-pages` bounds the
  folder. `bad_request` for anything but a PDF.
- `files.rename {path, name}` *acts* → `{path}`. `renameat2(RENAME_NOREPLACE)`; `exists`
  when the name is taken by another entry. The entry's own name answers `{path}` (`failed`
  if it is gone); a case-only change on a case-insensitive file system (vfat, exfat,
  casefold) goes through a hidden `.mars-rename-N` sibling and answers `{path}` (`failed`
  naming that hidden path if the entry can't be put back after a refused second step).
  `bad_request` for a `problem` as above; a file system without NOREPLACE (some FUSE mounts)
  answers `failed` "This place can't rename without risking another file" rather than racing
  a check.
- `files.rename` acts on the entry a path names: a trailing `/` is dropped (a symlink is never
  followed), and a path ending in `..` or `/` alone is `bad_request`.
- `files.renaming_set {id, paths: [s], rule: RULE}` → `{}`: replaces the selection and rule of
  preview ID; work for the previous rule stops. Not acting. A rule of the wrong shape (or
  `digits` outside 1-9) is `bad_request`. The ui sends it 150 ms after the last change.
  ```
  RULE = {pieces: [PIECE], case?: keep|lower|upper|title|sentence, change?: name|extension|both,
          inside?: bool, per_folder?: bool, hidden?: bool}
  PIECE = {text: s}
        | {piece: name, find?: s, replace?: s, match_case?: bool, every?: bool (true), regex?: bool}
        | {piece: number, start?: i (1), step?: i (1), digits?: 1..9 (2)}
        | {piece: taken|modified, format?: day|day_time|compact|long}
        | {piece: folder|camera|picture_size|artist|album|title|track}
  ```
  The new name is the pieces joined, then `case` (`title`: a capital after a space, `_`, `-`
  or `(`; `sentence`: the first letter). `change` says what the joined text replaces: the name
  without its extension (default; `.tar.gz` and the like are one extension, a leading dot is
  none), the extension, or the whole name; folders have no extension. `name` is that old part
  after its find/replace (plain or regex with `$1`; case-insensitive unless `match_case`; every
  match unless `every` is false). `number` is `start + index * step`, zero-padded; the index
  counts the rows that take part, restarting in each folder with `per_folder`. Dates: `day`
  2026-10-03, `day_time` 2026-10-03 09.14.22, `compact` 20261003_091422, `long` 3 Oct 2026;
  `taken` is the photo's EXIF DateTimeOriginal (the camera's clock), else the modified time
  with a warning; `modified` is local time. `folder` is the item's folder name; `camera` as
  `files.details`; `picture_size` "4080×3072" as shown (EXIF, else the PNG/JPEG header);
  `artist`, `album`, `title`, `track` (two digits) from the song's tags. A missing detail, or
  a piece that comes out empty, drops with the typed spaces, `–`, `-`, `_` and `,` beside it;
  spaces typed at either end of the name go; the old name's own text is never trimmed. If a
  detail is missing and nothing is left, the item keeps its name. Details are read only for pieces the rule
  uses, off the module task, once per file (path, mtime, size) per session. `inside` adds
  everything inside the chosen folders (links never followed, no other mounts, hidden entries
  only with `hidden`).
- Trash, delete, new folder and undo are `fileops` verbs (3.1s) for the picker too.
- `files.pin {path, label?}` / `files.unpin {path}` *acts* → `{}`.
- `files.view {path, view}` (fire-and-forget, latest per path), `files.order {by: "picker"|"explorer",
  order}` (latest per `by`; each keeps its own order), `files.hidden {shown: bool}` (one switch for
  both), `files.preview {shown: bool}` (the explorer's preview pane): remembered choices, in
  `$XDG_STATE_HOME/mars/picker.json`. A file that doesn't parse becomes `picker.json.broken`; one
  that can't be read is never written over, and choices then last until core ends.

**Prompt rows** (2.9): kind `files.pick`, fields: `mode, app: {name, icon}, title, accept,
multiple, filters: [{name}], filter, choices: [{id, label, options: [{id, label}], value}],
folder, name, names, order, hidden, width, height`. `choices` is `[]` when the caller gave none;
`value` is the initial value (above), `options` empty for a check.
`order` (the picker's own) and `hidden` are the remembered choices, so the ui can name its first `files.folder`
topic. Answered with `prompt.answer {id, paths, filter?, choices?, folder, width, height,
replace?, name?}` (`paths` absolute; save: the folder, with `name` the typed name as plain
text, never %-decoded, that core joins to it; folder modes: the folder) or
`prompt.cancel {id, folder?, width?, height?}`. Core checks an answer before ending the pick
and, when it fails, the row stays and the code says why (`detail.path` is the path it is about;
the ui words each one, `msg` is for logs): `missing`, `is_folder` (open: a folder), `filtered`
(open: outside the chosen filter), `not_folder` (folder modes), `one_only` (several paths where
one is allowed), `read_only` (save: the folder takes no files), `name_problem` (`detail.problem`,
as `files.check_name`), `timeout`; a path that isn't absolute is `bad_request`. A save path that
already exists (save: the path; save_many: each joined `folder/name`) needs `replace: true` (the
ui sets it only after the user said Replace), else `exists` with `detail.names` (the taken
names, in `names` order); a save path that is a folder, or a link to one, is `folder_clash`
with `detail.names` either way. One pick shows at a time; later ones wait in the list.

**Events**: none.

### 3.1m `activity`

What runs and what it costs (Settings > Activity). Sampled once a second only while some
client follows `activity`; nothing runs otherwise. Which rows exist (and their processes) is
looked at again every 3 s and after each command. activity/CONTEXT.md has where each number
comes from.

- State `activity {summary, energy, groups, kept_busy}`:
  - `summary`: `cpu {model, cores, threads, percent}`, `memory {total_bytes, used_bytes}`
    (used = total - available), `gpu {name, busy_percent, memory_bytes}`, `npu {name}?`,
    `disk {total_bytes, used_bytes}` (the root filesystem; used = total - what a person can still fill,
    so what the disk keeps back counts as used, as in About), `battery {percent,
    health_percent, cycles, charging}?`, `screen {name, width, height, refresh_hz}?` (the
    built-in panel, else the first). `percent` and `busy_percent` are of the whole machine.
  - `energy`: the energy estimate's own object (`measured`, `total_w`, `package_w`, `rest_w`,
    `idle_w`, `hours_left`, `hours_to_full`, `meters`, `fit_error_w`; any `*_w` may be null).
    `hours_left` is set only while discharging, `hours_to_full` only while charging (to the
    charge limit when one is set); each is null otherwise. `meters` lists what this machine has
    (`package`, `battery`); `measured` says whether this tick had a reading.
  - `groups`: `[{id: "mars" | "apps" | "system", rows: [Row]}]`, rows unsorted.
  - `kept_busy`: `{id, seconds}` of the app row that is the busiest of all and has used a whole
    CPU thread or more for at least 20 s, else null. `seconds` is the work seen since somebody
    started looking, without its pauses, so never more than the real time.
- Row `{id, kind: "feature" | "core" | "shell" | "app" | "system", name, glyph, icon, page?,
  cpu_percent, memory_bytes, gpu_percent, gpu_memory_bytes, energy_w?, energy_level: "none" |
  "low" | "medium" | "high", energy_since_open_percent, state: "on" | "off" | "always",
  pending: "starting" | "stopping" | "quitting" | "restarting" | null, switchable,
  requires: [id], actions: ["quit" | "force_quit" | "restart"], counted_in: "core" | null,
  detail: s | null, children}`. `pending` is set from a command's start until its unit or app
  settles (running, or gone; at most 10 s; a restart shows 2 s). `counted_in: "core"`: a feature
  with no slice of its own (Focus boost), whose work is Mars core's. `detail`: a short status
  line from other topics core holds, else null: devices "1 phone connected" / "1 tablet
  connected" / "N devices connected" (null with none linked), vpn "Connected" / "Not
  connected", camera "In use" / "Not in use", dictation "Listening" / "Transcribing" (null
  otherwise), inbox "N accounts" ("1 account"), depth "Connection needed" (`depth.model`
  `offline`, null otherwise).
  CPU: mean of the last 3 s, exactly 0 on a tick with no work. GPU (also `summary.gpu`):
  read every 3 s, the mean over those 3 s, held between reads, 0 once a read finds no work.
  Memory: private memory (anon + kernel), not file cache, read every 3 s. Ids: a feature's catalog id, `core`, `shell`,
  `app/<name>`, `desktop`, `sound`, `portals`, `background`, `system/<unit>`, and each
  installed extension's `surface` (`ext.ID`, 3.25i): a feature row with glyph `extensions`,
  page `extensions`, its `on` from the `ext` topic, counted from that row's `slice`.
- Child `{id, kind: "account" | "window" | "process", name, cpu_percent, memory_bytes,
  gpu_percent, gpu_memory_bytes, energy_w, state, pending, switchable, address?}`. A child's
  `energy_w` is its row's split by CPU and GPU time; null for windows (their work can't be told
  apart from the app's other windows).: a feature's accounts (`inbox/<name>`, running or
  off), an app's windows (`address`; no usage of their own) and its processes over 1% CPU or
  100 MB (`process/<pid>`; read every 3 s, CPU and GPU the mean over those 3 s).
- Commands, all acting:
  - `activity.feature {id, on: b, with_dependents?: b}` → `{off: [id], on: [id]}`, what was
    switched in order. `id` is a feature or `feature/instance`. Writes `[features] off` in
    settings.toml, then disables and stops (or enables and starts) the feature's units, stops
    its slice or runs its `start` commands, and idles its core modules. Turning on also turns on
    the features it requires. Turning off a feature others require is `required` with
    `detail.dependents` unless `with_dependents`; then those go off first. `bad_request` for a
    feature without a switch, `not_found` for one not in the catalog, `unavailable` for turning
    on an account of a feature that is off.
    An extension's id is `ext.switch` (3.25i) and answers as that does; requires and
    dependents don't apply.
  - `activity.quit {id}` → `{closed: n}`: closes each window of the app through Hyprland.
  - `activity.force_quit {id}` → `{}`: SIGKILL to every process of the app's units.
  - `activity.close_window {address}` → `{}`.
  - `activity.restart {id}` → `{}`: restarts the row's units; only rows whose `actions` have
    `restart` (Sound, Portals), else `bad_request`.

### 3.1n `trash`

The Trash view: every trash the user has (home, and each connected drive's, including one left on a FUSE or network mount, which takes nothing new), as file rows.
Read only; restore, empty and delete forever are `fileops` jobs (`fileops.restore`,
`fileops.purge`, 3.1s). Nothing runs while no `trash.*` topic is followed. trash/CONTEXT.md has the
facts behind it.

**Topics**
- `trash.items/ORDER` *(list)*, `ORDER` as `files.folder` (`name|modified|size|kind`) plus
  `deleted`, each with `-desc`; the view uses `deleted-desc`. `deleted` orders by date with
  unknown dates first (last with `-desc`), ties by name; the other orders put folders first.
  Rows are 3.1l file rows (`matches` always true), with:
  ```
  {id: path, path: "<trash>/files/NAME", name: original name, original: path|null,
   original_folder: "~/Documents"|"/run/media/me/Stick/docs"|null, deleted: ts|null,
   drive: "Stick"|null, orphan: bool, trash: "<trash>", trash_name: NAME,
   device: int, inode: int, born: [seconds, nanoseconds]|null}
  ```
  `id`/`path` are the trashed file's real path (unique across trashes), so `files.details`,
  `files.peek`, `files.page` and `files.folder` (browsing into a trashed folder, read only)
  work on it. `name` is the original's last component (`NAME` may be `a.txt.2`). `orphan`: an
  entry with no readable info file (no `original`, no `deleted`). `original: null` also when
  the info file's path is unsafe (outside its drive). `trash`, `trash_name`, `device`,
  `inode`, `born` (birth time; null where the file system has none) are for restore and
  purge, passed back as they came. Items of a drive that is not connected are not listed.
- `trash.summary/all` *(state)*:
  `{count, empty: bool, trashes: [{top: path|null, path, count}], truncated: bool,
  unavailable: [top|null]}`. `top` is null for the home trash; `unavailable` lists tops whose
  read passed 2 s. `count` is the names in each trash's `files/`: with no `trash.items` topic
  open, only those names are read (no info files). Every name is listed: `id`, `path`,
  `original`, `trash` and `trash_name` are exact (INTERFACE "Paths"), `name` is shown.

No commands.

### 3.1o `handlers`

Which apps open a type, opening files with them, and the user's default per type. Every
command reads the mimeapps.list files, the MIME database and `installed_apps()` fresh; commands
that write a list (`open` with `remember`, `set_default`, `set_role`) run one at a time, from
reading to the last file written. handlers/CONTEXT.md has the lookup order and its sources.

`app = {id, name, icon, terminal: b}`, `id` the desktop id (`org.gnome.TextEditor.desktop`).
Offered apps take files (`%f %F %u %U` in Exec) and are shown in this desktop (not NoDisplay,
OnlyShowIn/NotShowIn), except a NoDisplay app the user named as default or added one.

- `handlers.list {mime}` → `{mime, default: app|null, recommended: [app], related: [app],
  apps_stamp: s}`. `apps_stamp` names the current `handlers.all` answer (a hash of it): a client
  keeps that list and asks again only when the stamp moves.
  `mime` is the type the answer is for: a type that would run (`.desktop` entries, scripts,
  executables) answers for its first text type (`application/x-desktop` → `text/plain`); one
  with no text type (an ELF executable) answers `default: null`. `related` are apps for its
  parent types (`text/x-python` → `text/plain`).
- `handlers.all {}` → `{stamp: s, apps: [app]}`: every offered app, by name, for "Other app…".
- `handlers.open {paths: [s], app?: id, token?, remember?: b, order?}` *acts* → `{launched: [{app,
  count}]}`. Without `app` each path opens with its type's default (as `list` answers), grouped
  per app; types without one fail the whole call with `no_app`, `detail: {mimes: [s]}`.
  A path whose type has no app but a suggested one (office types, EPUB; handlers/CONTEXT.md)
  raises the `open.install` prompt (2.9) when a ui is connected: the other
  paths open, and the answer is `{launched, offered: "APP_ID"}`. A path with neither an app nor a
  suggestion fails the call with `no_app` and nothing opens. `without_offer: true` turns that
  off (the call fails with `no_app` as before); `app` set never offers.
  `remember` (only with `app`) puts the app first in `[Added Associations]` for the paths'
  types. Starts it as `spawn.app {desktop_id: ID, files: PATHS}` does (core expands the field codes). `phone://` paths are
  `bad_request` for now; a missing path is `not_found`. Paths whose app is the viewer
  (`com.marslinux.viewer.desktop`) go to it as `viewer.show {paths, order, token}` instead of a
  new process: `order` is the opening window's `files.folder` ORDER, which an exec line can't carry.
- `handlers.new_window {mime, token?}` *acts* → `{app}`. Starts the type's default (as `list`
  answers) as `spawn.app` does, with its first `new-…window` action when it has one (SUPER+B,
  SUPER+F). No default → `no_app`.
- `handlers.set_default {mime, app}` *acts* → `{}`. Writes `$XDG_CONFIG_HOME/mimeapps.list`
  (and a `{desktop}-mimeapps.list` there that sets the same type); every line of the type, under
  any alias, becomes one; system files are never touched. Unknown app → `not_found`; an app that takes no files → `bad_request`.
- Topic `handlers.defaults` (state, Settings > Apps): `{roles: [{role, app: app|null, choices:
  [app], elsewhere: [{app, count}]}]}`, roles in page order: `browser` (main type
  `x-scheme-handler/http`; also `https`, `text/html`, `application/xhtml+xml`), `mail`
  (`x-scheme-handler/mailto`), `files` (`inode/directory`), `terminal`, `text` (`text/plain`;
  also every text type an installed app declares that no other role covers), `images`, `video`,
  `music` (`image/png`, `video/mp4`, `audio/mpeg`; also the rest of `image/*`, `video/*`,
  `audio/*`), `pdf` (`application/pdf`). `app` is the main type's default (as `list` answers);
  `elsewhere` the other apps that are the default for the role's other types (for `text` all of
  them, otherwise those `app` declares; not an app only a system level's `[Default
  Applications]` names), most types first: empty when the role is all one app.
  `choices`, by name: apps declaring the main type and apps of the role's category
  (`WebBrowser`, `Email`, `FileManager`, `TextEditor`), offered as in `list`, taking URIs
  (`%u %U`) for `browser` and `mail`, plus `app` itself; empty means none is installed.
  `terminal`: `app` is what `xdg-terminal-exec --print-id` picks (null when it isn't installed;
  `installed: false` when the entry it names isn't),
  even when it isn't among `choices` (every shown `TerminalEmulator` entry); `elsewhere` empty.
  Published while someone follows it: at once after each of the module's own writes
  (`set_default`, `set_role`, `open` with `remember`), and once a mimeapps list or
  `xdg-terminals.list` in `$XDG_CONFIG_HOME` or a `.desktop` file changes, after 150 ms of quiet
  (1 s at most into a burst; inotify, nothing watched while nobody follows), so a browser's own
  "make default" shows at once.
- `handlers.set_role {role, app}` *acts* → `{}`. `app` must be one of the role's `choices`
  (else `bad_request`; unknown app `not_found`). Writes, as `set_default` does in one write, the
  main type and each other type of the role the app declares whose default is the role's
  current app, implied (no `[Default Applications]` line names its default) or none; a type
  someone gave a third app by name in `$XDG_CONFIG_HOME`'s lists stays (one a system level names
  moves). A type the app already opens without the user's lists naming it first is written too. `text` also moves every type the current app held,
  declared or not (any editor opens any text). Picking the role's current app again ("use it for
  all") also takes the types third apps hold by name (for `text` every type of the role).
  `terminal`: the app (with its `new-…window` action when it has one) goes first in
  `$XDG_CONFIG_HOME/xdg-terminals.list` (and a `{desktop}-xdg-terminals.list` there), its other
  lines kept; not a `TerminalEmulator` → `not_found`. Unknown role → `bad_request`.
- `spawn.open {uri, without_offer?: b}` (3.0) asks the same lookup for one path or URI: a file's type, or
  `x-scheme-handler/SCHEME` for a link; the default it answers is the app that opens it.

### 3.1o2 `startup` (Settings > Apps, Open at login)

The XDG autostart entries the session starts (modules/startup/CONTEXT.md: the generator's
rules, environment and timing). Nothing is watched while no one follows `startup.entries`.
After each change core reloads the user manager so its generator runs again (one reload at a
time; changes during one share the next); the change takes effect at the next login, and
nothing starts or stops now.

`entry = {id, name, icon: s|null, on: b, origin: "system"|"app"|"you", installed: b,
removable: b, app: s|null}`. `id` is the file name (`discord.desktop`). `origin`: `you` added it here, `system`
a config dir (`/etc/xdg/autostart`) has it, `app` the app wrote it. `installed` false: its
program is gone, or for a `you` entry its desktop id is (user folder only; such an entry is off).
`removable`: `you` or not installed. `app`: the installed app's desktop id, by the entry's file name
(or its link's target), else by the program it runs when the entry's command has every plain word of
the app's own too (so `env` or `xdg-open` alone names nobody); one app can have several entries. A user file over a system entry is `installed` when either
would run.

- Topic `startup.entries` (state, Settings > Apps): `{entries: [entry]}` by name: entries that
  start at login or that the user switched off; entries the session never starts here (other
  desktops, skipped) are not listed. While followed, core watches the user and config dirs'
  `autostart` folders (and their parents, for a folder made later), so an entry an app writes
  shows within about 150 ms.
- `startup.apps {}` → `{apps: [{id, name, icon}]}` by name: installed apps shown in this
  desktop with nothing in the user's autostart folder or the list under their desktop id (an
  entry `foo` counts as `foo.desktop`, a linked entry also as its target's name).
- `startup.set {id, on: b}` *acts* → `{}`. Off writes `Hidden=true` into the user file (a
  `[Desktop Entry]\nHidden=true` stub for a system entry); on removes it (deletes a stub, or a
  user file over a system entry that wouldn't run itself). Already as asked: nothing is written. An id
  not listed is `not_found`, and so is a user file gone before the write (nothing is written);
  on for a not-installed entry `refused`. A linked user file becomes a file of its own (the link's
  target is never written).
- `startup.set_app {app, on: b}` *acts* → `{}`: whether an app starts at login, however many entries
  it has. Off switches off each one that is on; on does nothing while one is on, else switches on the
  one named as the app (or any installed one), else adds one as `startup.add` does. Asked for
  what is already so, it writes nothing.
- `startup.add {app}` *acts* → `{id}`: writes `$XDG_CONFIG_HOME/autostart/APP` that starts the
  app through `mars-app --login APP`. Not an installed, shown app → `not_found`; a file of that
  name already there → `already`.
- `startup.remove {id}` *acts* → `{}`: deletes the user file of a removable entry (writes the
  stub in its place when a config dir has the name, so the entry stays off), else `refused`
  (switch it off instead); not listed → `not_found`.

### 3.1o3 `drivers` (Settings > Drivers)

The full contract (topic shapes, commands, the trial-state files the root side writes) is
modules/drivers/CONTEXT.md. In short: state `drivers` (read and watched only while followed:
`devices`, each with what drives it, its `card` (the words and buttons of what it needs) and its
choices, `online`, `laptop`, and `fixes`, the hardware fixes installed for this machine; kinds
`fingerprint` and `camera` also hold USB/PCI/ACPI devices a driver catalog entry matches, from the
Store's fetched copy or Mars's shipped one, whichever valid one has the higher `serial`; offered
only when its packages are in a configured repo and stock (the installed libfprint's list, or
the entry's stock module bound) doesn't cover the device, and nothing but a card's words while only a
system update brings stock's support; installed, retired only once the repo's stock package
reaches `stock_from`; re-read on the fetched catalog
changing, on pacman's lock going and on usb/pci/acpi uevents and any bind/unbind); state `drivers.trial {trial, off}` (always, one inotify);
`drivers.plan {device, choice}` → the Store's `{plan}` for the packages of that choice
(`store.plan {kind: packages}`), run with `store.run`; `drivers.keep {}` *acts*; `drivers.again {}` *acts*:
a new trial of an NVIDIA driver that went back or was turned off; `drivers.report {}` → `{text}`: the
parts, their drivers and those drivers' kernel warnings, without the user's and the computer's
name, addresses or serial numbers;
`drivers.note_answered {id, key}` answers the trial notice
and the driver offers. A driver offer: `notify.post` once ever per device (from the catalog, an
NVIDIA card or Broadcom Wi-Fi) with a recommended install ("A driver is available for your NAME",
key `mars-drivers-offer-DEVICE_ID`, `default` and `open` open Settings > Drivers), looked for at start, on the fetched catalog changing, after
each pacman transaction and after device changes settle; ids of posts notify answered kept in
`$XDG_STATE_HOME/mars/drivers-offered`. When a driver went back (`off` is `unkept` or
`session_failed`), core says so once per `off` (critical, key `mars-drivers-back`, a click opens
Settings > Drivers; the `at`s said are kept in `$XDG_STATE_HOME/mars/drivers-went-back`).

### 3.1o4a `storage` (Settings > Storage, and the two warnings about disks)

The page is about the disk home is on. A helper process counts while `storage.disk` is followed and is stopped when nobody does; a
page opened again within 2 minutes shows its last full count. After a count it looks at the free space every 5 s and counts again, without telling the
parts on the way, when that moved by 200 MB. `storage.count {}` counts again from nothing (Try Again). What belongs to which row, and what makes it
safe: modules/storage/CONTEXT.md.

- State `storage.disk {total, used, free, low: b, counting: b, counted_bytes, counted_at: s|null, safe_bytes, may_free_less: b, grew: {bytes, since: s, rows:
  [[ID, bytes]]}|null}`, bytes and seconds. `used` is total - free. `safe_bytes` is what removing all safe rows would free now, or less when `may_free_less` (btrfs).
  `{counting: true}` alone before the first numbers, `{failed: true}` when the count couldn't be made. `counted_bytes`: how much of `used` this count has found so far.
  `grew`: the disk filled by a lot since an earlier count, settled when the page opens; its `rows` are empty until the count is whole.
- List `storage.rows [{id, kind: "safe"|"look"|"big"|"rest", bytes, safe_bytes, known: "now"|"before"|"not_yet", used_by: [s],
  items: n, names: [s], asks_first: bool, asked_about: s|null, asked_names: [s]|null, removable: bool, folder?: path}]`, the biggest first (safe rows by `safe_bytes`). While `counting` the rows and their order stay as they
  were when the page opened: those of the last count, or at a first one those whose folder is there, in a fixed order. The first whole count sorts once; later ones on an open page only take rows away or add them at the end. Of a whole count only rows of 1 MB or more (what is smaller is in `rest`). `names`: the 3 biggest
  things of `project_downloads`, `coding_tools` and `ai_models`, and what is known to be in `rest`. `folder` is what Files opens. The rows come before the `storage.disk` they belong to. When all are `now` their `bytes` add up to `used`. `before`: the last count's
  number, until this count has its own. `safe_bytes` and `items` are the last count's too. While `counting`, `safe_bytes` doesn't know yet which files programs have open: act on it only after. `safe_bytes` is less than `bytes` where a program uses a part (`used_by`), or
  files are shared with something that stays. `removable`: `storage.remove` takes the row. `asks_first`: only with `confirmed: asked_about`, as the disk doesn't note when files are read, so nobody knows whether an old build is still run. `asked_names`: every project that would lose its build, a name that isn't the only one of its kind as `~/PATH`.
- State `storage.drive {parts: [{kind: "start_up"|"windows"|"mars"|"other"|"unused", bytes}], health: {state: "good"|"may_be_failing"|"failing",
  worn?: percent, errors?: n}|null}`: the drive home is on, read each time somebody starts to follow it. `parts` only when Windows is on that drive too.
  `health` null when the drive says nothing about it.
- List `storage.inside/ID [{id, name, bytes, at?: s, path?, on_another_drive?: b}]`: the 8 biggest things of a row, by size; for `look` rows up to 100. `at` is when a
  game was last played or a file last changed. `on_another_drive`: a game that isn't in the row's sum.
- `storage.remove {row, confirmed?: asked_about}` *acts* → `{}`: removes what is safe in that row, for `old_builds`, `project_downloads`, `shaders`, `browser_caches`
  and `compiler_cache`. Only folders the last whole count saw, and only if the rule still holds now. No path is taken from the caller.
  `bad_request`: another row (the Trash goes through `fileops.purge`). `unavailable`: no whole count yet, nothing safe in the row, or `confirmed` isn't what the row's `asked_about` says now: it stands for the folders the question was about. Rows asked for meanwhile wait their turn, and the
  work goes on when the page closes. `app_downloads` too, by the Store's root helper: polkit asks for the password, and it doesn't wait in the row of
  the others or hold up a count. A password nobody typed just ends it.
- List `storage.removing [{id: ID, state: "waiting"|"removing"|"stayed"|"failed", of_others?: n, failed?: n, why?: "busy"|"needs_repair"|"not_trusted"|"unknown"}]`: `removing` until the numbers are new.
  `stayed`: that many files belong to someone else or couldn't be removed. `why` comes with `failed`: software is being installed, a job of the Store or an update was cut off, or others can change the downloads' folder. `stayed` and `failed` go when the page closes or the row is removed again.

The warnings. The rules are in modules/storage/CONTEXT.md. In short: a disk nearly full (`notify.post`, key
`storage-full:ID`; withdrawn once there is clear room again or the disk is gone) and
a drive that is failing, or may be (critical, key `storage-failing:ID`). `storage.note_closed {key, answer?}` (`closed_to`) is
notify's alone; with an `answer` it opens where that disk gets room (Settings > Storage for home's), or the files of a failing drive. It has no timer: it looks when `power` says core is awake anyway (`util/beat.rs`), at most once a
minute for space and every 6 hours for health. `storage.look` looks at both now. What was said is kept in
`$XDG_STATE_HOME/mars/storage-warnings.json`.

### 3.1o4 `fingerprint` (Settings > Fingerprint, the lock screen's touch)

One owner for the reader (fprintd): adding, removing, names, both switches and the lock screen's
verify (modules/fingerprint/CONTEXT.md). `lock` keeps only the password; `lock.events` is gone
(its `matched`/`missed` are `fingerprint.events`).

- `fingerprint.reader` (state, always; sysfs and libfprint's list, plus fprintd's word for a
  reader the list doesn't call supported): `{reader: "none"|"supported"|"unsupported",
  usb: "1c7a:05a5"|null (absent), listed: b}`; `listed` = reader isn't none. The sidebar and search follow
  it (a settings index page with `"needs": "fingerprint.reader"` is hidden from search while
  `listed` isn't true).
- `fingerprint` (state; read and watched only while followed):
  `{read, reader: "ready"|"no-driver"|"none"|"not-installed", usb, maker, scan:
  "press"|"swipe"|null, touches: i|null, owner, prints: [{slot, name, named}], most: 10,
  suggestions: [s], unlock: b, admin_prompts: b, admin_prompts_unavailable: s|null, changing:
  ["unlock"?, "admin_prompts"?], removing: [slot], enrol: null|{phase:
  "starting"|"authorizing"|"scanning"|"naming"|"failed", slot: s|null, default_name: s|null,
  done: i, touches: i|null, hint, reading, failure: null|{kind, title, detail, retry}}}`. `read` false: show no rows yet. `ready` is
  fprintd's word and wins; `no-driver`: listed in sysfs, fprintd has no device; `not-installed`:
  fprintd can't be activated; `none`: unplugged while shown. `owner` is the real name, else the
  login. `prints` in slot order, `name` is what to show: a saved name, else "Fingerprint N",
  N the smallest number no other print shows, any case (unnamed prints take theirs in slot order,
  so it depends only on which slots are enrolled and the saved names); enrol's `default_name` is
  the same for the new slot. `suggestions`: "Right thumb" … "Right little", "Left thumb" … "Left little", minus names
  in use (any case). `admin_prompts_unavailable`: "Fingerprint for administrator prompts isn't set
  up yet: run setup.sh." (no socket), "The administrator prompts' PAM file was changed by hand"
  (an /etc/pam.d/polkit-1 without Mars's marker). `changing` lists each switch of a
  `fingerprint.set` in flight (both while one call carries both). `enrol` is
  `{phase: "starting", slot: null, default_name: null, done: 0, touches: null, hint: null,
  reading: false, failure: null}` from the moment `fingerprint.enrol` is accepted; `slot` and
  `default_name` come with `authorizing`, once Claim succeeded. `touches` (here and on the page)
  is null when fprintd's `num-enroll-stages` can't be read or isn't above 0.
- `fingerprint.unlock` (state, always): `{state: "off"|"observing"|"waiting"|"rested"|"none"|
  "no-prints"|"switched-off", reading: b}`. `none`: no reader, no driver or the lid shut;
  `reading` only while `waiting` (fprintd's `finger-present`).
- Events `fingerprint.events`: `fingerprint.touched {good, hint}` each enrol touch;
  `fingerprint.matched {}`; `fingerprint.missed {message}` ("Fingerprint did not match", the 10th of the lock, however
  often the prompt hid and showed, "Fingerprint auth disabled (too many failed attempts)").

Enrol statuses (core's words; the ui adds only the progress guidance): `enroll-stage-passed`
`done`+1, event good, hint cleared. Retry statuses are event bad with a hint (press / swipe):
`enroll-retry-scan` "Lift, then touch again" / "Swipe again, the same way";
`enroll-swipe-too-short` "Too short. Swipe the whole finger, tip to crease";
`enroll-finger-not-centered` "Not centred. Move your finger slightly" / "Not centred. Swipe down
the middle of the reader"; `enroll-remove-and-retry` "Lift your finger, then touch again";
`enroll-too-fast` "Too quick. Rest your finger a moment longer" / "Too fast. Swipe a little
slower". `enroll-completed`: `naming`, claim released. Failures (`kind` is the status's last word,
title / detail, retry): `enroll-duplicate` "This finger is already added" / "Try a finger you
haven’t added yet."; `enroll-data-full` "The reader is full" / "Remove a fingerprint to make room
for this one." (no retry); `enroll-disconnected` "The reader was disconnected" / "Connect it
again, then try once more."; `enroll-failed` "Couldn’t add this finger" / "The reader stopped
after too many unclear touches."; `enroll-unknown-error` and any other done status "Couldn’t add
this finger" / "Something went wrong with the reader."; the signals ending or fprintd leaving the
bus: `interrupted`, "Adding this finger stopped" / "Try once more.". Other statuses are logged. A
failure releases the claim and stays until the next `enrol`, `enrol_stop` or unfollow.

Commands (all *act*; a dev core answers `denied`):
- `fingerprint.enrol {}` → `{}` once Claim succeeded and EnrollStart is sent (`authorizing`;
  fprintd's password ask runs inside that call); `enrol` shows `starting` meanwhile, and a
  second `fingerprint.enrol` then is `busy` "A fingerprint is being added already". Stopped
  (`enrol_stop`, the lock, unfollowing) before its claim landed: `canceled` "Adding the
  fingerprint was stopped before it began". A dismissed ask sets `enrol` null, no failure.
  Refusals: `bad_request` "10 is the most. Remove one to add another."; `busy` "A fingerprint is
  being added already" / "The reader is in use. Try again in a moment." / "The screen is locked";
  `unavailable` "This reader has no Linux driver yet" / "Open the lid to use the fingerprint
  reader" / "The fingerprint service isn't installed yet: run setup.sh." / "The fingerprint
  reader isn't connected"; `failed` with fprintd's message, or "no answer within 25 s" when the
  start took that long (`enrol` then shows `failed`, kind `error`). A refusal while `enrol`
  shows `failed` sets `enrol` null.
- `fingerprint.enrol_stop {}` → `{}`: EnrollStop + Release; in `naming` the print stays with its
  default name; clears `failed`. None: `not_found`.
- `fingerprint.name {slot, name}` → `{}`: trimmed; "" drops the stored name; past 40 characters
  `bad_request` "A name is at most 40 characters"; another print's shown name (any case) `exists`
  "Another fingerprint is called that"; not enrolled `not_found`. Ends `naming` for that slot.
  Nothing reaches fprintd.
- `fingerprint.remove {slot}` → `{}` after Claim, DeleteEnrolledFinger, Release, name dropped.
  Dismissed ask: `denied` "Not removed: the password wasn't given". The lock coming first:
  `canceled` "Not removed: the screen locked first". `busy` as enrol. `not_found`. After any
  failure the prints are listed again: a print fprintd no longer lists answers `{}`.
  No timeout (a password ask).
- `fingerprint.remove_all {}`: DeleteEnrolledFingers2, every name dropped; the switches stay.
  Refusals as remove.
- `fingerprint.set {unlock?: b, admin_prompts?: b}` → `{}` once the state shows it. `unlock` is
  settings.toml `[fingerprint] unlock`; `admin_prompts` goes to `/usr/lib/mars/root/fingerprint` over
  `/run/mars/fingerprint.sock` (on asks an admin's password every time, off only the seat).
  Refused or dismissed `denied`; socket missing `unavailable`; fprintd missing `unavailable` "The
  fingerprint service isn't installed yet: run setup.sh."; a polkit-1 Mars didn't write `failed`
  "The administrator prompts' PAM file was changed by hand"; any other helper answer `failed`
  with its text; one running `busy`. No
  timeout. A changed `unlock` takes effect on a lock already showing its prompt.

Claims: `lock` or `unlock` in `ui.shown` ends an enrol or a remove in flight (`canceled`) and
makes new ones `busy`. A polkit prompt's pam_fprintd
holding the reader: the verify retries every 2 s, enrol or remove are `busy`. Unfollowing acts as
`enrol_stop`. A core restart has `enrol` null. The lid shut while the prompt shows stops the
verify (`none`); opened, it starts again. fprintd leaving the bus mid-verify: it starts again
(`waiting` stays) or, if fprintd doesn't come back at once, `none` until it does. `none` from
fprintd starts again on any USB device change too; `rested` lasts until the lock ends. After
`matched` nothing verifies again until the prompt is hidden and shown again.

### 3.1p `drives`

USB sticks, card readers, optical discs, internal data partitions (through UDisks2) and
connected network shares (gvfs). Nothing runs while no `drives.list/*` topic is followed.
drives/CONTEXT.md has the facts behind it. Until the picker moves over, `files.places` keeps
its own Devices section.

**`drives.list/all`** (list, the explorer's Devices section):
```
{id, name, kind: usb|card|optical|internal|network|phone, glyph: drive|card|disc|network|phone,
 path: s|null, mounted: bool, size: int|null, free: int|null, label, fs, removable: bool,
 locked: bool, can: {mount, unmount, eject, power_off}, busy: bool}
```
UDisks rows: `id` is the block device's name (`sdb1`); `name` is the label, else vendor and
model, else "N GB drive"; `path` is the first mount point; `free` comes from the file system
for mounted drives (null until known), read again when a drive changes and when a file job
(3.1s) ends; `busy` is true while a free-space probe is stuck past
2 s. Locked LUKS partitions show with `locked` and every `can` false. System partitions
(root, `/boot`, swap, EFI, recovery) never show. Share rows: `id` is the gvfs mount name,
`path` its folder under `$XDG_RUNTIME_DIR/gvfs`, `can.unmount` means `drives.disconnect`;
`size` and `free` are null (nothing inside a share is touched to list it). Order: removable
and shares first by name, internal partitions last.

**Commands** (all *act*: `denied` in observe mode; each answers when UDisks2 or gio did):
- `drives.mount {id}` → `{path}`. An internal partition asks for admin through the polkit
  sheet; `denied` when refused.
- `drives.unmount {id}` → `{}`.
- `drives.eject {id}` → `{}`: unmounts every file system of that drive, locks its unlocked
  LUKS partitions, ejects and powers it off where the drive can. The first failure stops.
- Refusals for the three: `busy` (`detail.apps`: names of the user's programs using the
  drive), `locked`, `not_found`, `denied`, `unavailable` (no UDisks2), `failed` (UDisks2's
  message).
- `drives.connect {uri, window?}` → `{path}`, the folder
  the address names under `$XDG_RUNTIME_DIR/gvfs` (also when the share was connected already).
  Schemes `smb sftp ftp dav davs nfs afp`; `bad_request` for any other, a missing server, or a
  password inside the address. It answers once the share is connected or has failed: every
  question on the way (a login, a new host's identity) waits as the connection's row in
  `drives.connecting` until `drives.answer` or `drives.cancel`. Refusals: `canceled`, `denied`,
  `not_found` (no such server or folder), `unsupported` (no gvfs backend for the scheme),
  `timeout` (2 min without a word from gvfs, or 5 min with a question unanswered), `failed`
  (gvfs's message), `unavailable` (no `mars-mount`). A connected address goes first in
  `drives.servers`.
- `drives.answer {id, ...}` → `{}` once handed on: for a `login` ask `{user?, domain?, password?,
  remember?: never|session|forever, anonymous?: bool}` (a left-out user or domain is the ask's
  own; `remember`, never when left out, counts only when the ask's `remember` is true: gvfs keeps
  the password in the login keyring, or the session one); for a `question` `{choice: index}`.
  `bad_request` when the connection asks nothing now or the answer doesn't fit the ask (a
  `remember` that is none of the three included); `not_found` for an
  unknown id. Passwords never reach the log.
- `drives.cancel {id?, window?}` → `{}`: every connection with that id, or started for that
  window, ends `canceled`, asking or not (gvfs stops mounting too). `not_found` when none
  matches.
- `drives.forget_server {uri}` → `{}`: drops one address from `drives.servers`.
- `drives.disconnect {path}` → `{}`; `path` must be a share's folder (`bad_request`
  otherwise); `stalled` when even a forced unmount hangs.

**`drives.connecting`** (list, one row per `drives.connect` still running; empty when none):
```
{id, uri, server, window: s|null, ask: null
 | {kind: "login", title, message, asks: [user|domain|password], user, domain,
    anonymous: bool, remember: bool, failed: int}
 | {kind: "question", title, message, choices: [s]}}
```
`window` is the connect's own, so the window that asked shows the sheet. `title` is the first
line of gvfs's message (may be empty), `message` the rest. `failed` counts the logins this
connection already tried (a wrong password asks again with `failed` above 0).

**`drives.servers`** (list, read only while followed): the last 8 connected addresses, newest
first, `{id: uri, uri, server}`. Kept in `$XDG_STATE_HOME/mars/servers`.

**Events**: none.

### 3.1q `explorer`

One `mars-ui --app files` process (app id `com.marslinux.files`, lock `files.pid`, hello as
`ctl`) holds every explorer window; core starts it, adopts it after a restart, and it exits
when its last window closes.
- State `explorer {name, owned, running, ready, held}`: the FileManager1 bus name asked for
  and whether core owns it; whether the window process runs and has said it is ready; how
  many requests wait for it.
- `explorer.show {folders?: [loc], items?: [path], properties?: [path], token?, in_open_window?: b}` (`in_open_window`: items are selected in
  a window already on their folder, where there is one) → `{}`, not
  acting. `loc` is an absolute path, a `file://` URI or a place location (`trash:`,
  `phone://KEY/`); items and properties are paths or `file://` URIs. Anything else is dropped
  and logged. With nothing left, one window opens at the last folder used (else Home).
  Requests wait for `explorer.ready` while the window process runs; a process core started
  that ends before it is ready drops them (logged) and is not started again.
- `explorer.close_all {}` closes every window. From the window process: `explorer.ready
  {windows?}` once it follows `explorer.events` (`windows`: the prefix every window token of
  this process starts with, `files-PID-`, else `bad_request`; a new prefix sends
  `fileops.windows_gone` for the old one; core adopts the process by its lock file if it
  wasn't watching one), `explorer.leaving {offer?: {types: {mime: text}, image?: abs
  path, mark}}` as its last window closes (`offer`: the files offer it still owns on the
  clipboard; `mark`: 1-64 letters, digits or dashes, unique per offer, also offered as the
  type `application/x-mars-offer-MARK`). `explorer.pasting {job, types: {mime: text}}` → `{}`
  as soon as `fileops.move` answers a paste of a cut (the job and the clipboard types it
  pasted). `bad_request`: an empty `types`, a type that isn't one of `fileops.clip`'s five, a
  relative `image`, or a missing or malformed `mark`. `explorer.went {folder}` when a window
  shows a folder (core remembers it).
- An `offer` goes to the active ui as `ui.keep_files {types, image, mark}` on the `ui`
  channel: the resident shell offers the same types (and the picture's bytes) until another
  client takes the selection. It takes the selection only while it is empty or still carries
  the mark's type. An `image` on a mount that may stall (`fileops::mounts::stallable_top`, by
  the path's text), or that isn't a regular file (one check at a time, off the module task,
  2 s limit), goes as `""`, so only the file types are kept. Hand-overs are numbered as they
  arrive; one whose check ends after a newer one was sent is dropped.
- Core follows `fileops.jobs` while a `pasting` job runs. One that ends `done` with no
  problems sends `ui.drop_files {types}` (the shell stops keeping a copy whose every type
  has that text); one that fails, is canceled or is gone from the list is forgotten.
- Front door: `open explorer [LOC|URI]... [--select PATH...] [--token T]`, `toggle explorer`
  (raise, or a new window when none is open), `close explorer`. Relative paths are refused. A
  `LOC` that is a single compressed file (`.gz`, `.bz2`, `.xz`, `.zst`, `.lzma`, `.Z`, `.lz4`
  by name) opens no window: it is unpacked beside itself as `fileops.extract {sources: [LOC],
  into: its folder, on_clash: keep_both, reveal: true}`. A `LOC` that is any other regular file, not a browsable
  archive, opens its folder with it selected.
- D-Bus `org.freedesktop.FileManager1` at `/org/freedesktop/FileManager1` (dev/test cores:
  `org.mars.DevFileManager1`; a live core unless `[files] file_manager = false` in
  settings.toml, else no name and `name: ""`; `--allow explorer` keeps the dev name), asked for
  with `AllowReplacement | ReplaceExisting`, queued: a lost name comes back when the taker
  leaves, and `owned` follows it:
  `ShowFolders`, `ShowItems`, `ShowItemProperties` (`as uris, s startup_id`) → `folders`,
  `items`, `properties`, `token`.
  `smb://` and `sftp://` URIs map to their mounted gvfs folder; other non-`file` URIs are dropped.

**Events** on `explorer.events`: `explorer.show` (the request's fields, cleaned),
`explorer.raise {}`, `explorer.close_all {}`.

### 3.1q.1 `viewer`

One `mars-ui --app viewer` process (app id `com.marslinux.viewer`, lock `viewer.pid`, hello as
`ctl`) holds every picture and PDF window; core starts it, adopts it after a restart, and it
exits when its last window closes. It is started and watched the way the explorer's process is.
- State `viewer {running, ready, held}`: whether the window process runs and has said it is
  ready; how many requests wait for it.
- `viewer.show {paths: [path], order?, token?}` → `{}`, not acting. `order` is the opening
  window's `files.folder` ORDER, so the viewer steps through the folder as that window lists it
  (`name` without one). A path is absolute or a `file://`
  URI; anything else is dropped and logged, and `bad_request` when none is left. Requests wait
  for `viewer.ready` while the window process runs, then go out as the event `viewer.show
  {paths, order?, token?}` on `viewer.events`; a process core started that ends before it is ready
  drops them (logged) and is not started again.
- `viewer.close_all {}` sends the event `viewer.close_all`. From the window process:
  `viewer.ready {}` once it follows `viewer.events` (core adopts the process by its lock file
  if it wasn't watching one), `viewer.leaving {}` as its last window closes (later requests
  wait, and a new process starts when the old one ends).
- Warm start: when the `explorer` topic's `ready` turns from false to true while the viewer
  process isn't running, core starts it with no request. Only that change starts it; the
  viewer ending starts nothing. The process quits by itself when it has no window and the
  explorer's process isn't running.
- Front door: `open viewer PATH|URI... [--token T]`, `close viewer`.

**Events** on `viewer.events`: `viewer.show {paths, order?, token?}`, `viewer.close_all {}`.

### 3.1r `props`

Properties window facts, a folder's size and permission changes. `files.details` stays the
source of kind text, MIME, item count and image size; this adds what it doesn't. props/CONTEXT.md.

- `props.details {paths: [abs]}` → `{details: [d]}` in order. `d = {path, owner: {uid, name|null},
  group: {gid, name|null}, mode: "0644" (4 octal digits, special bits included), kind:
  folder|file|link|other, access: {owner, group, other: LEVEL}, runnable: b (any execute bit),
  created: ms|null, accessed, modified, changed (ms),
  link_target: s|null, mount: {top, fs, read_only}|null, free: bytes|null (local mounts only),
  mine: b, groups: [{gid, name}]}`. A path that can't be read answers `{path, error:
  not_found|denied|failed, message}`. Answered within 3 s or `unavailable`.
- State `props.size/PATHS` (`PATHS` = absolute paths joined by NUL, one encoded segment; the NUL that starts a path that isn't UTF-8 stays, so two NULs meet before it): `{bytes,
  on_disk, files, folders, unreadable, other_mounts, done, stalled}` every 250 ms while walking
  and at the end. Hard links count once, links count as themselves, other mounts are not
  entered. Unfollowing stops the walk; a finished result is kept 30 s.
- State `props.folder_size/PATH` (one absolute path as one encoded segment): `{bytes, partial, done}`, what a
  folder's files add up to (`bytes` as above, the same size `files.folder` rows give a file), for a
  row on screen or a chosen folder. `done: false` while the number still grows, every 250 ms;
  `partial` when some folder inside couldn't be read or is another mount or btrfs subvolume. `{}` for what isn't measured: a link, a file,
  a path that is gone, a folder that can't be opened, and network, FUSE and virtual file systems. A
  walk starts 70 ms after the follow, at most two run at once, and unfollowing stops it. A
  finished size is kept 5 min after its last follower (512 at most): a new follow gets it at once
  and it is measured again.
  LEVEL is `write` (read and write), `read`, `write_only` or `none`, from the read and write
  bits of that class.
- `props.permissions {paths, mode?: "0640" | set?: {who: owner|group|other|all, level: LEVEL} |
  runnable?: b, group?: gid}` *acts* → `{changed, skipped, failed}`: the named items themselves,
  changed at once. `set` gives that class the level's read and write bits (a folder also gets
  execute exactly where it reads; a file keeps its execute bits). `runnable: true` adds execute
  for the owner and for each class that reads, `false` takes every execute bit; `runnable` on a
  folder is `bad_request`. Only the user's own files (else `denied`); setuid/setgid/sticky in
  `mode` are `bad_request` and existing ones are kept; links are skipped; `group` must be one of the
  user's groups (else `denied`). When nothing changed and something failed the error is
  `failed` with the counts in `detail`. No undo token: the window sets the old bits back.
  `recursive` is `bad_request` here: a folder's contents change as a `fileops.permissions` job
  (3.1s), which has the undo.
- The window's rename is `files.rename` and its default app `handlers.set_default`; both
  already refuse in observe mode.

### 3.1s `fileops`

Copying, moving, duplicating, linking, trashing and deleting for the explorer and the
picker, with progress, pause and cancel. Its own module (own mailbox), so a long copy never
waits behind a folder read. It is the one engine for both the explorer and the picker (window `picker-ID`): an
earlier "the picker keeps `files.trash/delete/mkdir`" was superseded on 2026-11-27, because two
stacks meant two undo stores, two batching loops, a `files.delete` with no cancel under the
command timeout and refusals handled two ways. fileops/CONTEXT.md has the safety
rules (temp names, NOREPLACE, EXCHANGE for replace) and the facts behind them.

*acts* rows answer `denied` in observe mode (dev profile). Job verbs reply at once with
`{job}`; the work shows in `fileops.jobs`. Paths are absolute and name entries (as in 3.1l:
`/a/b/` is `/a/b`; `.`/`..` endings are `bad_request`). `window` is an opaque token from
the ui, given back in the row.

**Topic** `fileops.jobs` (list, newest first):
```
{id, kind: copy|move|duplicate|link|trash|delete|undo|restore|purge|empty|permissions|extract|archive_edit|rename|compress,
 phase: queued|scanning|running|paused|asking|stalled|flushing|done|failed|canceled|interrupted,
 window: s|null, from: folder|null, into: folder|null, sources: [s] (first 3), source_count,
 current: name|null, items_done, items_total|null, bytes_done, bytes_total|null,
 fraction: 0..1|null, rate: bytes/s|null, eta: s|null, waits_for: job|null,
 ask: null|{kind: clashes, count, msg}, actions: [verb], outcome: [s],
 problems: [{path, code, msg}] (first 50),
 problems_more, left_in_both: [s] (first 50), undo: token|null, forever: token|null, trashless,
 started: ts, ended: ts|null}
```
- `forever` and `trashless`: see `fileops.undo` (what couldn't go to the Trash).
- `actions`: the `fileops.*` verbs this row takes now, in the order to offer them; the ui
  offers nothing else. `queued` behind another job: `start_now`, `cancel`; `running`:
  `pause`, `cancel`; `paused`: `resume`, `cancel`; other live phases: `cancel`; `interrupted`
  while its pieces on a slow mount are still being removed: none; `interrupted` of a kind
  `continue` takes: `continue` (only with sources left), `discard`; an ended row `retry`
  takes: `retry`, `dismiss`; any other ended row: `dismiss`. (`retry`/`continue` still answer
  `bad_request` while an earlier press is being checked.)
- `outcome`: plain lines saying how an ended row went, the notification's words (below):
  `failed`: the reason; a bare `interrupted`: "Cut off when the shell stopped"; otherwise one
  line per kind of problem with its count ("3 items couldn't be copied", "1 item kept under a
  new name", "2 items cut off when the shell stopped", "1 item left in both places"). Not
  empty exactly when the row waits for the user (`troubled`); empty for live and clean rows.
- Totals are null until the scan ends. Counters change at most every 250 ms; a phase change
  shows at once. `rate` is a 3 s moving average; `eta` is null for the first 2 s of running
  and in every phase but `running`.
- `queued`: another job holds the same (source device, target device) pair (`waits_for`).
  Same-device moves and trashing are renames and never queue.
- `asking`: the scan found clashes (a name already in the target; folders merge, so only
  files inside them count), or names a FAT32/exFAT target can't hold. Nothing is written
  before the answer. `ask.msg` says which.

**Topic family** `fileops.clashes/JOB` (list; follow it while the clash sheet shows; empty
unless that job is `asking`), one row per clash, in scan order:
```
{id: n, reason: exists|bad_name, name: "Photos/2024/a.jpg" (relative to the source's folder),
 into_path: s|null, source: {path, kind: file|folder|link|special, size, modified (ms), mime, image},
 target: {path, kind, size, modified, mime, image}|null, newer: source|target|same|null,
 replaceable: b, proposed: s|null}
```
- `image` on each side is the same rule as the `image` of a listing row: a decodable type under 64 MiB.
- A folder meeting a folder is never a row: folders merge and their clashing files are rows.
- `replaceable` is false when a file meets a folder (or the reverse) and on `bad_name` rows.
- `bad_name`: the target is FAT32 or exFAT (by `statfs`) and the name holds `" * : < > ? \ |`,
  a control character, or ends in a dot or space. `proposed` swaps those characters for `_`
  and drops the trailing dots and spaces; `target` is null. A renamed folder never merges.
- `mime` is by name; thumbnails come from the `files` topics' `thumb` for `path`.
- `stalled`: running with no progress for 15 s (a dead mount); cancel stays offered. A job
  touching a `fuse.*`, gvfs or network mount (not an extract or archive edit) runs in a helper
  process: cancel of a `stalled`
  one ends it at once (`canceled`, with a `failed` problem saying unfinished pieces stay).
  `flushing`: written, the removable/FUSE/network target is still taking it.
- Ended rows go 10 min after `ended`, unless they hold `problems` or `left_in_both`
  (then on `dismiss`).
- Problem codes: `denied`, `gone`, `special` (socket or device, skipped), `too_big` (also a
  file over 4 GiB bound for FAT32: refused before its first byte),
  `failed`, `metadata` (data copied, some details not kept), `kept_both` (the name was
  taken after the scan, even under a replace-all answer; also a replace cut off by a stop or
  one whose swap back failed: the msg names the other file's new name), `replaced_for_good`
  (a place with no Trash for the old file, `no_trash_here` below), `not_replaced` (a Replace
  whose old file the Trash refused, e.g. a file already inside a Trash, or whose
  drive couldn't be looked up: both were left as they were, nothing moved or restored; never
  `no_trash_here`, which offers Delete forever), `no_trash`,
  `no_trash_here` (a place with no Trash; the row's `forever` token can delete them),
  `unlisted` (an undo: a copied folder with no Trash whose contents weren't listed when it
  landed: over 20,000 entries or 8 MiB of them as encoded; it stays and gets no `forever` token),
  `changed` (a trash item's dev+inode differs from its row), `no_original` (a trash item
  without a known or safe original path), `linked` (a folder on a drive item's way back is a
  link that leads off the drive; the item stays in the Trash), `unavailable` (empty: a trash
  on a FUSE, network or read-only mount whose drive didn't answer in 2 s, left as it is),
  `no_space` and `read_only` (these two end the job `failed`).
- `left_in_both`: a move of one name of a hard-linked file onto another name of it in another
  folder (both stay), or a cross-device move item whose source wasn't all removed: what had a
  problem, and what arrived or changed in it during the copy, stays there (a skipped clash
  stays too, named only when it sits inside a moved folder). Each item's files and folders
  are fsynced (one `syncfs` past 64 files or folders) before its source goes; a sync error
  keeps the source too.
- `undo`: set when the job ends having moved, copied, duplicated, linked, trashed or
  changed the modes of something (at most 100 000 mode changes; past that no undo); lasts 10 min (at most 20 at once, newest kept), forgotten on a core restart.
  Delete and undo jobs have none.
- `interrupted`: the core stopped while the job ran. Its half-written pieces are already
  removed; `problems` names each source that was cut off (`cut_off`), the job's record if
  that was cut off too, and a file whose replace on a place without EXCHANGE was cut off
  after its old one went to the Trash (`cut_off` on the target path; the msg says so). A
  file the job had set aside mid-replace (target) or mid-removal (a cross-device move's
  source) goes back under its name; if that name was taken since, `kept_both` (msg "moving
  or replacing", naming the other's new name); if its name may have been shortened, it
  comes back under the name it has with a `cut_off` on that path.
  `continue` (copy, move, duplicate, link, trash, delete, extract) or `discard`.
- Problem codes from undo: `changed` (edited, replaced or gone since, so left as it is),
  `exists` (the old name is taken now; nothing replaced).

**Topic** `fileops.summary` (state, the bar icon and the sidebar rings): `{active, asking,
troubled, fraction: 0..1|null, rate: bytes/s|null, eta: s|null, destinations: [{into, place:
path|null, fraction, asking}]}`. `active` counts jobs not ended (queued included);
`troubled` counts ended rows waiting for the user (`problems` or `left_in_both`, kept until
`dismiss`, and `interrupted` rows);
`fraction` weighs jobs by bytes; `eta` is null while any job has no totals. `place` is the
sidebar place holding `into` (longest match over Home, user folders, pinned, devices), so
the ring goes on that row. Changes with the job rows; nothing ticks while nothing runs.

**Arriving rows** (`files.folder/*` rows, 3.1l): every row carries `arriving:
null|{job, fraction}`. While a copy (or a cross-device move) writes an item into a shown
folder, its half-written file or folder is listed under its final name (`size` = the item's
total) with `arriving` set, so the ui dims it and draws a bar; when it lands the same `id`
updates to `arriving: null`. A folder being merged into carries `arriving` too.

**Commands**
- `fileops.copy|move {sources, into, window?, on_clash?: ask|keep_both|skip|replace}`
  *acts* → `{job}`. `on_clash` answers the clash ask in advance.
- `fileops.duplicate {sources, window?}` *acts* → `{job}`: beside each source, named
  "NAME 2.ext", 3, ... (`.tar.gz` and similar stay whole).
- `fileops.link {sources, into, window?, on_clash?}` *acts* → `{job}`: symlinks to the
  absolute source paths.
- `fileops.trash {paths, window?}` *acts* → `{job}`: a path on a place with no Trash (FUSE,
  network, gvfs, virtual, or a drive whose Trash this user isn't allowed to make) is a
  `no_trash_here` problem; one inside a Trash, holding the
  Trash or on a read-only drive is a `no_trash` problem. Neither is ever deleted instead;
  each `no_trash_here` item's print (dev+inode+birth, size, times) is taken as it is refused
  and the ended row's `forever` token offers to delete them for good (see `fileops.undo`).
- `fileops.delete {paths, window?}` *acts* → `{job}`: for good, symlinks never followed. The
  ui confirms first. Each path's print (dev+inode+birth) is taken when the call is admitted and
  checked again right before it goes (trash too): an item whose name another item has taken by
  then (a queued delete, a `continue` after a restart) is a `changed` problem and stays, and so
  is one with no print (a journal written before prints were kept).
- `fileops.restore {items: [{trash, trash_name, device, inode, born}], window?, on_clash?}` *acts*
  → `{job}`, kind `restore`: each item goes back to its `original` (the info file is read
  again when the job runs). A missing folder on the way is made again; a target on another
  device is copied, synced, then removed from the Trash. Clashes are the one `clashes` ask
  (folders merge). The info file goes only once its item has left the Trash, so a skipped or
  partly merged item stays listed. Items without an original are `no_original` problems; the
  ui offers "Restore to…" as `fileops.move`. A drive item whose way back leaves the drive (a
  link absolute or escaping its top, or a folder on another mount) is a `linked` problem and
  stays in the Trash; links that stay on the drive are followed.
- `fileops.purge {items: [...], window?}` *acts* → `{job}`, kind `purge`: those items
  removed for good (links never followed; the user's own read-only folders are made writable
  first), then their info files.
  `fileops.purge {all: true}` or `{trash: path}` *acts* → `{job}`, kind `empty`: every entry of
  every trash (or that one) and its info file, then info files left without an entry (not
  ones written in the last 10 s: another program may be trashing that item) and
  `directorysizes`. No undo; the ui confirms. Both refuse before a job exists:
  `bad_request` when `trash` isn't a trash this user has (home, or a connected drive's,
  a stray one on a FUSE or network mount included, found as 3.1n finds them) or a `trash_name` isn't one plain name; `not_found` when an item
  is gone or its dev, inode or birth time differ. At run time the same checks are made again per item
  (`gone`, `changed`).
- `fileops.new_folder {folder, name?, window?}` *acts* → `{path, undo}` ("New folder", 2, ...
  when no name). `fileops.new_file {folder, name?, template?, window?}` *acts* → `{path, undo}`
  (`template` an absolute file to start from; with no name the template's name, else "New text
  file.txt", then "NAME 2.EXT", 3, ...). Taken name → `exists`; no answer from a
  network or FUSE mount within 2 s → `unavailable` (the folder or file may still appear
  later; until that place answers, the next one there is `unavailable` at once). `undo` is a
  token (10 minutes, 20 newest) for `fileops.undo`: a folder goes only while empty and the
  same inode, a file goes to the Trash only while its size and times are unchanged; otherwise
  `changed` (or a Trash refusal, as for copies above).
- `fileops.extract {sources, into, on_clash?, window?}` *acts* → `{job}`, kind `extract`:
  `sources` are paths inside one archive folder (`/a/b.zip/dir/x`), or the archive itself
  for everything. `fileops.copy` with sources inside an archive becomes this job; `move` of
  them answers `read_only`. The entries are unpacked into a hidden
  `.NAME.mars-part-JOB` folder in `into`, then placed like a move: clash scan, one ask,
  NOREPLACE, folders merge. Everything from an archive whose top is not one folder lands in a
  folder named after the archive (`photos.zip` → `photos`, numbered when taken). A source that
  is a single compressed file (`notes.txt.gz`, also `.bz2 .xz .zst .lzma .Z .lz4`; no folder to
  browse) unpacks to one file in `into` named as it without its last suffix (`notes.txt`; the
  name stored in the stream is ignored), the original kept; a file that isn't compressed is
  `unreadable`, past the bomb limit `bomb`. `reveal: true` (extract only): a job that ends `done`
  has Files select what it placed (`explorer.show {items, in_open_window}`). Problems:
  `encrypted`, `bomb`, `unreadable`, `refused` (left out: entries that would land outside, links whose file the archive lacks).
  Undo sends what was placed to the Trash.
- `fileops.compress {sources, window?}` *acts* → `{job}`, kind `compress`: `sources` are
  items of one folder (else `bad_request`; inside an archive `read_only`), packed into one zip
  beside them: `NAME.zip` for one item (`notes.txt.zip`), `Archive.zip` for several, numbered
  when taken. The zip is written by `bsdtar` in a helper child into a hidden
  `.NAME.zip.mars-part-JOB` folder and renamed into place only once it reads back whole.
  A pipe, socket or device the zip can't hold (`special`) and an item gone before the job
  (`failed`) are problems on a job that still places the zip; anything else the tool couldn't
  read, or nothing readable at all → `failed`, no zip; a full disk → `no_space`. A job whose zip landed can't be retried. Progress is the
  bytes the tool has read against the scanned total. Undo sends the zip to the Trash.
- Edits inside an archive whose `archive.writable` is true are jobs of kind `archive_edit`
  (`into` the archive, `sources` the added items): `fileops.copy`/`move` with `into` inside an
  archive add the sources there (a move sends them to the Trash once the archive holds them),
  `fileops.trash`/`delete` of entries remove them, `fileops.rename {path, name, window?}`
  renames an entry (to its own name: a job that changes nothing, or problem `gone` when the
  entry isn't listed), `fileops.new_folder {folder}` inside one answers `{job, path}`. Clashes
  ask like a copy (`replace`, `keep_both`, `skip`). An encrypted archive uses the password it
  was unlocked with, else asks through a `files.archive_password` prompt; added entries are
  encrypted with it. Edits to one archive queued behind its running edit join one waiting job
  (same `job` answered) unless they touch the same names or differ in `on_clash`/`window`. The archive is rebuilt beside
  itself, exchanged in, and the old one goes to the Trash (removed where the place has no
  Trash: `replaced_for_good`); undo puts it back. If the Trash refuses it, the old archive is
  exchanged back and nothing moved in leaves its place (`not_replaced`). A move sends to the
  Trash only what went in: skipped or failed sources, files that arrived in a source
  folder during the rebuild, and files changed since they went in (`left_in_both`) stay. Archives on network or removable mounts answer `read_only`;
  other formats (rar, iso, deb, rpm, cpio, cab, tars with another compression) end with problem
  `read_only`. An entry whose stored name the tools can't match exactly (doubled slashes,
  names not stored as UTF-8), or a name the tool missed, ends with `failed` and no change. Problems: `gone`, `exists`, `changed`
  (the archive changed while it was rewritten; it is left as it was), `encrypted`,
  `unreadable`, `no_space`, `left_in_both`, `not_replaced`, `replaced_for_good`. An edit always
  runs in the core, also with sources on a FUSE, gvfs or network mount.
- `fileops.permissions {paths, recursive: {owner, group, other: LEVEL}, group?, window?}` *acts*
  → `{job}`, kind `permissions`: every file and folder below each path, then the path itself
  (children before their folder, so taking away a folder's own access can't stop the walk).
  Files get each class's LEVEL (3.1r) as their whole mode; a file that had any execute bit
  keeps running ("Allow running" rule: owner, and whoever reads), others get none. Folders get
  the same plus execute where they read. No special bits are set, existing ones are kept. Links and
  other mounts are passed; files that aren't the user's are `denied` problems, an entry swapped
  mid-walk is `changed`, a named path gone by the time the job runs is `gone`; `items_*` count
  entries, `bytes_*` stay 0. Refused before a job
  exists: a named path not the user's or a `group` not theirs (`denied`), a read-only mount
  (`read_only`), no `recursive` (`bad_request`: one item is `props.permissions`). No lane: it
  never queues. Not continued after a core restart.
- `fileops.rename_many {preview, revision, window?}` *acts* → `{job}`, kind `rename`: runs
  exactly the names preview `preview` showed at `revision` (3.1l `files.renaming_state`); no
  name is worked out again. Refused before a job exists: `bad_request` when that revision isn't
  the preview's latest finished one (the rule changed, or the preview is no longer followed),
  for a pattern that doesn't compile, a `capped` walk or any `bad` row; `read_only` for a path
  inside an archive (rename those one at a time with `fileops.rename`) or a folder this user
  can't write. A file added to a folder since the preview isn't renamed; a chosen item gone
  since is a `gone` problem. Unchanged rows are skipped;
  `items_total` counts the rest. Folders go after what is inside them; each step is a
  `renameat2(RENAME_NOREPLACE)`; names swapped within a folder (a→b, b→a, longer cycles) and
  case-only changes on a case-insensitive drive pass through a hidden temp name. Problems,
  each leaving that item as it was while the rest go on: `exists` (a name taken since the
  preview, or one held by an item that couldn't be renamed), `gone`, `denied`, `failed`,
  `kept_both` (a swap whose partner failed, and whose old name was taken by then: the msg
  names where it is). No lane; no `retry` and no `continue`. `undo` renames back each item
  still the same (dev, inode, birth) under its new name whose old name is free, in reverse
  order and through the same temp names; otherwise `changed` or `exists`.
- `fileops.answer {job, all: ANSWER}` or `{job, each: [[id, ANSWER]]}` *acts* → `{}`, only
  while `asking`; ANSWER is `replace|keep_both|skip`, the same words for both. `each` ticks
  every row of `fileops.clashes/JOB` once (`bad_request` otherwise). `replace` sends the old
  file to the Trash (deleted where there's none); a file meeting a folder can't be replaced
  and is kept both. On `bad_name` rows `skip` leaves the item out and the others use
  `proposed` (numbered if that name is taken).
- `fileops.pause|resume|cancel|start_now|dismiss {job}` → `{}`. Cancel removes the
  half-written item; finished items stay. `start_now` runs a queued job beside the one
  holding its lane. `dismiss` only on ended jobs.
- `fileops.windows_gone {prefix}` → `{}`: every window whose token starts with `prefix` is
  gone (the explorer module sends it when its process leaves or ends). A job tagged with one
  that is asking (clashes or a password) is canceled now; one not yet asking is canceled
  instead of asking later. Jobs that never ask run on. Empty `prefix` is `bad_request`.
- `fileops.retry {job}` *acts* → `{job}` (`{}` for an undo job): reruns, under the same id,
  only the sources of an ended job that failed or were never reached; a folder its first run
  made under a new name ("Album 2") is finished in place, never copied again. What had landed is
  skipped, and a name that was asked about gets the answer it had, while the item there is still
  the one asked about; any other item there is kept, and the new one goes beside it. A job whose only problems are `kept_both`, `metadata` or
  `replaced_for_good`, or an archive edit whose archive was rewritten → `bad_request`. It is
  checked again like a new job (`not_found`, `into_itself`, `read_only`, `unavailable`; on
  an error the row stays as it was), and the row's `undo` then covers both runs. While that
  check runs, a second `retry`/`continue` and `dismiss`/`discard` of the row → `bad_request`.
  Pieces an earlier run left (one that panicked or whose helper was killed) are removed
  first, with any problems on the row. An `interrupted` job → `bad_request` (use `continue`).
- `fileops.undo {undo?, window?}` *acts* → `{job}`: a new `undo` job. With `undo` it uses
  that token; with only `window` it uses the newest live token of jobs and new folders or
  files tagged with that window (`not_found` "There is nothing to undo" if none). A move goes back by
  rename (never over a taken name; across drives as a move job); copies, duplicates and
  links go to the Trash; trashed items come back; a file a Replace answer sent to the Trash
  is put back from it once the new one is out of the way (`exists` if its name is taken,
  it then stays in the Trash). Copies on a place with no Trash stay with a `no_trash_here`
  problem. What couldn't go to the Trash (these copies, and the `no_trash_here` items of a
  trash job) is kept apart from the job's `undo`: the ended row's `forever` token (and
  `trashless`, how many) is a separate plan; `fileops.undo {undo: forever, window}` deletes
  them for good, never following links: a trash job's item only while its print still
  matches, a copy only the entries it listed when it landed that are still as made; anything
  added or changed since stays as `changed`. It works once, within 10 min, and only with the
  `window` of the job that made it (no window, no token); Ctrl+Z (`window` only) never
  picks it. The ui asks first.
  Changed modes and groups are set back. Only items whose dev+inode still match
  are touched (copies also need the same size and times); the rest are `changed` problems.
  A used or expired token → `not_found`.
- A job that ends `failed`, or `done` holding `problems` or `left_in_both`, posts one
  `notify.post` (app "Files", key `mars-fileops-JOB`, so a later end of the same job replaces
  it): "Copy failed" with the reason, or "Copy finished with problems" with counts ("3 items
  couldn't be copied", "1 item kept under a new name", "2 items left in both places"). Clean
  ends, cancels and `interrupted` rows post nothing (DND is notify's), and neither do jobs of
  a picker window (`picker-ID`): the picker shows their problems itself, and such a row is
  forgotten like a clean one instead of waiting in the bar to be dismissed. Its Show action comes
  back as `fileops.note_answered {id, key}` (notify's `answer_to`), which opens the shell's
  `fileops` panel (`ui.open`). `dismiss`, `discard`, and a `retry`/`continue` that starts
  withdraw the note (`notify.withdraw`).
- `fileops.continue {job}` *acts* → `{job}`: reruns the unfinished sources of an
  `interrupted` job under the same id; sources that are gone are left out, and names already
  there are treated as in `retry`. A job cut off before its clashes were answered asks again. Other kinds (undo, restore, purge, empty, permissions, archive_edit),
  a job with no unfinished source, and a job whose pieces on a slow mount are still being
  removed (up to 10 s after start) → `bad_request`. `fileops.discard {job}` → `{}`: drops the
  row; `bad_request` while those pieces are still being removed (so is `dismiss`).
- `fileops.clip {paths, cut?}` → `{types: {MIME: text}}`: the clipboard offer for a file
  copy or cut, which the ui sets as one selection with every type. `x-special/gnome-copied-files`
  (`copy|cut`, then one `file://` URI per line), `text/uri-list` (CRLF lines),
  `application/x-kde-cutselection` `1` on a cut, `text/plain;charset=utf-8` (one path a line).
  Entries inside an archive are offered as `text/plain;charset=utf-8` only: other apps can't
  open those paths; pasting them in the explorer is a copy, which extracts.
- `fileops.clipped {types: {MIME: text}}` → `{paths, cut}`: what a paste brings, from the
  types the clipboard offers. Read in that order of preference: the copied-files list, the
  URI list with the cut flag, then plain text (`text/plain;charset=utf-8` or `text/plain`) only
  when every line is an absolute path or a `file://` URI; anything else is `{paths: []}`.
  `smb://` and `sftp://` URIs become their `$XDG_RUNTIME_DIR/gvfs` paths (as 3.1q matches them),
  else `not_mounted`; other hosts and schemes are `not_a_file`. Neither verb acts.

**Refusals before a job exists** (nothing touched): `bad_request` (relative or empty paths);
`not_found` (a source, or `into` isn't a folder); `into_itself` (`into` is a source folder or
inside one, by dev+inode up to `/`, so symlinks and bind mounts can't hide it); `read_only`
(read-only mount or no write access to `into`, or to a trashed/deleted path's folder);
`unavailable` (the checks on a network or FUSE mount took over 2 s).

**Events**: none.

### 3.1t `launch`

The apps that were started from a desktop entry and have no window yet, for the launch
placeholder. Nothing runs while the list is empty.

- List `launch`: empty when idle. Row `{id, desktop_id, name, started_at_ms, pid, mars,
  class_hint, icon_path, phase}`:
  - `id`: the launch's token (16 hex digits), the one the plugin is told and answers with.
  - `name`: the entry's `Name`. `started_at_ms`: Unix time. `pid`: the started process, null
    for an app started on the session bus.
  - `mars`: our own window (desktop id or `StartupWMClass` under `com.marslinux.`, or a program
    named `mars-*`); it gets a card but never reaches `starting` and never gets a caption.
  - `class_hint`: `StartupWMClass`, else the desktop id without `.desktop`, lowercased.
  - `icon_path`: an absolute PNG (about 128 px) or SVG file, else null.
  - `phase`: `waiting`, then `starting` after 3 s (not `mars`), `gave_up` at 12 s, and the row
    goes 1.6 s after that.
- No row appears when the entry is unknown, or when a window of the app is open already (a class
  from the entry's `window_classes` matches a mapped client) and the launch is not an entry
  action named `new-…window` started through `spawn.app` (launcher, `mars-app
  ID:ACTION`). A plain launch of an app that already has a row not yet `gave_up` joins that row
 : the row keeps its `id` and card, takes the newer `pid` and scope, and its exit
  grace waits for every process it follows (a launcher's `mars-shell open settings` that hands
  off to the Settings window). A new-window launch always gets a row of its own.
- A row ends (is removed) when a window of the app opens (one window ends the oldest row it
  matches), when `hyprskeleton>>claimed,TOKEN,ADDR` arrives, or when the process has exited and
  no window came within 2 s (that one goes to `gave_up` first); at the exit itself a window
  already there ends it at once. A new-window row of an open app ignores the exit (the process
  hands the request to the running app and ends) and ends by a window or at 12 s.
- The plugin shows the card only if no window came within 150 ms; a quicker window
  is `claimed` then `released` with no `reserved`, and ends the row the same way.
- `hyprskeleton>>cancelled,TOKEN` (the user closed the card with the close-window binding while
  it held focus) ends the row and stops the app: its scope is stopped (systemd `StopUnit`, mode
  `replace`), which ends every process in it, children included. Not stopped when a mapped
  window's process is in that scope; a scope already gone (the app handed off and exited) is
  just forgotten.
- `launch.bring_back {desktop_id}` (internal, asked by `spawn` before a plain launch of an entry, no
  action, file or parameter, and by `dock.activate` before it opens another window of an open app): brings back the card of a waiting launch of that app that the person
  minimized. `{}` when there was one, and nothing is started; `not_found` otherwise.
- Commands `launch.started`, `launch.exited`, `launch.window_opened`, `launch.claimed`,
  `launch.slot_released`, `launch.cancelled`, `launch.card_shown` are internal (core's own
  modules tell them; a client's call is `unknown`). `hypr` passes on `openwindow` and the
  `hyprskeleton>>reserved` (as `card_shown`), `claimed`, `released` and `cancelled` lines.
- Every launch comes from one place: a new `.scope` unit in the user manager named
  as the XDG app-unit convention names one, `app-[LAUNCHER-]ID-RANDOM.scope` or
  `app-[LAUNCHER-]ID@RANDOM.scope` (ID systemd-escaped, RANDOM letters and digits), whose ID is
  an installed desktop entry, starts a launch once its start job is done: the scope's first
  process is its pid, the scope its unit (so a cancel stops it). Core's own scopes are named the
  same way and come through the same stream: `spawn.app`, `handlers.open`, `spawn.open` with a
  default app, `spawn.adopt`, the Settings window (`com.marslinux.settings.desktop`) and the
  explorer's window process (`com.marslinux.files.desktop`); so does a `spawn.cmd` as an app whose
  program is also an installed entry's id. Not followed by a dev core in observe mode.
- An entry with `DBusActivatable=true` that `spawn.app` (or `spawn.open`, `handlers.open`)
  starts on the session bus (3.0) is told by spawn itself: no pid, no scope, so no
  exit is followed and a cancel only ends the row. A failed call ends its row at once.

**Events**: none.

### 3.2 `hypr`
- Owns: Hyprland `.socket.sock` requests and `.socket2.sock` events (several readers are allowed,
  so a dev core can read beside the live shell).
- Lists `hypr.monitors {id: connector, focused: b, x, y, width, height: i, transform: i,
  scale: f, refresh: f, logical_width, logical_height: i, active_ws: i}` (`width`/`height` are Hyprland's
  pixel mode; `logical_*` are the size in layout pixels, rotated and scaled, rounded as Hyprland
  does), `hypr.workspaces {id: s(num), num: i, name: s, monitor: s, windows: i}` (special
  workspaces without an id skipped), `hypr.clients` (made only while followed; read again 250 ms
  after window, focus and layout events) `{id: address, class, initial_class, title, pid: i, workspace: s,
  focus_history: i, fullscreen: i, mapped: b}`. State `hypr.active {window: address?, class, title, fullscreen: i, pid: i?, opaque: b}` (`opaque`: Hyprland's prop, read again on `custom>>mars-opaque`).
  State `hypr.plugins {NAME: {FIELD: b}}`: each loaded Hyprland plugin by the name Hyprland lists,
  with what its `status()` says (mars-glass: `drawing`, its lens hooks are in); read again on each
  config reload and each `marsstatus>>NAME` line, `{}` while Hyprland can't be reached.
  State `hypr.pinch {serial: i, kind: "pinch"|"spread", monitor: s, down: b}` from the
  mars-pinch plugin's `marspinch>>` lines (not ready until the first gesture; a new `serial` is a
  new gesture even when it already arrives with `down: false`).
  Stream `hypr.swipe {phase: "move", monitor: s, from: i, to: i, shift: f}` and
  `{phase: "end", monitor: s}` from the mars-swipe plugin's `marsswipe>>` lines: where the
  swiped page is drawn. `shift` is how far it has moved in pages, positive toward the next
  workspace, past 1 while stretched; `to` the workspace sliding in, `from` while none exists
  yet (a new one, or a stretch at an end). `end` comes once the swipe is over (landed, cancelled, or
  its config reloaded), after Hyprland's workspace events, and is published in that order.
  Stream `hypr.rise {phase: "move"|"end", fingers: 3|4, travel: f, speed: f?, super: b}` from the
  same plugin's `marsrise>>` lines: three or four fingers moving up or down. `travel` is mm up
  since Hyprland took it for a swipe, 2 to 3 mm after they landed (down negative), `speed` mm/s at
  the lift (null until `end`), `super` whether SUPER was held at that start. The first move seen stands for the beginning.
  State `hypr.touchpad {touches: i}` from its `marstouch>>` lines: counts up when the touchpad is
  touched after a pause, and once a second while it stays in use (`power`'s input boost).
  Events are coalesced per loop turn.
- **As built:** `hypr.bar/CONNECTOR` (a family, 2.3), the bar's workspace slots on that output
  `{id: s(num), num, label, active: b, …}` (golden-tested; labels follow `bar.numbering`, 3.1y).
  `hypr.overview {monitor?}` cards carry `label` and `key` (what is typed to pick the card:
  its digit, `+` for the new card, null past 10); a window's `opacity` (0-1) is what Hyprland
  draws it at (Glass and window rules), which its capture leaves out. The model says whether
  its monitor is `focused`; a card carries `hidden {before: i, after: i}` (columns of a
  scrolling strip past each edge), a window `in_view: b`. `hypr.scroll_strip {side:
  "before"|"after", monitor?}` (acting) scrolls the focused monitor's current strip to bring
  the nearest hidden column in -> `{model, shift: f}` (px the columns moved); `failed` when
  nothing is hidden that way or the monitor isn't focused.
  **Acting:** `hypr.focus_window {address}` (`dispatch hl.dsp.focus({
  window = 'address:0x…' })`; an address that isn't `0x` + hex is `bad_request`),
  `hypr.focus_workspace {num}` (`… workspace = 'N' …`), `hypr.run_binding {keys}` (`eval
  mars_run_binding("KEYS")` 150 ms after the ask; the reply waits for it). Hyprland's answer
  other than `ok` is `failed` with its text. `--allow hypr`.
  **Shortcuts** (Settings > Shortcuts; files and rules: hypr/CONTEXT.md "Bindings"). A combo is
  canonical: `SUPER+CTRL+ALT+SHIFT+key`, modifiers in that order, key lowercase (`SUPER+q`,
  `SUPER+code:10`, `xf86audioplay`). Reading, works observing: `hypr.bindings` ->
  `{groups: [{name, bindings: [{description, combos: [[caps]], demo, id: s|null, keys: [combo],
  defaults: [[caps]], state: "default"|"changed"|"off"|"added"|"taken", editable: b, family:
  s|null (member range), family_modifiers: s|null, taken_by: s|null, added: {name, app|command}
  |null}]}], set_aside: b}` (`set_aside`: the TOML was unreadable and renamed `.broken`; true on
  the first reply after, this one or an edit's, then false); `hypr.shortcut_name {id?, modifiers: ["SUPER", …], keycode: n}` (keycode =
  the xkb keycode, Qt's `nativeScanCode`; no `id` = a new added shortcut) -> `{keys: combo (a
  family: its modifiers), caps: [s], refused: null|"needs_modifier"|"kept"|"used", by: s|null,
  sentence: s|null}`. Acting (`--allow hypr`, one at a time), each -> `{groups, set_aside,
  problem?}`: `hypr.shortcut_set {id, keys: [combo]}` (`[]` = off) or `{id, modifiers:
  "CTRL+ALT"}` (a family); `hypr.shortcut_add {id?, name, app | command, keys}` -> also `{id}`
  (`id` replaces that added shortcut); `hypr.shortcut_remove {id}` (added only);
  `hypr.shortcut_reset {id}` | `{all: true}` (keeps added). A taken or kept combo, an unknown,
  kept, gesture or mouse id, a family member, keys for a family, modifiers for a non-family,
  both or neither of `app`/`command`, an empty name, a bad app id or anything past the
  shortcuts file's limits (hypr/CONTEXT.md) is `bad_request` with a sentence. Stored combos are
  respelled on every write (the spelling a default on that key uses, else the keymap's name). `problem` is Hyprland's "Shortcuts: …" when it applied with one; any other answer
  but `ok`, no answer within 1 s included, is `failed` "Hyprland: …" (the files are written and
  apply at the next reload).
- Commands: `hypr.focus_workspace {num}`, `hypr.focus_window {address}`, `hypr.binds` -> rows with
  description, `hypr.run_binding {keys}` (via
  `hyprctl eval 'mars_run_binding("…")'`, 0.15 s after the launcher hid), `hypr.caret` ->
  `{active, x, y, w, h, why?}` (`j/marscaret` from the mars-caret plugin), `hypr.option {name}`,
  `hypr.set_opaque {pid, title, on}` (the Inbox window's `solid()`), `hypr.effect {…}` (requests to
  the effects plugin, fire-and-forget).

### 3.4 `notify`
- Owns: `org.freedesktop.Notifications` at `/org/freedesktop/Notifications` on the session bus
  (REPLACE + ALLOW_REPLACEMENT), the D-Bus activation file target (change:
  `SystemdService=mars-core.service`), its own session connection.
- Notification spec 1.2: capabilities, `GetServerInformation ("mars-shell","marsian","1","1.2")`, ids
  from 1 wrapping at 0xFFFFFFFF, `replaces_id`, sync hints (`x-canonical-private-synchronous`,
  `synchronous`, `x-dunst-stack-tag`), `NotificationClosed` reasons 1/2/3, `ActionInvoked`,
  `ActivationToken`, the VIA separator (U+2063), one-time code detection, urgency timeouts
  (4000/6000/0 ms), `transient`, `resident`, history of 50, DND.
- Pictures: `image-data` / `image-path` / a file `app_icon` -> core writes a 160 px centred square
  PNG to `$XDG_RUNTIME_DIR/mars/notify/<id>-<n>.png` off the loop.
- **Toast lifetime moves to core**, so it works with the ui closed and transient notes still close
  with reason 1: max 3, newest first, expiry timers, held while `notify.hold {on:true}` (pointer over
  the toasts), on release each gets max(1500 ms, half its remaining), no toasts while
  `notifications` is shown, none in a quiet time (below), opening the center clears toasts.
- List `notify.list {id, app, group, icons: [s], icon_is_app: b (an installed app's
  icon, not just any theme icon), picture: path?, summary, body (sanitised markup:
  b, i, u, links to http, https and mailto kept; img removed; br and newlines to spaces), actions: [[key, label]] (first 3),
  default: b, urgency: 0|1|2, critical: b, code: s?, resident: b, ts, key: s (whose it is, "" for
  Mars's own)}`.
  List `notify.toasts {id}` (ids into `notify.list`, plus transient notes that are not kept:
  those rows carry the full note; while others see the screen a row has the app's name and "New
  notification" or "Incoming call" in place of its words, and one of Mars's own its
  `said_to_others`).
- State `notify {dnd: b, dnd_until: i?, dnd_for: "morning"|i?, dnd_from, server: "owned"|"lost"|"starting", quiet:
  {holds: ["dnd"|"sharing"|"recording"|"mirroring"|"game"|"night"], night_ends: i?, waiting: i}?,
  missed: {count: i, hold: s?, text: s}?, calls: {apps: {KEY: M}, others: M, only_one_app_shares: b} (M {shows: b, rings: b,
  without_its_words: b}), while_sharing: b, night: {on: b, days: [mon…sun], from: "HH:MM", to:
  "HH:MM"}, while_locked: i, while_locked_apps: [{name, icon}]}` (`while_locked`: the kept notes that
  came since the session locked and are still there, 0 while unlocked or quiet; `dnd_for`: how long
  was asked for, null for until turned off; `dnd_from`: the last
  `notify.dnd`'s `from`, "" for a key or the front door, "saved" as read back at start).
- State `notify.code {code: s?, domain: s?, app: s, from: s, ts: ms, hidden: b}`: the newest one-time
  code of the last ten minutes, only `code: null` when there is none. `domain`: the only site it is for;
  `from`: its note's summary; `hidden`: others see the screen, so don't draw it. notify/CONTEXT.md.
- List `notify.apps {id: KEY, name, icon, count: i, level: "show"|"quiet"|"off", until: i?, sound: b,
  stays: b, in_quiet: b}`: who sent something in the last 7 days or has a choice, busiest first.
  Made only while followed; `ready: false` before its first publish.
- **Quiet times:** DND, a screen shared, recorded or mirrored, a game in front, the night. Any of them
  holds every app's notes back, critical or not, unless the app's choice says `in_quiet`; Mars's own
  critical notes and its timers always show. When the last one ends, one line and one OSD pill say how
  many came. notify/CONTEXT.md has the rules.
- Commands for the choices: `notify.app {key, level?, for_s?, sound?, stays?, in_quiet?}`,
  `notify.choose {while_sharing?, night?, night_days?, night_from?, night_to?}`, `notify.lift {}` (Turn
  Off for Now: what holds at this moment, never DND). **Any client may send them**, like every other
  setting: Settings is a `ctl` client itself, and a program running as the user could write the files
  directly. Values are bounded and refused with `bad_request`, never clamped: `key` 1 to 100
  characters, `for_s` 1 to 604800 and only with `level` quiet or off, `HH:MM` times that differ, at
  least one day; `failed` past 500 apps. No key reaches Mars's own notes.
  `notify.count {key, name, icon?}` (a note the module showed itself) is `denied` to clients.
- Commands: `notify.dismiss {id}` (reason 2), `notify.dismiss_latest`, `notify.dismiss_all`,
  `notify.clear`, `notify.clear_group {group}`, `notify.dnd {on?|toggle, for_s?, until?: "morning" (the next 8:00), from?}` (OSD pill
  when the center is not shown; the center's button sends `from: "center"`), `notify.invoke {id, key, token?}` (emits `ActivationToken` when a
  token came, then `ActionInvoked`; dismisses unless resident; the ui creates the token because it
  needs a Wayland surface), `notify.copy_code {id}` (wl-copy + OSD "Copied CODE"), `notify.hold {on}`.
- Internal API for other modules (no bus round trip, and no deadlock on our own server):
  `post(app, summary, body, icon, urgency, key, actions) -> id`, `on_action(id, fn)`,
  `notify.incoming` hooks (`hooks.rs`, with the 300 ms "maybe"). Replaces `notify-send` in the power and VPN
  daemons, setup, timers, Bluetooth errors, the doorbell.
- Stored: `~/.local/state/mars/notifications.json` (DND, the night turned off, the apps' choices),
  `notification-counts.json` beside it (names and counts per day), settings.toml's `[notifications]`
  (`while_sharing`, `night*`). History is not stored.
- **Acting:** the real name is served by the live profile and by a dev or
  test core with `--allow notify`; otherwise `org.mars.DevNotifications`. Dismiss, clear, invoke,
  DND and copy_code act on the name served.
- **As built:** `notify.post {app, summary, body, icon, urgency, key, transient,
  suppress_sound, flashes (false: no flash for it, as for a card that answers what the person just did or one whose ring
  flashes), no_toast (only into the panel, no pop-up and no sound), actions: [[key, label]], answer_to, closed_to, shows_in_quiet, said_to_others:
  {summary, body}?}`: `answer_to` (a verb,
  from a module only) is told `{id, key}` when one of the note's actions is invoked, `closed_to` (the
  same) `{key, answer: key?}` once when the note is gone, whatever took it away (`key` the post's own,
  `answer` the action's). `said_to_others` is what others may read of a note with words the person typed or named, and
  replaces them while the screen is shared, recorded or mirrored; a note that passes a quiet time
  with such words must send it. A note posted this way
  by a module is Mars's own; `shows_in_quiet` lets one that isn't critical through a quiet time. A `default` key is a
  click on the note's body, not a button.
- **As built:** `notify.withdraw {key}` closes the live note posted under that
  key, as its app would; nothing under the key is not an error. `power` withdraws its
  low-battery warning when the charger goes in.

### 3.5 `polkit`
- Owns: `org.freedesktop.PolicyKit1.AuthenticationAgent` at `/com/marslinux/Shell/PolkitAgent` on its
  own system bus connection; registration for this session (retry every 30 s while another agent
  holds it, log once); re-register when polkitd restarts.
- PAM: the helper socket directly (below). Identities `unix-user` /
  `unix-group`, mine preferred; `program` from `command_line`, else `program`, else null.
- Prompts kind `auth` (2.9). Wrong password: `error` + `failed` rises + a new conversation starts.
  Empty answers are refused by core too (faillock), not only by the ui. Failure replies
  `org.freedesktop.PolicyKit1.Error.Cancelled` "The authentication was dismissed".
- Commands: `prompt.answer`, `prompt.cancel` and `prompt.password {id}` → `{}` once the
  request's next conversation started (`starting`), with no offer of the touch: only for a polkit
  row in `touching` (`bad_request` otherwise), `not_found`. It needs no root call. `prompt.cancel`,
  polkitd's CancelAuthentication and the ui-gone give-up close the conversation and answer
  `Error.Cancelled`.
- Fingerprint step (the administrator prompts switch, 3.1o4): Mars's PAM stack runs pam_fprintd
  only for a conversation the root side offered it to, once (`offer-touch` on
  `/run/mars/fingerprint.sock`, for the caller's own uid while its graphical session is active
  and local at the seat, asked from that session or the user's manager), and only when that
  conversation is the asking process's own (the gate matches the helper unit's peer pid and pidfd
  id to the offer); any other conversation, another agent's included, asks the password.
  Core asks the offer before a conversation that may take a touch: the switch on, not locked,
  fewer than ten misses in a row, the request's user mine, and Use Password not picked for that
  request. A refused or unanswered offer opens the conversation anyway (a password prompt). An
  offer granted but not taken (its request ended, or the lock came while it was in flight) may
  still be taken for 10 s: no conversation without an offer of its own opens until 12 s after it,
  and a request the lock met that way opens as a password prompt then. A
  match passes pam_faillock `authsucc`, clearing earlier failed logins. The step is found by the
  gate's PAM_TEXT_INFO `mars-fingerprint` (never shown): touching starts at the next
  PAM_TEXT_INFO, every PAM_ERROR_MSG in it is a miss and pam_fprintd's own texts are never shown;
  the last line before a prompt says why it ended (ERROR: misses, INFO: timeout).
- Locked (`lock` or `unlock` in `ui.shown`, or `session.locked` / `session.sleeping`): no offer
  is asked, so conversations are password prompts and the socket isn't called. A row in the
  fingerprint step when the lock comes, or whose step `prompt.password` left behind is still
  running (its helper hasn't closed the socket), is ended with `Error.Cancelled`, as a cancel; so
  is a step that starts while locked.
- Ten misses in a row across prompts with no approval between: no offer is asked (password only)
  until an approval resets the count (in memory only).
- Never run unattended (8.2).
- Pure Rust, no libpolkit-agent and no GLib thread: polkit 128's `polkit-agent-helper-1` is not
  setuid but socket-activated, and core speaks its line protocol over `/run/polkit/agent-helper.socket` (modules/polkit/CONTEXT.md).
  State topic `polkit {agent: "observing"|"registered"|"waiting", why}`. Prompt phases
  `waiting`, `starting`, `asking`, `checking`, `touching`. Acts only where it may (`--allow polkit`).
- The row carries `action` (the polkit action id) and `requester`
  `{app, icon, process, pid, command}`: the process polkitd names in `polkit.subject-pid`, its
  app found from its systemd app scope (`null` app when it runs outside one).

### 3.5a `keyring`
- Owns: `org.gnome.keyring.SystemPrompter` and `org.gnome.keyring.PrivatePrompter`
  (`/org/gnome/keyring/Prompter`, gcr's internal prompter interface) on its own session-bus
  connection, asked for with replace + allow replacement, queued behind another prompter. A
  monitor connection sees only `Secret.Prompt.Prompt` and `Secret.Service.Unlock` calls, to name
  the app asking and the keyring.
- Prompts kind `auth` with `source: "keyring"`, `purpose` (`unlock`, `create` or `change`),
  `title`, `message`, `keyring` (the collection's id, or null), `requester` (or null),
  `continue`/`cancel` labels (null: the sheet's own), `ask {echo, new}` (null for a yes/no
  `confirm: true`), `blank_confirm` (true for the confirm that follows an empty new password:
  gnome-keyring's "store passwords unencrypted?"), `choice {label, chosen}` (or null), `error`
  (gnome-keyring's warning) and `failed`. No `action`. `prompt.answer {id, text, chosen}`:
  `text` for a password prompt (not empty, except for a new password), ignored for a confirm;
  `chosen` when there is a choice. The password reaches gnome-keyring only through gcr's secret exchange.
  `prompt.cancel` answers "no".
- State topic `keyring {prompter: "observing"|"ours"|"waiting"}`. Acts only where it may.

### 3.5b `tripwire`
A group this account gained is asked about, Confirm or Undo (modules/tripwire/CONTEXT.md; the
root side is `/etc/mars/tripwire`). No topic of its own: one `prompts` row per change.
- Source: `/var/lib/mars-tripwire/users/UID/pending` (UID core's own), `[{group, at}]` (`at`
  seconds), written whole by root. Followed by inotify; a row comes for each change in it and an
  asking row goes when its change leaves the file (answered elsewhere, or the group was lost).
- Prompts kind `group.added` {group, title, meaning, grave: b, at: ts, phase: "asking"|
  "confirming"|"undoing"|"confirmed"|"removed"|"failed", note: s|null, error: s|null}. Core makes
  `title` ("Your account was added to “docker”"), `meaning` (one line of what the group allows; a
  plain line for a group it doesn't know) and `note` (null until answered; then only what is
  certain: "Confirmed. Your account keeps this access." / "Removed. Anything already started
  with it keeps it until you log out."). `grave`: the group reaches the whole computer or
  watches the person (wheel, docker, input, video, adm...).
- `prompt.answer {id, choice: "confirm"|"undo"}` → `{}` once the root side did it (`confirmed`
  or `removed`); only for an `asking` or `failed` row (`bad_request` otherwise). Root answers in
  fixed codes (`ok confirmed|removed`, `refused not-a-request|not-a-person|not-set-up|
  not-pending`, `failed undo`) and core words each: a failure puts the row in `failed` with
  `error`, and replies with the same words (`failed`; `unavailable` "This can't be answered yet:
  run setup.sh." with no root socket or `not-set-up`; `denied` "The system refused the answer."
  for another refusal). Root's own text is never shown. After `not-pending` core reads the file
  again, so a change no longer in it goes.
- `prompt.cancel {id}` puts an answered row away (the sheet's Done). A `failed` row is set aside
  instead (the sheet's Later): gone until a change it hasn't seen is waiting or core starts
  again. An `asking` or in-flight row is `bad_request` "Answer it first: Confirm or Undo.". Not
  acting: no rows are published and every command is `denied`.

### 3.5c `pinentry`
GnuPG's passphrases, for the `mars-pinentry` program gpg-agent runs (core/pinentry). No topic.
- Commands, from a ctl client and with an id only (`denied` / `bad_request` otherwise):
  - `pinentry.begin {pid: i|null}` → `{}`: opens the caller's session, or replaces it. `pid` is
    the process gpg-agent works for. `unavailable` with no ui, `denied` where core may not act.
  - `pinentry.ask {kind: "passphrase"|"confirm"|"message", description, prompt, error, ok, cancel,
    new: b, refusable: b, pid}` (text or null) → when the user answers, with no timeout: `{text}` for a
    passphrase, else `{}`. `canceled` when dismissed, `denied` when refused. `bad_request` with no session, for an
    unknown kind, or while one is pending.
  - `pinentry.done {}` → `{}`: takes the session's row away and cancels a pending ask. The session
    stays. It ends with the caller's connection, which takes the row too.
- Prompts kind `auth` with `source: "gnupg"`, `purpose` (`passphrase`, `pin`, `new`, `confirm` or
  `message`), `message` (the description, up to 1000 letters, with its line breaks),
  `requester` (or null), `continue`/`cancel` labels (or null), `phase` (`asking`, or `checking`
  from an answer until the next ask), `ask {echo: false, new}` (null for a confirm or message,
  which have `confirm: true`), `error` and `failed` (rises when a passphrase is asked again with
  an error). The caller's text is shown as plain text: control and bidi characters are dropped
  and lengths capped.
- `prompt.answer {id, text}`: `text` for a passphrase, one line, not empty unless `ask.new`
  (`bad_request` otherwise); ignored for a confirm or message. `prompt.cancel {id, refused}` also puts a
  `checking` row away; `refused: true` is the No of a `refusable` confirm.

### 3.5d `share`
Which screen, window or area an app shares, for the `mars-share-picker` program
xdg-desktop-portal-hyprland runs (core/sharepick). No topic.
- `share.pick {windows: [{handle: u32, address: "0x…", class}], screens: [connector]}`, from a
  ctl client with an id only, no timeout. `windows` and `screens` are what the portal offers. →
  when the user picks `{target}`, never remembered for a next time, `target` one of `{kind: "screen", output}`, `{kind: "window", handle}`,
  `{kind: "region", output, x, y, w, h}` (whole logical px, on that screen). `canceled` when
  dismissed or the caller left, `busy` while another pick is up, `unavailable` with no ui (and
  30 s after the ui left mid-pick), `denied` where core may not act.
- Prompts kind `share` {requester: {app, icon, process, pid, command, site?}|null,
  screens: [{name, width, height, focused: b, active: i, workspaces: [{num, label, key, windows:
  [{handle, app, icon, x, y, w, h} | {late: true, app, icon, x, y, w, h}]}]}]}. `requester` is the app whose ScreenCast `SelectSources` call came up to
  3 s from the pick, and may arrive by an update. A screen's `workspaces` are its own with a window
  in view, and the active one; a `late` window opened after the portal made its offer, has no
  handle and can't be chosen; windows run bottom to top, in the screen's logical
  px. `screens` is updated when a screen's workspace or its windows change (the ui moves between them with
  `hypr.focus_workspace`); each screen's workspace and the focus are put back when the pick ends.
- `prompt.answer {id, target}`: `target` as above, checked against what was offered
  (`bad_request` otherwise, the row stays); an area is kept on its screen and rounded.
  `prompt.cancel {id}`: nothing is shared.

### 3.6 `wifi`
- Owns: iwd object manager on the system bus; the iwd Agent at `/com/marslinux/shell/wifi_agent`
  (re-registered when iwd's name owner changes; `AlreadyExists` ignored); the SignalLevelAgent at
  `/com/marslinux/shell/bar_signal` with floors -60, -67, -74, -81; children `ip -j addr|route`,
  `resolvectl dns` (3 s each; netlink later if wanted); the captive portal probe
  `http://nmcheck.gnome.org/check_network_status.txt` (5 s, re-checked after 300 s).
- State `wifi {state: "loading"|"noiwd"|"nodevice"|"off"|"connecting"|"disconnecting"|
  "disconnected"|"connected"|"roaming"|"ap", powered: b, can_host: b, scanning: b, network: {id, name, bars: i,
  dbm: i?}?, joining: s?, portal: b?, subtitle: s, error: s?, bar: {glyph, tooltip}}`.
  List `wifi.networks` (subscribed while the panel shows) `{id: path, name, security: s,
  known: b, open: b, enterprise: b, bars: i, dbm: i?, joining: b, asking: b, error: s?, sub: s?,
  tooltip: s}`, ordered (known first; strongest first; re-sorted only when the set of
  networks or the set with levels changes; joined one left out). List `wifi.saved` (**As built:**
  was `wifi.known`) `{id, name, hidden: b, auto: b, sub: s, kind: s, joined_at: ts?}` (`sub` has no age; the ui adds `Format.joined`). State `wifi.link` (subscribed on the details or main page; core
  polls every 2 s / 6 s, by the topic argument `wifi.link/details|main`) `{signal, band,
  speed, security, connected_for, ip4, ip6?, router, dns, bssid}` as display strings. **As built:** plus `live {address, mask, router, servers: [s]}`, the same addresses as plain values ("" or [] when there is none; servers without resolvectl's `#name` or `%ifname`), which the Configure IP and Configure DNS pages start from.
- Commands: `wifi.power {on}` (Adapter first, then Device), `wifi.scan`, `wifi.join {network}`,
  `wifi.join_hidden {name, password}`, `wifi.disconnect`, `wifi.forget {known}`,
  `wifi.autojoin {known, on}`, `wifi.wps {on}`, `wifi.signin {token?}` (forget the portal result, open
  `http://neverssl.com`). Per-row errors show for 8 s.
- Prompts `wifi.passphrase`; wrong password re-asks with "That password didn't work. Try again."
- Inside core it gives `vpn` the SSID (replacing `gdbus monitor` and `busctl`) and the launcher
  its Things.
- State `internet {online}`: networkd's `OnlineState` isn't `offline` (networkd unreachable counts
  as online). Watched only while followed. Settings pages follow it while something on them
  couldn't be downloaded, to ask again once it is back.
- **As built (portal):** `portal: true` in `wifi` is set by the probe above, run from the link
  poll (panel showing, joined), through media's curl `Http`; cleared on the online answer, an
  error, or leaving the network; `wifi.signin` makes the next poll ask again.
- **As built (read-only):** topics `wifi`, `wifi.networks`, `wifi.saved`, `wifi.link` (no page
  argument), `wifi.bar {kind, name, bars, hotspot, glyph, tooltip}` (glyph and tooltip show a cable while
  one carries the traffic; the rest stays Wi-Fi's) and `wifi.hotspot` (the
  hotspot's read side; its password stays out of every topic, 5.3). Core composes every text and
  glyph; rows carry their details-page fields (an addition to this section). A core that only observes
  registers no agent and does not scan. `vpn` reads the
  SSID from `wifi.bar` (kind `connected`).
- **Acting:** in a core that may act: `wifi.power {on}`, `wifi.scan`,
  `wifi.join {network}` → `{joined: b, error?}` once Connect ends (no timeout; a wrong password
  asks again under the same reply; row errors are not `failed`), `wifi.disconnect`, `wifi.forget
  {known}`, `wifi.autojoin {known, on}` (`{}` or `failed`, also `error` in `wifi` for 8 s). The
  agent at `/com/marslinux/shell/wifi_agent` (registered whenever iwd appears) puts up
  `wifi.passphrase {network, name, note}` only while `wifi` is shown. Rows `joining`, `asking`,
  `error` (8 s).
- **As built (QR codes):** `wifi.join_code {text}` (the text of a `WIFI:` code) → `{}` once joined
  (or already on it), no timeout; `failed` with a sentence (not a Wi-Fi code, out of range, wrong
  password, WEP, a work account, Wi-Fi off), `busy` while another code or hidden join runs,
  `aborted` when another join took over. A network not in the list is scanned for first (up to 20 s).
  No prompt. `wifi` carries `joining` (name or null).
- **As built (network settings):** state family `wifi.settings/KNOWN` (KNOWN: a `wifi.saved`
  row's id, one encoded segment) `{ready, configurable, private, has_password, managed, ip:
  {manual, address, mask, router}, dns: {manual, servers: [s], max: i}}` (`max`: how many
  servers the helper takes, 0 until read), read from `/usr/lib/mars/root/wifi-network`'s `status` when
  opened and after each change, in any core (a read that met no answer is tried once more).
  `ready` turns true once the helper answered; `configurable: false` when it isn't set up,
  refused the read or failed (the rest then means nothing). Acting, no timeout (a change or the
  password may wait on an admin's password): `wifi.private {known, on}`, `wifi.configure_ip
  {known, manual, address?, mask?, router?}`, `wifi.configure_dns {known, manual, servers?}` →
  `{}`, `failed` with a sentence (the helper's, or core's for a value with a space, an empty
  field or no servers), `denied` (dismissed), `busy` while another change runs;
  `wifi.password {known}` → `{password, qr: [rows]}` (`qr` as `hotspot.qr`'s `rows`, empty if
  qrencode failed), `busy` while another password ask runs. A change to the joined network
  takes effect at once: `private` rejoins (shown as joining throughout; a failure is `error`
  "Couldn't rejoin: …"), ip/dns re-read `wifi.link`'s addresses on each poll while they settle.

### 3.7 `hotspot`
- Owns: `~/.config/mars/hotspot.json` (0600, atomic, re-read before every change, defaults on
  first use), watches of `/run/mars-hotspot/state.json` and the settings file,
  `systemctl start|stop --no-block mars-hotspot@USER.service`, `iw dev ap0 station dump` with
  `/run/mars-hotspot/leases`, reads `/var/lib/mars-hotspot/USER.json`, the doorbell (through
  `notify.post` with Allow/Block, sync key `mars-hotspot-MAC`, dismissed = not rung again), QR
  matrices through `qrencode -t ASCII` (cache of 8).
- State `hotspot {installed: b, state: "off"|"starting"|"stopping"|"on"|"waiting"|"error",
  subtitle: s, summary: s, error: s?, name, password, vpn: b, approve: b, pending: [{mac, name}],
  clients: [{mac, name, ip, down, up (bytes), tooltip, pass: b}], blocked: [mac], passes: [{id,
  password, used: b, device: s?, sub: s}]}`. Polling of clients only while the hotspot page is
  shown (2 s) or the main page (6 s).
- Commands: `hotspot.power {on}` (8 s "Couldn't start"), `hotspot.set {name?, password?, vpn?,
  approve?}` (validation strings of `hotspot.check`), `hotspot.allow|block|unblock {mac}`,
  `hotspot.pass_new` -> `{id}`, `hotspot.pass_remove {id}`, `hotspot.random_password`,
  `util.qr {text}` -> `{rows: [s]}`.
- Root: unchanged (`/usr/lib/mars/root/hotspot`, its unit, the polkit rule).
- **As built:** the `wifi` module owns it; the hub routes `hotspot.*` there. `can_host` (in `wifi` and
  `wifi.hotspot`): the Wi-Fi card can be an access point (iwd's `SupportedModes`), which the hotspot and
  mars-link's Direct Wi-Fi link both need; the ui and the launcher offer neither without it. `wifi.hotspot` is the
  short form (no password) for the main page and the launcher. **As built (acting):** topic `hotspot {state, running, subtitle, summary, error?, pending, clients,
  blocked, name?, password?, vpn?, approve?, passes?}` (the last five once the settings file
  exists; `error` is also, while off, why a run since the last start gave up, whoever started
  it); `hotspot.power {on}` answers once state.json agrees, with that reason, or after 8 s;
  `hotspot.set`,
  `allow|block|unblock {mac}`, `pass_new` -> `{id}`, `pass_remove {id}`, `random_password` ->
  `{password}`, `hotspot.qr {text}` -> `{rows}` (was `util.qr`). `installed` isn't published.

### 3.8 `bluetooth`
- Owns: BlueZ object manager; `org.bluez.Agent1` at `/com/marslinux/shell/bluetooth_agent`, registered
  whenever `org.bluez` gets an owner (never RequestDefaultAgent; BlueZ queues it as a default), answering only bluetoothd's name
  owner, and only for a pairing core started or code questions of a device core is connecting; discovery
  (`SetDiscoveryFilter {DuplicateData:false}` + `StartDiscovery`) while `bluetooth` is shown and the
  adapter is on.
- State `bluetooth {state: "loading"|"nobluez"|"on"|"off"|"blocked"|"turning-on"|"turning-off"|
  "unavailable", reason: s?, discovering: b, subtitle: s, error: s?, note: s?, looking_again: b?, bar: {glyph, tooltip}}`.
  List `bluetooth.devices {id: path, group: "mine"|"other", name, address, icon: s, glyph: s,
  kind: s, connected: b, wired: b, battery: i?, charging: b, low: b, critical: b, seconds: i?, busy: "connecting"|"disconnecting"|"pairing"|"forgetting"?, error: s?, forgot: b?, product: {id: s?, brand, name, kind: s?, picture: path|"", intro: path?, extension: s?}?}`
  ordered (mine: connected then name; others: RSSI, re-sorted only when the set changes;
  unnamed and blocked hidden, except an unnamed advert in pairing mode (Fast Pair, Samsung, Apple), listed by its product's name;
  an advert whose classic twin is listed is hidden, and of two Galaxy Buds of one pair one is listed). A recognised device's `kind` and glyph are
  its product's; an unpaired one's `sub` is its brand when the name doesn't say it. A paired device
  whose `UUIDs` hold a control service the index lists (mars-devices `services`) takes that
  service's extension when its product has none. Every device without a product gets `product {id: null,
  brand: the service's or "", name: the row's name, kind: the row's kind, picture: the generic shape,
  intro: null, extension: the service's or null}`, so no model is made up; its kind is the service's one category, else
  what its type code and name say (bluetooth/CONTEXT.md, "Likely kind"), else BlueZ's with the "other" picture. `intro` is a paired device's animation, once it is on disk. Errors shown 8 s.
  `wired` is a paired device that is not connected but is on a USB cable, seen by the battery the
  kernel shows for its address (a DualSense); its extension runs as for a connected one.
  `connected` (here, in `bluetooth.bar` and in `bluetooth.paired`) is the classic link's for a device that plays over classic
  audio and has no LE Audio, so its LE link alone doesn't count; any other device's is `Device1.Connected`. `name` leaves out a
  trailing " [LE]" of the name the device sent (bluetooth/CONTEXT.md).
- Commands: `bluetooth.power {on}`, `.connect|.disconnect|.pair|.pair_again|.forget {device}`,
  `.cancel_pair`, and the front door's by-name form. Prompts `bt.*`.
- `bluetooth.power {on: true}` in state `blocked` lifts the radio's soft block first.
- The sleep hook's power-off stays root's.
- **As built (read-only):** + state `bluetooth.bar {kind, devices: [s], glyph, tooltip}`; a core that only observes has
  no agent and no discovery (the "other devices" are BlueZ's memory).
- **Acting:** in a core that may act: `bluetooth.power {on}`, `.connect|
  .disconnect|.pair|.forget {device}` (`busy` when the row is busy), `.cancel_pair`, and
  `bluetooth.front` (`send bluetooth connect|disconnect|pair|forget NAME`). Replies: connect
  `{connected, error?, forgot?}`, disconnect `{disconnected, error?}`, pair `{paired, error?}` (answered
  when Pair ends; Trusted and Connect follow), power and forget `{}` or `failed` (also `error` in
  the state for 8 s). Rows `busy: "connecting"|"disconnecting"|"pairing"|"forgetting"`, `error` (8 s). A connect
  that fails because the device lost its key marks the row `forgot: true` ("It forgot this
  computer") while it stays paired and not connected; `.pair_again` forgets it (row `busy:
  "forgetting"`), says `note` ("Put “NAME” in pairing mode to pair it again.", with `looking_again: true`) and pairs it once
  discovery finds it at its path with the panel shown, within 2 min (else `error`); `.cancel_pair`
  stops it (`.cancel_pair {device}` stops only a pairing of that device); replies `{}` or `failed`. Prompts `bt.confirm|pin|passkey` {device, name, code,
  again}, `bt.passkey_shown|pin_shown` {device, name, code, entered, again}; `again` when the
  device is still paired here. Discovery while `bluetooth` or `bluetooth-nearby` shows.

### 3.8.1 `bluetooth-nearby`
- Owns: a BlueZ AdvertisementMonitor1 for pairing-mode adverts (Fast Pair, Samsung, Apple) at
  `/com/marslinux/shell/bluetooth_nearby` (registered only in a core that may act, only when
  bluetoothd runs with `--experimental`). Feature `bluetooth-nearby` switches it off.
- State `bluetooth-nearby {on: b, step: "offered"|"connecting"|"connected"|"failed", device: path,
  name, full_name, brand, kind, picture: path, intro: path?, error: s?}`: one card, for a close
  unpaired device in pairing mode, unless `.dismiss` declined that product this session. It comes up
  to a second late while its pictures are fetched.
- Commands: `bluetooth-nearby.connect` (pairs the classic twin found within 8 s, else the advert, at once when the advert comes from a public address,
  through `bluetooth.pair`), `.dismiss`.

### 3.8.2 `bluetooth-controllers`
- State `bluetooth-controllers {users: {ADDRESS: "game"|"steam"|"other"}}`: who holds each PlayStation
  controller's hidraw node open, the address in upper case. One nobody holds is left out, an
  extension never counts, and of several holders a game comes first, then Steam. Looked for only
  while the topic is followed, else `{users: {}}`. No commands. For an extension, whose unit can't see
  what other programs hold open (bluetooth/CONTEXT.md, "Who uses a controller").

### 3.9 `audio`
- Owns: one PipeWire client over PipeWire's native protocol in pure Rust (`audio/pw.rs`, no
  libpipewire, no GLib); WirePlumber's two rules (default nodes, cubic volume scale) are
  reimplemented. Writes go through `wpctl`.
- State `audio {ready: b, connecting: b, sink: {node: i, name, volume: f, muted: b}?, source: {…}?,
  bar: {glyph, tooltip}}`. Lists `audio.sinks`, `audio.sources` `{id: node name, node: i, label,
  icon: s, default: b}` (only plugged-in ports and no `node.link-group` unless default; duplicate
  labels numbered), `audio.streams` (subscribed while the Sound
  panel or media panel shows, or Accessibility's Easier listening is open with Same sound on) `{id, node: i, label, detail: s?, icons: [s], volume: f, muted: b,
  pid: i?, running: b}`.
- Commands: `audio.set {node|kind, volume?, mute?}` (fire-and-forget latest wins while dragging;
  up from muted unmutes), `audio.nudge {kind, by: f}` -> `{value, before, muted, push}` (cap 1.0,
  "push" at the ends), `audio.toggle_mute {kind}`, `audio.default {kind, name}`.
  The pending-echo guard (0.5 s) stays.
  **As built:** no `settings` any more: Sound Settings… (pavucontrol) is gone.
- **Acting:** `audio.set {node|kind, volume?, mute?}`,
  `audio.toggle_mute {kind}`, `audio.nudge {kind, by}` (clamped 0..1) -> `{}`, `audio.default
  {kind, name}`, all through `wpctl` (set-volume, set-mute, set-default by node id); a write
  shows in the topics before the reply and holds until PipeWire echoes it or 0.5 s pass. No
  default: `not_found`; PipeWire away: `unavailable`. The OSD reads the topic for its levels.
- **As built (effects):** state `audio.effects {devices: {node name: {preset, edited:
  b, rack: [stage]}}, presets: [s], ranges: {kind: {field: [min, max]}}, running: node name?,
  live: b, missing: [s], failed: s?}`, one entry per offered output. A stage is `{on: b, kind,
  …fields}`: `width {side}`, `bass {amount, up_to}`, `exciter {amount, from}`, `equalizer {input,
  bands: [{shape: bell|low_shelf|high_shelf|high_pass|low_pass|notch, freq, gain, q}]}`,
  `compressor {threshold, ratio, knee, attack, release, makeup}`, `multiband {low_until,
  high_from, bands: [3 × {on, threshold, ratio, attack, release, makeup}]}`, `limiter {input,
  ceiling, release}` (dB, Hz, ms). Commands (acting) -> `{}`: `audio.effects.preset {device,
  preset}`, `audio.effects.set|insert {device, path, value}`, `audio.effects.remove {device,
  path}`, `audio.effects.move {device, from, to}`; `path` is a JSON pointer into the rack
  (`/2/bands/1/gain`, `/-` appends; an inserted stage starts from its kind's values). Numbers are
  clamped to `ranges`; anything else that doesn't make a rack is `bad_request`. Setting a whole
  stage (`/3`) to `{kind}` resets it. Also `audio.effects.output {device, balance?, loud?}`,
  `.save {device, name}`, `.update {device, name}`, `.rename {name, to}`, `.forget {name}`, `.undo` (own presets, exactly as `camera.*` in 3.1g, the rack in place of the values), `.bypass {on, input?}`; `output` also takes the microphone's `boost` (dB, 0..24) and `hear`. `same_sound`: the same sound in both ears
  (3.1i1) is on, for whichever output is the default. Device
  entries add `balance`, `loud`, `curve` (97 points, dB), `handles` (per stage: `[[freq, dB]]`
  for an equalizer), `transfers` (per stage: output dB for inputs `transfer_range` in 2 dB steps,
  compressor and limiter); `preset` is null when the rack is no preset's; top level adds `own_presets` (in the order they were made), `undoable`, `bypassed`.
- **As built (privacy):** state `audio.in_use`, who reads a microphone, and the command
  `audio.microphones {mute}` that mutes every microphone read (3.17c).
- **As built (apps):** list `audio.recording` (apps using a mic, rows as
  `audio.streams`; a browser's row may carry `site`, then also its `title`); stream rows add `balance` (-1 left .. 1 right) and `target` (the output or mic
  the app was sent to, else null) and `serial` (PipeWire's object serial). Commands `audio.route {node, to?}` (no `to`: follow the
  default), `audio.balance {node, balance}`.
- `audio.same_sound {}` (from accessibility only, 3.1i1) reads that choice again. While it is on, `running` and
  `live` are set for a device without effects too.

### 3.1u `terminal`
- Settings > Terminal: each shell's prompt and the terminal's rows. Kept in settings.toml's
  `[terminal]`, a key only for a row that was changed, and for Ghostty's rows only while the pick
  isn't the person's own value anyway: `prompt` (zsh), `prompt_fish`,
  `prompt_bash`, `text_size` (`small`|`default`|`large`|`larger`), `cursor` (`block`|`bar`|`underline`),
  `cursor_blink`, `suggest`, `colour`, `copy_on_select`, `right_click` (`menu`|`paste`),
  `notify`, `notify_after` (10|60|300 s), `ask_before_closing`.
- The shell is the login shell in the user database (never `$SHELL`), read each time a topic
  is followed. All three topics are made only while followed.
- State `terminal.prompts {shell, listed, default, columns, prompts: [{id, last, lines}], own?}`:
  `shell` the program's name; `listed` false for a shell without a list (then `default` is `""`,
  `columns` 0, `prompts` empty). zsh, fish and bash read the repo's `theme/prompts/prompts.json`,
  `fish.json` and `bash.json` (the folder is watched); a missing or malformed file is an empty
  list and a log line. In `lines` (recorded terminal cells, `theme/prompts/record`) the recorded
  user `alice` and host `laptop` are swapped for this machine's `$USER` and short hostname (cut
  to 16 characters with `…`; a blank gap before a right-hand part of the line shrinks or grows
  to keep that part in place). `own {file, by: "prompt"|"prompt_command"}` is there when the
  person's start-up files set a prompt of their own.
- State `terminal {shell, prompt, text_size, cursor, cursor_blink, suggest, colour,
  copy_on_select, right_click, notify, notify_after, ask_before_closing}`: what is in effect.
  `prompt` is the shell's pick, else its list's `default`, `""` without a list. `text_size` is
  `small`|`default`|`large`|`larger`|`other`, `cursor` `block`|`bar`|`underline`|`other`,
  `right_click` `menu`|`paste`|`other`, `notify_after` any number of seconds. What was not chosen
  here is the person's own Ghostty's (`ghostty +show-config` without our file), Mars's defaults
  when Ghostty can't be asked. Asking takes up to a second, so the state first has the last values
  known, then the new ones.
- State `terminal.lines {theme, terminal, bash, zsh}`: the lines the person's own files need for
  Mars's settings to reach them, each `{file, lines: [{text, does}]}` (the file with `~/`) or null:
  nothing is missing, or core can't tell. `theme` (colours and the code font), `terminal` (the rows
  of Settings > Terminal) and `bash` (its prompts; null for another login shell) go at the end of
  the person's own Ghostty config, `zsh` (null for another login shell) at the top of `~/.zshrc`.
  `does` is `loads_ours`, or for a line that undoes something in the way: `lets_go_of_the_font` (a
  font set there; with `theme`) or `lets_go_of_the_cursor` (the one Ghostty's prompt draws; with
  `terminal`). Looked for again as the files change. The state first comes once the first look has
  ended; later follows start from what was last found.
- Command `terminal.prompt {id}` → `{}`: picks for the login shell, saved at once (a running
  trial gets it too). No `id` → `bad_request`; an id the shell's list doesn't have →
  `not_found`, nothing written; a fish file in the way that Mars didn't write → `failed`, naming
  it. Acting.
- Command `terminal.set {KEY: value, ...}` → `{}`: any of the keys from `text_size` to
  `ask_before_closing`. No key, an unknown one or a wrong
  value → `bad_request`, nothing written; a fish file in the way → `failed`. `suggest` and `colour` start a theme apply (mars-theme
  writes them into `~/.config/mars/theme/zsh`). Acting.

### 3.1v `corners`
- The corner radii of the shell and of Hyprland's windows, in px: the repo's
  `theme/corners.toml` (found as the schemes are, theme/CONTEXT.md), each replaced by
  settings.toml's `[corners]`, then scaled by the chosen level's shares. Its `power` is the
  corners' shape, not a radius: the ui is built with it and mars-theme gives it to Hyprland, so
  it is never in the state or the settings.
- The level (the Corners setting: `sharp`, `default`, `rounder`) is `[corners] level` (absent
  is `default`; an unknown name reads as `default`). Sharp and Rounder follow Default: each is a
  share of Default's sizes, `[levels.NAME]` in corners.toml (`window`, `card`, `controls` for
  both control and small, and `pill_limit`); a share the table leaves out is 1.
- State `corners {level, window, card, control, small, pillLimit, controlShare, defaults,
  websites}`: `level` its
  name; `window`, `card` `i`, the level's radii rounded half up; `control`, `small` `f`, the
  level's corner of a 30 px control and a 24 px one (the ui sizes them by height); `pillLimit`
  `f`, the share of a shape's shorter side a derived corner may grow to (0.5, a capsule, when
  the level has none, never below the shape's Default corner); `controlShare` `f`, the
  controls' share of Default; `defaults {window, card, control, small}` `i`, the sizes at Default
  (the floor the limit keeps to); `websites` `b`, `[corners] websites` (absent is false): web
  pages lose their corners too, in Sharp only (mars-theme adds the rule to browser-sites.css). `{}`
  when the repo's
  file can't be read or lacks one of the four sizes.
- Command `corners.set {NAME: i|null, ...}` → `{}` once settings.toml has them and the state
  shows them. `null` puts that corner back to the repo's default. A name the file doesn't list,
  a value that isn't a whole number from 0 to 64, or no names → `bad_request`, nothing written.
  Acting. A theme apply (coalesced, theme/CONTEXT.md) runs behind it: mars-theme writes the window
  radius into Hyprland's look.
- Command `corners.level {level}` → `{}` once settings.toml has it and the state shows it
  (`default` removes the key). Saved at once, never tried. No level or an unknown one →
  `bad_request`, nothing written. Acting. A theme apply runs behind it, as for `corners.set`.
- Command `corners.websites {websites: b}` → `{}` once settings.toml has it and the state shows
  it (`false` removes the key). Not a boolean → `bad_request`. Acting. A theme apply runs behind
  it, which restyles open browsers.

### 3.1w `store`
- The Store window and its backend. Core starts `mars-ui --app store` (app id
  `com.marslinux.store`, lock `store.pid`) as `settings` starts Settings, and while the window
  runs (started or adopted after a core restart) or anyone follows `store.job` (Settings >
  Drivers) runs `$MARS_PREFIX/bin/mars-store serve` as its child on the child wire (`mars_core_proto::child`; a dev or test core runs
  `MARS_STORE_PROGRAM` instead, `tests/standins/fake_store.py`). Opening a window changes nothing,
  so a dev core does it too. modules/store/CONTEXT.md has the relay rules.
- Commands `store.open {page?}`, `store.close`, `store.toggle` → `{}`, as `settings.*` (3.1a); the
  front door's `open|close|toggle store [PAGE]` sends them. Events `store.events`: `store.raise`,
  `store.close`. State `store.page {page, opens}`, core's own: every `store.open` names its
  `page` ("" when none, and for every `store.toggle`; the window knows `today`, `installed`,
  `extensions`, which Settings > Extensions' Get Extensions opens, and `app:ID`, the page of the
  app or `pkg:NAME` with that id)
  and counts `opens`, as `settings.page` does (the undo notification opens Installed this way,
  `undone.note_answered`). `store.page_taken {opens}` → `{}`: the window took that page, so core
  names "" again (only while `opens` is still the last), and a window started later without a
  `store.open` doesn't move to it.
- Every other `store.X {args}` goes to the backend as `{op: X, args}`: its `done` is the
  answer, its `failed` is an error with the same `code` (one of the codes below, else `failed`)
  and `msg`. `store.run` and `store.cancel` are acting: `denied` in observe mode before
  anything goes down; the rest are reads or touch only the Store's own cache and state. No
  backend (no window and `store.job` not followed, or it died) → `unavailable`. The catalog is
  refreshed only while the window runs, and on `store.catalog` (the welcome's apps page asks
  once while no catalog is ready, the open-with prompt each time it shows; a second call during
  a download starts nothing).
- Row `{id (app id or "pkg:NAME"), name, summary, icon: url|"", glyph, package, source:
  repo|aur, extension, desktop: s|null, state: available|installed|update|working|unavailable,
  version?, to?}`; `working` rows join `store.job`. Open is `spawn.app` with `desktop`. `icon`
  fills in once the picture is cached. `extension` is true when `package` is an extension's
  (`mars-ext-ID`, 3.25i); cards and the app page carry it too. Installed lists every installed
  extension package. A repo package's install subtitle and variant label name its repo: "Mars"
  for `[mars]`, else "Arch Linux".
- `store.update_waiting {urgent?: b, firmware_only?: b}` → `{}`: posts "A Mars update is ready"
  (sent by `mars-store check`, at most weekly), or with `urgent` "An important Mars update is
  ready"; with `firmware_only` (no package waits, only firmware) "A firmware update is ready", or
  with both "An important firmware update is ready". One notification either way (a fixed key),
  whose click is `store.update_answered` and opens the Store at Installed. `denied`
  in observe mode; any answer but `{}` means nothing was posted. `store.update_done` → `{}`
  withdraws it once neither packages nor firmware wait. Core's own, no backend needed.
- State `store.firmware_waiting {count}`: how many firmware updates wait (the `firmware.count`
  below), core's own, mirrored from mars-store's `$XDG_STATE_HOME/mars/store/firmware-waiting`
  (`{"count": n}`, written by `mars-store check` and after each fwupd read while the Store window
  runs). Not ready until the topic's first follower; read then and again on each change of the
  file, followed only while someone follows the topic; it never starts the backend or fwupd. No
  file, or one that doesn't read, is `count` 0. Settings > Drivers shows it as "Firmware updates
  are ready in the Store" ("A firmware update is ready in the Store" for one).
- State `store {backend: starting|ready|failed, online, catalog: {ready, built,
  refreshing, unreached}, other_pm, half_done, news_blocking}`. `refreshing` while a newer catalog
  downloads: an app `gone` from the old one may be in it. `unreached` while the last download got
  no answer from the Store's server and is tried again. `online` is false only while networkd says
  offline (core tells the backend with the op `network {online}`, no client's to send). Core sets `{backend: starting}` when it starts the backend and
  `{backend: failed}` (nothing else) when it can't start or stops while the window runs; the
  backend's own value carries `ready`. `other_pm`: pacman's db.lck held by someone else.
- State `store.categories {items: [{id, name, glyph, chips: [{id, name}]}]}`.
- State `store.today {date, day: card, week: [card, card], lists: [{title, rows}], recent:
  [row ×6]}`; card `{app, name, summary, icon, brand, shot: {url, blurhash}, state,
  desktop, extension}` (`state`, `desktop` and `extension` as in a row, so its button works). `brand` is `{light, dark}`
  (`#rrggbb` for each theme) or null. List `store.recent`
  (two weeks, newest first, with `version`). List `store.extensions`: every extension package (the
  catalog's apps whose package is one, and any `mars-ext-*` a repo offers or that is installed),
  as rows by name (an app's row when the catalog has one, else its `pkg:` row; `[]` when none).
- List family `store.category/*` (arg `ID` or `ID/CHIP`): rows by popularity.
- `store.query {gen, text}` → `{}`; state `store.results {gen, text, apps: [row] (≤60),
  packages: [row] (≤60), packages_first, more}`. `packages_first` is true when a package's
  name matches better than any app does, and the page then shows the packages above the apps.
- State family `store.app/*` (arg app id or `pkg:NAME`, which shows the catalog's app when it
  has one with that package): `{ready, id, name, summary, icon,
  brand, kind: rich|bare, package, source, extension, button: {label, subtitle, disabled: s|null},
  installed: {version, size}|null, removable, part_of_mars, description: [s], shots: [{url, w,
  h, blurhash}], releases: [{version, date, text}], variants: [{package, label, source,
  installed}], info: [{label, value, link?, date?}], aur: {maintainer, out_of_date,
  votes}|null, live: loading|done|failed}`. An info row with `date: true` has a `YYYY-MM-DD`
  value: "Updated", the offered package's build date (repo) or the AUR's LastModified.
- `store.shot {url}` → `{path}` (a local file; fetched behind every waiting icon, so ask once
  the page rests; `canceled` when its `store.app/*` page closes first, `unreachable` when its server didn't answer);
  `store.script {package}` → `{commit, files: [{name, text}]}`;
  `store.news_read {id}` → `{}`; `store.plan {kind: install|install_anyway|remove|update_all|repair,
  id?}` → `{plan}` (may take seconds). `install_anyway` ("Install Anyway" on a skipped app) is a
  `system_first` install whose plan says `ends_holds: true` (every other plan `false`) and
  `held: {version, also: [{name, version}]}` (else null): `version` the one it installs, `also`
  the other skipped packages it needs, named as targets too, versions as people see them. Its job
  updates the system with them all, then ends their holds. `store.plan {kind: packages, title,
  install: [name] | remove: [name]}` plans named packages (Settings > Drivers, Dictation's GPU
  support): its plan's `kind`
  is `install` or `remove`, and an install is always `system_first`. Every plan carries
  `replaces: [name]`: installed packages its install takes out because a package in it conflicts
  with them (worked out by the Store from pacman's databases, only for `kind: packages` and only
  from the packages asked for and their new dependencies, else `[]`); its job may remove exactly
  those that root also finds in conflict, and fails on any other conflict. A plan that would
  replace beside AUR builds or ended holds fails `cant_replace`.
  Every plan carries `removes: [{name, version, blocks, goes: b, app: b}]`: installed packages in no
  repo that `update_all` takes out because they need `blocks` as it is now (`goes`: the update
  removes `blocks`, else updates it; `app`: it has a launcher), else `[]`. Its job removes
  only those that still block it. `aur_waits: b`: AUR updates exist but such a plan can't take them.
  Every plan also carries `aur_updates: [{base, id, name, packages, from, to, maintainer: s|null,
  commit, mark: s|null, selected: b, builds: b, minutes: n|null, files: [{name, state:
  added|changed|removed|whole, lines: [s], cut: n}], needs: [base], also_builds: [{base, packages,
  to, maintainer: s|null, commit, update: b, files}]}]` by name, `aur_unread: [name]` (an update that
  couldn't be read), `aur_checked: b` (false: the AUR couldn't be reached; what an earlier look
  found is still listed), `aur_checking: b` and `aur_chosen: [base]`; `[]`, `[]`, `true`, `false`,
  `[]` for any kind but `update_all`. `id` is the app's row id, `mark` says why it isn't `selected`
  ("New install script") and is the worst of its own and of all it `also_builds`, `builds` false is
  ready-made. `also_builds` are the other AUR packages its build builds: `update` true is one that
  is listed itself (also in `needs`: the one can't go without the other), false one that comes in
  with it. `lines` are diff lines and `cut` how many were left out; a line too long says itself how
  much is missing. None is built until chosen: `aur` starts empty.
- `aur_checking: true`: the plan came before the AUR was checked, `aur_updates` is `[]` for now and
  the plan can run without them. `store.check_aur {plan}` → `{plan}` (not acting) answers once the
  check ended: the same plan under a new id, with its AUR fields filled in (a plan checked already
  comes back as it is). Only the newest check is kept: an older one still waiting fails `canceled`.
- `store.choose_aur {plan, bases: [s]}` → `{plan}` (not acting): the same `update_all` plan under a
  new id, now with exactly those updates: `aur_chosen` names them, their builds are in `aur`, their
  rows and what they need in `packages`, the sizes, `restart` and `first_aur` worked out again. The
  plan it was made from stays as it was shown. `bases: []` takes them all out. A base the plan
  doesn't offer, one without a base it `needs`, a plan still `aur_checking` or of another kind →
  `bad_request`; a plan no longer kept → `not_found`; overtaken by a newer choice → `canceled`.
- State `store.installed {count, updates: {count, apps, aur, system, bytes, restart}, held: {apps,
  system}, summary}` (`updates`, the badge and Update all count only real updates; `held` counts
  the packages an undone update brought that a repo offers only at or below the undone version
  and the ones pacman's settings ignore that a repo has newer,
  shown as skipped; `summary` covers both: "1 update · 84 MB · no restart needed · Firefox
  146.0 is skipped", "1 system package is skipped. Everything else is up to date."); list
  `store.installed.rows` (the `updates.apps` waiting app updates first with `to`: the repos' by
  name, then the `updates.aur` ones from the AUR by name, one row for each base, with `aur: true` and
  `mark: s|null`, null until compared or when only the version changed; they come a moment later,
  only while the Store window runs, and count in `updates.count` but not in `bytes`; then the
  `held.apps` held apps with `held: {undone: s|null, offered, installed}` (`undone` null: pacman's
  settings ignore it, so there is no Install Anyway), then all apps by name with
  `size`; an app in the first two groups is there again under all apps with the same `id`, so its
  first row carries a `list_id`); list `store.installed.system` (the `updates.system` other waiting packages `{id, name,
  from, to}` by name, then the `held.system` held ones `{id, name, from, to, held: true}`, `to`
  the undone version, or the offered one of an ignored package). Versions about holds are as people see them, without epoch or pkgrel
  (`shown_version`); the others are pacman's.
- `store.installed` also carries `firmware: {state: reading|ready|unavailable, count, checked:
  n|null, last_result: {device, name, ok, at}|null, maker_note: s|null}`: `state` `reading` until the
  first read lands, `unavailable` where fwupd isn't installed or can't start, the first read
  failed, or in the live session (no rows then); `count` the firmware updates waiting (not
  Skipped ones, nor rows held back by something no one can fix soon: an update already waiting
  for a restart or under way, firmware locked in the computer's setup, insecure-platform or
  missing-licence refusals), counted with the packages in `summary`'s updates, size and restart, `checked` the later of when fwupd last downloaded LVFS's list and the last
  successful `fwupd-refresh.service` run (unix seconds; null: fwupd never downloaded the list,
  which the page says as "Not checked yet", never "up to date"), `last_result` the newest
  firmware update that finished while the computer started (needs-reboot or needs-shutdown; `at`
  unix seconds), `maker_note` "This computer's maker doesn't publish firmware updates for Linux"
  once a list is there and LVFS knows nothing of the system firmware. The backend sends it as a
  merge (`set: {firmware}`) whenever it changes, so it arrives before the catalog does; full
  snapshots carry the same value. List `store.installed.firmware`: one row per device with a
  firmware update, by name, `{id (fwupd's device id), name, from, to, summary, notes: [s] (plain
  text, one entry per paragraph, a list as one entry of "• " items joined by "\n", as an app's
  `description`), size (download bytes), urgent, restart: none|to_finish|shutdown, unavailable:
  s|null (why it can't be installed now), skipped, action: "install"|null}`. Where its file comes
  from (addresses, checksum) stays in the backend: an install names only the device and the
  version. Neither waits for the catalog or pacman's lists. Both are read from fwupd while the Store window runs and are never part of
  Update all (store/CONTEXT.md, "Firmware updates").
- `store.run {plan}` → `{job}` (acting); `store.cancel {job}` (acting); `store.dismiss {job}`.
  Either kind of `store.run` while a Store job runs → `busy`. `store.cancel` needs only an acting
  client, for firmware jobs too, on purpose: a firmware job stops taking it once its download
  ends (`cancellable` false), and before that a cancel changes nothing on the device.
- `store.run {kind: "firmware", device, version, anyway?: b}` → `{job}` (acting) installs the
  firmware update a `store.installed.firmware` row shows: `device` its `id`, `version` its `to`,
  `anyway` true for Install Anyway on a `skipped` row. The backend installs the release it read
  from fwupd itself, never an address or checksum from the request. Refused at once with
  `not_found` (no such row), `stale` (the
  row's release is no longer `version`), `bad_request` (no device or version), `skipped` (a
  skipped release without `anyway`), `power` or `blocked` (the row's
  `unavailable` line, or a release with no size, no checksum, no https address or over 256 MiB);
  `msg` is one plain line. Core accepts it only from the Store window this core started (the
  connection's pidfd is that window's pid, and its `/proc/PID/exe` is `$MARS_PREFIX/bin/mars-ui`);
  any `store.run` but `{plan: ID}` is checked so. Anything else (other ctl clients, extensions,
  core's own callers, a window adopted after a core restart, a replaced binary) → `blocked`
  "Only the Store can update firmware." / "Close the Store and open it again to update
  firmware."; on a kernel without SO_PEERPIDFD (before Linux 6.5) every such `store.run` is
  `blocked` "This kernel is too old to install firmware updates from the Store.". A password
  prompt whose subject is the backend names "Store" only while a firmware job core accepted from
  the window runs (from its `{job}` answer until `store.job` shows it done|failed|canceled); a
  package job's prompt is named as any process's. Never part of
  Update all. Its job is kind `firmware`: `title` the
  row's `name`, `apps` `[device id]`, stages `plan` (from the start, while fwupd is asked and the
  checks run), `waiting_lock` (only while another Store job holds the Mars lock), `download` (`bytes_done`/`bytes_total`), `auth`
  (fwupd asks an admin's password), `install` (`fraction` fwupd's percentage), then
  `done|failed|canceled`. `cancellable` only until the download ends. Before the download, and
  again after it just before the install, it ends `failed` with `power` (charger out, battery
  under 30% or fwupd's own minimum when higher, lid shut; a computer with no battery checks only
  the lid) or `blocked` (pacman running, an undo armed for the next start, fwupd's list over 30
  days old or never downloaded), or `stale` when fwupd no longer offers the same version and
  SHA-256 for the device; `msg` the line, `outcome.unchanged` true. `download_failed`: no
  address answered, or the file's SHA-256 isn't the release's. fwupd can still refuse at
  install time, after the download, each with a plain line and `outcome.unchanged` true:
  `power` (no charger, battery too low), `blocked` (device busy, an update already pending, not
  reachable, the device isn't connected, a device needing a step done on itself, the firmware
  updater not signed for Secure Boot), `stale` (the device already has that version or newer).
  `firmware_failed`: fwupd couldn't be asked or its install failed; `msg` ends "Nothing was
  changed on your device." while fwupd never began writing to the device, and asks to keep the
  computer plugged in and try again once it had (`outcome.unchanged` false; also when the job
  stops unexpectedly after its download). A release whose own install failed twice (a bad
  file, signature, read or write, or fwupd's internal error past the password) is `skipped`;
  refusals and a dismissed password never count. A dismissed password, or fwupd unable to ask
  polkit, is `auth_refused` (`canceled`). `outcome.restart` is `true|false` for every job
  kind; a firmware job's `done` adds `outcome.restart_when: "to_finish"|"shutdown"` when the
  device finishes while the computer starts (`restart` then `true`; absent otherwise and for
  package jobs). The firmware rows are read again after the job.
  `outcome.not_built: [name]` is there only for an `update_all` with AUR builds: the ones that
  couldn't be built and stay at their version, though the job is `done`. Its `cancellable` comes
  back between builds, and one canceled there has `outcome.unchanged` false: `error.msg` says what
  was updated stays updated.
  State `store.job` (`{}` when none): `{id, kind, title, apps, stage:
  waiting_lock|waiting_other|auth|plan|download|build|install|remove|done|failed|canceled|elsewhere,
  step: {n, of, package}|null, fraction|null, bytes_done, bytes_total, cancellable, outcome,
  error: {code, msg, lines}|null, started, ended|null}`. Codes: `auth_refused`, `download_failed`,
  `build_failed`, `no_space`, `conflict`, `news_unread`, `pacman_failed`, and for `firmware`
  jobs `power`, `blocked`, `stale`, `firmware_failed`. `lines`: the last 60
  lines the failing step printed (a build's without its `build: `), for the Store's Details. A dismissed password
  prompt (`auth_refused`) ends `canceled`, as a Cancel does; `failed` is only a real failure.

### 3.1x `pointer`
- The pointer theme, its colour and size (Settings > Pointer). The catalog is the repo's
  `theme/pointers/*.toml` (found as the schemes are, theme/CONTEXT.md; the folder is watched),
  listed by each file's `order`. The choice is settings.toml's `[pointer] theme, colour, fill,
  outline, size` (absent: `bibata-modern`, `classic`, 32), part of the trial (3.1a).
- State `pointer {themes: [{id, name, author, repo, license, colours: [{id, name, dot:
  ["#RRGGBB" fill, "#RRGGBB" outline]}]}], in_effect: Choice, saved: Choice, sizes: {smallest,
  largest, default}, busy?: {theme, colour}}`, `sizes` the px range a try accepts (24..96), Choice = `{theme, colour, size, fill?, outline?}` (`fill`/`outline` only with
  `colour: "custom"`; a choice the catalog no longer has shows as what is in effect instead).
  `busy` while the tried or in-effect pointer downloads or builds.
- Command `pointer.try {theme?, colour?, fill?, outline?, size?}` → `{}` once the new pointer
  shows everywhere; it goes into the trial (`settings.save` keeps it, `settings.revert` puts the
  saved one back). Missing keys keep the in-effect value; another theme without the in-effect
  colour starts on its first; `fill`/`outline` alone mean `colour: "custom"` (one of them may be
  kept from an in-effect custom choice). Unknown theme or colour → `not_found`; size outside
  24..96 (rounded), a bad hex, or custom colours for a theme whose drawings can't be recoloured →
  `bad_request`; a theme not downloaded yet whose server didn't answer → `unreachable`, saying so; any other failed
  download → `failed` "<Theme> couldn't be downloaded.". A newer
  try replaces one still building, which then answers `{}`, as does a try whose trial ended
  (`settings.revert`) while it built. When Hyprland shows the pointer but a later target
  (gsettings, the `default` theme, the state file) fails, the try answers `failed` naming each.
  Acting.
- Command `pointer.preview {size}` → `{}`: Hyprland shows the applied pointer at that size (24..96,
  rounded) until the next `pointer.try` or apply; nothing is tried or saved. Each costs Hyprland
  a theme reload (~53 ms frozen at 1.6x), so a dragged slider sends one when the drag rests,
  without an id (latest wins). Acting.
- Command `pointer.pictures {theme, colour? | fill+outline?}` → `{arrow, hand, text: path,
  custom: b}`: the card's three pictures (SVG drawings recoloured for that dot, or PNGs from the
  ready-made pointer files for a theme without drawings), `custom` when the drawings hold the
  stand-in colours. No colour is the theme's first. Not acting (a dev core keeps them in its
  scratch cache). Same errors as `pointer.try`.
- Applying: `hyprctl setcursor`, gsettings `cursor-theme`/`cursor-size`,
  `~/.local/share/icons/default/index.theme`, and `$XDG_STATE_HOME/mars/pointer` (`NAME SIZE`,
  read by envs.lua at login). pointer/CONTEXT.md has the files and the rules.

### 3.1y `bar`
- How the shell's bar looks and what sits where, kept in settings.toml's `[bar]`: `shape`
  ("full", "floating" or "islands"; absent or anything else is "full"), `solid` (a bool; absent is
  false: the bar is glass; true makes it opaque), `shortcuts` (a bool; absent is true: the Notifications
  panel shows its row of shortcut buttons), `numbering`
  ("from_zero" or "from_one"; absent or anything else is "from_zero"), `zero_icon` (a key of
  `zero_icons`; absent or unlisted is "book"), `workspaces` (the place of the workspace strip:
  "left", "middle" or "right"; absent or anything else is "middle"), `logo` (the end the Mars
  logo sits at: "left" or "right"; absent or anything else is "left"), and `start` and `end`
  (lists of item ids: the items before and after the workspace strip, in order).
- State `bar {shape: s, solid: b, shortcuts: b, numbering: s, zero_icon: s, zero_icons: [{key, name, glyph}],
  workspaces: s, logo: s, items: {start: [id], end: [id]}, off: [id], moved: b, places: {left: [[id]],
  middle: [[id]], right: [[id]]}}`: the choices in effect, and every icon workspace 0 may show,
  in the order to offer them (the first is the default). From 0, workspace 1 is labelled with
  the icon and 2-10 with 1-9; from 1, 1-10 with their numbers (`hypr.bar`, `hypr.overview`).
  The icon is kept while numbering from 1.
- `items` are the two runs of item ids in effect, read from `start` and `end` so that no item is
  lost or shown twice: an unknown id is dropped, an id listed twice keeps its first place
  (`start` is read before `end`), and an item in neither list joins the run it belongs to by
  default, after the saved ones (before them for an extension item placed `first`). Nothing saved:
  `{start: [first extension items…, "calendar", "media", last ones…], end:
  ["recording", …, "power"]}`. `off` are the item ids taken off the bar (saved in `[bar] off`,
  known ids only, none nothing saved); `items` and `places` leave them out. `moved` is true
  while `workspaces`, `logo`, `items` or `off` differ from what nothing saved gives.
- `places` is the bar's layout, derived by core from `workspaces`, `logo` and `items`: each place
  a list of item groups in reading order, each group a list of item ids ("notifications" is the
  Mars logo, "workspaces" the strip; the others are "calendar", "media", "recording",
  "inbox", "fileops", "devices", "vpn", "wifi", "sound", "bluetooth", "cpu", "power", and
  `ext.ID` for an extension's item). The strip
  is always a group of its own; a place may have no group (`[]`). Nothing saved:
  `{left: [["notifications", "calendar", "media"]], middle: [["workspaces"]],
  right: [["recording", …, "power"]]}`. With the workspaces in the middle `start` is drawn left of
  them and `end` right; at a side both runs are one group, `start` first. The rules are in
  `modules/bar/CONTEXT.md`.
- Command `bar.set {shape?: s, solid?: b, shortcuts?: b, numbering?: s, zero_icon?: s, workspaces?: s, logo?: s,
  items?: {start: [id], end: [id]}, off?: [id]}` (at least one) → `{}` once settings.toml has them and the
  state shows them. A name not listed, or a `solid` or `shortcuts` that is not a JSON bool → `bad_request`, nothing written. A
  `shape` or `solid` also removes the legacy `background` key. `items` needs both lists,
  which together hold every item id that is not off exactly once ("notifications" and
  "workspaces" are not items, and cannot be taken off); either may be empty. A missing, unknown
  or repeated id, an id that is off, or a missing list, is `bad_request`, nothing written. `off`
  is the whole list of ids taken off the bar, each a known item once (`[]` brings all back); the
  `items` asked beside it is checked against that list, else against the one saved. Taking an
  item off leaves its saved place in the runs, so `off` alone brings it back where it was. A `numbering` then runs `eval mars_bind_workspace_keys()` so
  the SUPER+digit binds follow; Hyprland's answer other than `ok` (or no Hyprland) is `failed`,
  with the choice already saved. Acting.
  An `items` that is the default order removes `start` and `end` instead of writing them.
- Command `bar.reset_places {}` → `{}`: removes `workspaces`, `logo`, `start`, `end` and `off` from
  `[bar]`, so the places are the defaults again; the shape, solidity, numbering and icon stay.
  Acting.

### 3.1y2 `dock`
- The dock on floating workspaces (mars-float's `plugin:mars_float:workspaces`: empty none, `*`
  every workspace, else a comma list of workspace names). Follows socket2 (Hyprland's workspace,
  monitor and window lines, `marsfloat>>minimized,ADDR,1|0`), asks
  `hl.plugin.mars_float.minimized()` and the option on connect, on `configreloaded` and when
  `windows` or `hypr.plugins` changes. No plugin: nothing floats, nothing is minimized.
- State `dock {shown: b, apps: [{id, name, icon, pinned: b, windows: [{address, title,
  minimized: b, focused: b, waiting?: true, stable_id, w: f, h: f}]}], pinned: [id]}`. `shown`: the focused monitor's active
  workspace floats. `apps`: the pinned ones in settings.toml's order (those installed), then the
  others with a window on that workspace, in the order they arrived there. `id` is the desktop
  id without `.desktop` (a window no entry claims: its class, `name` the class, `icon` ""; a
  Proton game with no shortcut: its class, `name` and `icon` (a path) from Steam's library);
  `icon` the entry's Icon. `pinned`: the kept apps in
  settings.toml's order, installed or not, told also while not `shown`, by the same `id`. `windows`: that app's mapped windows on the workspace, minimized ones
  included, oldest first (the shell's file picker only while minimized); `w`/`h` their size in layout px;
  `waiting`, only while true: it asked to be looked at (`urgent>>ADDR`: it opened behind the window in use, or its app
  was refused the focus) and has not had the focus since. While not `shown` the apps stay as
  last published.
- Pins: settings.toml `[dock] pinned = [id]`; absent is `["com.marslinux.files", "zen",
  "com.mitchellh.ghostty", "com.marslinux.store", "com.marslinux.settings"]`.
- Commands, all acting but `dock.slots` (`--allow dock`; focusing also needs `hypr`, launching
  `spawn`), each -> `{}`: `dock.activate {app, token?}`: no window here -> `spawn.app`, a plain
  launch when the app has no window anywhere, else as `dock.new_window` does, so an app open on
  another desk opens a window here; both with their launch card (with `from`, the app's icon
  rect, when `dock.slots` gave one); all minimized (or minimized by the dock and still shrinking)
  -> the one minimized last comes back; the focused window is the app's only visible one here -> it minimizes; else
  the next visible window after the focused one (wrapping), or this app's last used one when
  another app is in front. `dock.focus {address}` (brings a
  minimized one back, through `hypr.focus_window`), `dock.minimize {address}` (`failed` when
  the plugin refuses), `dock.close {address}`, `dock.new_window {app, token?}` (the entry's
  `new-…-window` action when it has one, `from` as for activate), `dock.quit {app}` (closes its
  windows on this workspace), `dock.pin {app, index?}` (an installed app only, else
  `not_found`; already pinned moves it; `index` is a place among the kept apps the dock shows,
  from 0, with the app itself left out, and no `index` or one past the last puts it last), `dock.unpin {app}`. An address not in the dock is
  `not_found`; a missing `app` or `address`, or an `index` that isn't a whole number from 0, is
  `bad_request`.
- An icon dragged out of the dock: `dock.aim {on}` -> `{}` when it leaves the dock and when it comes
  back (`hl.plugin.mars_float.aim`, which shows the halves); these run in the order sent.
  `dock.open_where_let_go {app, token?, from?}` -> `{opened: b}` once it is let go: false when there
  was no place to open it (the plugin's `aimed()` is empty). An app with no window, or with a
  `new-…-window` action, is started there (`spawn.app` with `place`; `from` is where the icon was let
  go); any other open app has its last used window moved there and focused. A launch is answered
  before it is over, so one that fails later is only logged.
- Events `dock.events`: `dock.drag_called_off` (no data): Escape ended the aiming (`marsfloat>>aim,off`),
  so the icon goes home.
- `dock.slots {rects: {APP_ID: [x, y, w, h]}}` -> `{}`: where each dock icon is, in global
  logical px, sent by the ui when they change (`bad_request` unless every rect is four numbers
  with a positive size; the same `[x, y, w, h]` as `spawn.app`'s `from`, and written `x,y,w,h`
  for the plugins). Replaces the whole map; also taken in observe mode. Core then aims
  minimizing: `hl.plugin.mars_float.targets(TEXT)`, one line `0xADDR x,y,w,h` per window on the
  shown workspace whose app has a rect, sent only when that text changes (and again after the
  plugin reloads); "" once when the dock hides. No `targets` in the plugin: nothing is sent.

### 3.1y3 `switcher`
- What Alt+Tab shows while its modifier is held. `hypr/.config/hypr/switcher.lua` has the windows,
  the keys and the focus; core hears it on socket2 (`custom>>mars-switch show PLACE ADDRESS...`,
  `at PLACE`, `end picked|cancelled`; places from 0) and adds what the ui draws.
- State `switcher {open: b, picked: b, style: s, selected: ADDRESS, windows: [{address, title,
  minimized: b, focused: b, stable_id, w: f, h: f, app, name, icon}]}`. `windows`: this
  workspace's, last used first, minimized ones last; `app`, `name` and `icon` as in `dock`'s apps
  (`app` is its `id`). `style` is `windows`' `switcher` choice when it opened. Closed, the windows
  and `selected` stay as they were, and `picked` says whether one was chosen. A quick tap is never
  shown, so nothing is published for it, nor for any while `switcher` is "none".
- Commands, acting, each -> `{}`: `switcher.point {address}` (selects it), `switcher.pick
  {address}` (goes to it), `switcher.cancel`. An address not listed is `not_found`, a missing one
  `bad_request`, Hyprland refusing `failed`. After it closed they do nothing.

### 3.10 `display`
- Owns: backlight (the connected built-in panel's, see the module's CONTEXT.md; writes through logind
  `Session.SetBrightness`, values computed as `brightnessctl` does, floor `max(1, round(max*0.01))`;
  golden-tested against `brightnessctl --pretend`), keyboard backlight
  (the first `*kbd_backlight*` LED), the night light (settings.toml `[nightlight]`, rendered to
  `$XDG_STATE_HOME/mars/nightlight.conf` for the mars-nightlight daemon; its state read by
  inotify from `$XDG_RUNTIME_DIR/mars-nightlight.state`; switching goes through its socket),
  the lightbox boost (brightness to max while held, restored on release or disconnect), and
  outside monitors' brightness over DDC (`ddcutil`, keyed by connector).
- State `display {backlight: {device, value: i, max: i, level: f}?, kbd: {level: i, max: i}?,
  monitors: {CONNECTOR: {level: f, max: i}}?,
  nightlight: {running: b, on: b, held: b, until: epoch?, until_is: "sunset"|"sunrise"|"time"?,
  until_sun: epoch?, until_words: s, stated: s, sunset: epoch?, sunrise: epoch?, place_known: b,
  schedule: "off"|"sunset"|"custom", from: "HH:MM", to: "HH:MM", warmth: i, warmth_min: i,
  warmth_max: i}}`. `running` is false while the daemon is not (no state file); `until` is when
  the light next turns the other way, `until_sun` the sunrise/sunset behind it, `until_words`
  says it ("until sunrise (06:18)", "until 07:00", "until tomorrow 23:30", "until sunrise (Tue
  10:58)", in the `region` topic's zone and clock; a day only when over 24 h away; a polar
  midnight edge in Sunset mode is "until sunrise"/"until sunset"; "" when nothing will change
  it), `stated` is the light's one line for Settings, the launcher and the OSD ("On until
  07:00", "Off"; "" while not running). `sunset`/`sunrise` are today's, from the zone's place, in Sunset
  mode only (absent otherwise, with no place, or on a polar day/night). `warmth_min`/`warmth_max`
  are the accepted kelvin range. Nothing saved: custom, 21:00 to 07:00, 3400 K. `monitors`
  holds only the lit outside screens that answered over DDC (absent when none); `level` is the
  level asked for last, shown at once while the monitor is still being written.
- Commands: `display.brightness {step: "up"|"down"|"+N"|"-N"} | {set: f}` with `screen?:
  CONNECTOR` (none is the panel; a screen not in `monitors` is `unavailable`; a monitor's
  change answers `{}` before it is written, and a failed write puts `level` back),
  `display.monitors_read {}` (reads the monitors' levels again, in the background),
  `display.kbd {level}`,
  `display.nightlight {on}` (→ `{}` once the daemon has it; `unavailable` when it isn't running),
  `display.nightlight_set {schedule?, from?, to?, warmth?}` (at least
  one; `from`/`to` "HH:MM" 24-hour, `warmth` whole kelvin 2700 to 5000; anything else, `from`
  equal to `to` when the request sets either or `schedule: "custom"`, or
  `schedule: "sunset"` while the state says no place, is `bad_request`, nothing written) → `{}`
  once settings.toml has them, the conf is rewritten (only if it changed) and the daemon told
  `reload`; `display.nightlight_preview {warmth}` → `{}` once the daemon has it (shown at once,
  held 2 s after the last one, then back to the schedule; `failed` when it isn't running),
  `display.boost {on}`, `display.dim {light: "screen"|"keyboard"}`,
  `display.undim {}` (idle dimming: keep the level once, dim, put it back).
- **Acting:** writes through `brightnessctl`, not logind.
  `display.brightness {set: f}`, `display.nightlight {on}`, `display.nightlight_set`,
  `display.nightlight_preview` act. `{step}` is the OSD key's
  step without the pop-up; `display.kbd {level}` sets the keyboard LED; `display.boost {on}` eases
  to max in 8 steps of 25 ms and back (only if nobody changed it meanwhile), and back as well
  when the ui goes away while boosted. Each step is a brightnessctl write, not logind.

### 3.11 `osd`
- Owns: the action queue for keys (strict order).
- Events `osd.show {kind: "level"|"message", icon, text?, off?, detail?, value?, before?, muted?,
  push?: -1|0|1, number: b, steps?: i, control?: "sink"|"source"|"backlight", screen?}`. `detail`
  is a message's second line. `screen` (a connector) names the outside monitor a brightness
  pop-up shows; the ui's drag sends it back in `display.brightness {set, screen}`.
  Sent on the channel `osd`; `control` is "volume", "brightness", ….
- Commands: `osd.volume {step}`, `osd.mic {}`, `osd.brightness {step}`,
  `osd.kbd {step: "up"|"down"|"cycle"}` (5 % of the light's max, at least one level; cycle goes off after the brightest), `osd.player {cmd}` (play-pause: status after 50 ms, then icon + title; next/previous: "Next" at once, the new title
  after 300 ms), `osd.show {icon, text, off?}` (a switch: the ui slashes the icon when off), `osd.level {icon, n, max}`.
  The front door's `send osd nightlight on|off` (mars-toggle-nightlight) shows the night light's
  switch, "Night light" with the night light's `stated` as its `detail`, read once from the
  daemon's state file ("Night light on"/"off" and no detail when it disagrees or is missing). Other modules call the same
  internally (power profile changes, Fn lock, DND, copy code).
- The pill's springs, drag, scroll and "ignore pop-ups while the finger holds the bar" are ui.
- **Acting:** `osd.volume {step}` ("up", "down", "+N", "-N", "mute"),
  `osd.mic`, `osd.brightness {step}`, `osd.kbd {step}`, `osd.player {cmd}` act, in order, never
  merged when sent without an id; volume and mic go through `audio`'s commands
  (`--allow osd,audio`), the player through `media.control` (`--allow osd,media`), brightness
  and the keyboard light through brightnessctl itself. `osd.brightness` acts on the screen with
  focus (Hyprland's `monitors`): the panel as above, or when it is an outside monitor in
  `display.monitors`, `display.brightness {step, screen}` (`--allow osd,display`); an outside
  monitor not there gets nothing and no pop-up.

### 3.13 `media`
- Owns: MPRIS on the session bus (players appearing and going, `Identity`, `GetConnectionUnixProcessID`
  retried every 30 s), the choice of player, position clocks (own counting; ask at most every 2 s;
  frozen detection 1.5 s; "lost" drop to 0), art and length remembered per track, YouTube
  thumbnails (`maxresdefault` then `mqdefault`), art cache `~/.cache/mars-media/` (sha1, 40 kept),
  `cava` (only while `media.wave` is subscribed and something plays), `pw-record` (the music
  wallpaper's listening, while it is on and something plays), lyrics (LRCLIB, NetEase,
  SponsorBlock, caches of 500, 24 h misses, offline failures not cached), auto-sync (`pw-record` +
  `hear ID PATH` to `$XDG_RUNTIME_DIR/mars-dictate.sock`, while `media` is shown and the song has
  synced lyrics without a shift), hidden sources (from `audio.streams` and `/proc` ancestry).
- State `media.now {player: s?, status, title, subtitle, raw_title, bar_label, identity, length: f?,
  position: f, position_ts: ts, rate: 0|1, art: path?, accent: {dark: s?, light: s?}, tint: s,
  can: {play, pause, next, previous, seek}, hidden: b}`. The ui counts the position on from
  `position_ts`; core sends a new position only on a real change (seek, play, pause, a correction).
  List `media.players {id: instance, identity, title, sub, playing: b, hidden_of: s?}` (the tabs).
  State `media.lyrics {key, state: "none"|"loading"|"missing"|"plain"|"synced"|"words", source,
  tooltip, shift: f, caption: s?, caption_seq: i, plain: s?, lines: [{t: f, text, sub: s?,
  words: [{t, end, text}]?}]}`: **times already in the player's clock** (shift and SponsorBlock cuts
  applied), so the ui and locker only compare with the position (plus the 0.25 s lead).
  Stream `media.wave [f; 5]` raw 0..1 at cava's 20 fps (the listener's song-relative levels, ~47
  a second, while the music wallpaper is on);
  easing (rise 18/s, fall 6/s) is drawing. Event `media.beat {strength: f}` (0.22..0.85) on the `media.now` channel on
  each beat, only while the music wallpaper is on. `media.now.music_wallpaper: b`. `media.now.any_playing: b`: whether any player plays, shown here or not.
- Commands: `media.control {cmd, player?}` (`next|previous` debounced 0.7 s), `media.seek {pos}`,
  `media.pick {player}`, `media.shift {by}`, `media.mark_line {index}`, `media.lyrics_retry`,
  `media.music_wallpaper {on: b}` (not acting: on until the player it was asked for stops, goes or
  is no longer shown; refused with nothing playing).
- Files kept for restarts: `$XDG_RUNTIME_DIR/mars-media-player`, `mars-media-tracks.json`,
  `mars-media-clock.json`, `mars-media-offset.json`, `mars-media-cava.conf`; `media.json`
  (`lyrics_open`, via `ui.pref.set`); `~/.cache/mars-media/{lyrics,nonmusic,autosync}`.
- **As built (read-only):** `media.now` also has `bar_tooltip` (the bar title's tooltip: the
  track's own title, "artist · album", the player's name; golden-tested against the bar's
  `on_players`), `artist`, `album`, `tooltip` (the upload's own title when cleaned), `art_url`,
  `seekable`. `media.players` rows are
  `{id, identity, title, tab, active, hidden_of}`. `media.lyrics` has `lead`. Players keep
  Playerctl's order. A dev core's lookups replay recorded answers (`MARS_CORE_HTTP_REPLAY`).
- **Acting:** `media.control {cmd: play-pause|play|pause|stop|next|previous,
  debounce?: b}` (next/previous dropped within 0.7 s of the last unless `debounce: false`; the ui's
  panel buttons should send that, the bar's wheel not), `media.seek {pos}` (SetPosition), `media.pick
  {player}`, `media.shift {by: steps of 0.5 s}`, `media.mark_line {index}` (shift, `caption`,
  `caption_seq` in `media.lyrics`, saved in `mars-media-offset.json`). `media.lyrics_retry` asks again when the shown song's lookup found nothing.
- **As built (panel):** `media.wave` (cava, 5 levels 0..1 at 20 fps, while `lock` or
  `media` shows and the player plays; core can't see a stream topic's subscribers); web covers
  downloaded with curl while `media` or `lock` shows, `accent {dark, light}` from the cover (Pillow's
  resize and median cut ported; PNG exact, JPEG within 8 per channel); hidden sources through
  `pactl` while `media` shows (not `audio.streams`): rows with
  `hidden_of`, `media.pick {player: "stream:N"}` peeks (`media.now.hidden: true`, the bar's fields
  stay the player's); `ui.prefs` `media.*` saved in and read from `media.json`. `tint` stays empty.

### 3.14 `power`
- Owns: netlink uevents (`power_supply`), `platform_profile` POLLPRI, the 30 s tick and its earlier
  deadlines, sysfs reads off the loop (an EC read can take ~110 ms), writes through the udev-granted
  files (profile, EPP, charge limit, firmware attributes), the input boost (Hyprland's input idle signal and
  `hypr.touchpad`, 1.5 s hold), RAPL watts and coretemp (only while `power` is shown), history
  every 120 s, daily health, sleep reports, the sleep culprit (the kernel's log of each sleep, from `/run/mars/sleep-kernel-log`), low warning and saver at `[battery]`'s levels (3.14a), critical at 10 %, chargers, after-resume
  limit restore. Notifications through `notify.post`, OSD through `osd`.
- State `power.battery {present: b, battery: i, charging: b, low: b, critical: b, seconds: i?
  (the shape of util/charge.rs `shown`; low 20 and critical 10, off AC only), status, ac: b,
  draining: b, held: b, limit: i, watts: f, mode: s, glyph: s, panel_glyph: s,
  class: "charging"|"plugged"|"discharging", footer: s}; the UI words detail and tooltip
  (Format.laptopCharge, Format.laptopTooltip)` (ETA smoothed; shared by bar and panel). State `power.mode {profiles: [s], current: s, note: s, writable: b, error: s?}`.
  State `power.limit {supported: b, limit: i, once: b, hint: s}`. List `power.firmware {id, title,
  sub, glyph, on: b}`. State `power.details` (subscribed while details are open) `{history:
  [{t, c, ac, chg}], charger: s?, last_sleep: s?, capacity: s?}`. State `power.cpu` (while shown,
  every 2 s) `{text: s}` ("CPU  4.2 W · 51 °C"). State `power.awake {on: b, until: i?}` (Stay
  Awake; `until` in epoch seconds, null for until turned off). State `power.inhibitors {held:
  [{id: i, what: ["sleep"] | ["sleep", "lid"], why: s, icon: s?}], lid: b, due: "idle"|"lid"?}`
  (`lid`: any hold on the lid; `due`: what sleep waits on, absent when nothing is due).
- Holds: `power.inhibit {what, why, icon?, id?}` -> `{id}` (any client, at most 8 holds at
  once; `icon`: a theme icon's name, which the lock screen shows beside the first hold's why;
  `id` of one of its own holds changes it, icon included; core's own `hub.ask` is `denied`, a hold ends with its
  connection) and `power.release {id}`. A hold keeps idle sleep waiting, and so
  does any player playing (`media.now.any_playing`, for as long as it plays); only a hold with `lid`
  keeps a shut lid awake. Holds outlive a power module restart. Sleep due (`send power
  idle-sleep`, or arrangement's `power.lid_shut_held`) sleeps at once with nothing held for it
  or the battery at or under `warn_at` and discharging; else 60 s after the last such hold or the music ends,
  or at a 30 s check: 3 h since it was due or the music stopped, a low battery, or 3 checks in a row at 90 °C with the
  lid shut. `send power back` (hypridle's resume) ends a due idle sleep, and `arrangement.lid`
  showing the lid open ends a due shut lid. Only core's modules may send `power.lid_shut_held`.
  Only a live, acting core starts `mars-sleep`.
- Commands: `power.mode {name}` (kept for the power source it was picked on: power.json's `profile` on
  battery, `charger_profile` on the charger), `power.limit {value}` (50-100 step 5; ctl checks the range too),
  `power.full_once {on}`, `power.firmware {id, on}`, `power.cpu_now` -> `{load, temp}` (bar tooltip),
  `power.awake {on, for_s?}` (acting only; `failed` when logind refuses the inhibitor).
- Files: `power.json`, `power-history.jsonl`, `power-health.jsonl` in `~/.local/state/mars`. Writes to
  them hold the `power.lock` flock.
- Root: `mars-power.socket` + `/usr/lib/mars/root/power` (the mode, the limit, the firmware switches,
  when a sleep hibernates),
  `70-mars-power.rules` (the CPU's energy preference), `mars-energy.socket` + `/usr/lib/mars/root/energy`
  (the CPU watts), `/usr/lib/mars/root/galaxybook`.
- **As built:** `power.details_open {on}` publishes `power.details` (read now, the
  history too) before its `ok` while `power` is shown; closing merges `{open: false}`. Observe mode
  keeps the choice in memory only; a core that may act also saves `details_open` in power.json
  (merged under power.lock's flock). **As built (acting):**
  `power.mode|limit|full_once|firmware` write sysfs and power.json, publish,
  then answer `{}` or `failed` with the panel's words.

### 3.14a `idle` (Settings > Lock & Sleep)
- Kept in settings.toml's `[idle.on_battery]` and `[idle.on_charger]`: `dim`, `lock`,
  `screen_off`, `sleep` (whole seconds, 0 for never) and `lid` ("sleep", "lock" or "nothing").
  Missing or out of range is `[idle]`'s own key of that name (saved before the two sets,
  counting for both), else the default: on battery 120, 300, 300, 900, on charger 300, 600,
  600, 1800, a `lid` that sleeps; in a virtual machine the default of `sleep` is never. A
  machine without a battery uses only the charger set.
- `[idle]` also keeps `power_button` ("sleep", "menu", "power_off" or "nothing"; default "sleep"
  with a battery, "menu" without) and `once_locked` (30, 60, 300, or 0 for the screen-off step's
  own time; default 30). `[lock_screen]` keeps `message` (one line of at most 60 characters),
  `music` (default true) and `notifications` ("none", "count" or "apps"; default "none"). An old
  `true` or `false` there reads as "count" and "none" and is never written again.
- `hibernate_after` is not in settings.toml: root's `/etc/systemd/sleep.conf.d/zz-mars-hibernate.conf`
  holds it (7200, 21600, 43200, 86400, or 0 for never; default 43200), written through the
  `mars-power` socket.
- Kept in settings.toml's `[battery]`: `warn_at` (15, 20, 25 or 30; default 20) and `saver_below`
  (0 for off, 20 or 30; default 20). Critical stays at 10 %, so the warning and the saver are
  always above it.
- State `idle {on_battery?: {dim: i, lock: i, screen_off: i, sleep: i, lid: s}, on_charger: {…the
  same}, has_lid: b, power_button: s, once_locked: i, hibernate_after?: i, lock_screen:
  {message: s, music: b, notifications: "none"|"count"|"apps"}, virtual_machine: b, battery?:
  {warn_at: i, saver_below: i, choices: {warn_at: [i], saver_below: [i]}}}`, the values in effect
  and the levels each may take (Settings offers these); `virtual_machine` is what
  `systemd-detect-virt --vm` said at core's start (the page says why sleep is never there);
  `on_battery` and `battery` only on a machine with one (a power supply of type Battery that is
  the machine's own); `hibernate_after` only with a battery, a kernel that can hibernate and swap on a
  disk.
- Command `idle.set {on_battery?: {dim?: i, lock?: i, screen_off?: i, sleep?: i, lid?: s}, on_charger?:
  {…the same}, power_button?: s, once_locked?: i, hibernate_after?: i, lock_screen?: {message?: s,
  music?: b, notifications?: s}, battery?: {warn_at?: i, saver_below?: i}}` → `{}` (acting;
  refused on the dev core). Seconds run 0 to 86400; within a set the steps that aren't never must
  keep the order dim ≤ lock ≤ screen_off ≤ sleep after the change, else `bad_request` (the page
  sends the other steps along, moved to the new time); a set that names nothing, or `on_battery` on a
  machine without a battery, is `bad_request`; only the steps whose time changes are written. A
  change of the steps rewrites
  `~/.config/hypr/idle-steps.conf` (hypridle's listeners for both sets: a time that comes sooner
  on one source runs behind `mars-powered-by battery|charger`, idle/CONTEXT.md) and
  try-restarts `hypridle.service`; core does the same once at start when the file doesn't
  match the settings (setup.sh writes a new one with the default steps, from
  `mars-core --print-idle-steps`). `lid` is read by
  the arrangement module at each lid event, and again when the charger is unplugged under a shut
  lid (with no other screen: sleep, lock and screen off, or screen off only). `power_button` is
  what `send power key` does. While the session is locked and Stay Awake is off, core turns the
  screens off `once_locked` seconds after the last input; unlocking lights them (a resume is
  arrangement's to light). `battery` off the lists, or on a machine without one, is
  `bad_request`. power, bluetooth and link read `[battery]` from settings.toml until the
  topic is up, then follow it at once: `power.battery`'s `low` is at or under `warn_at`, its watch
  warns there and turns the saver on at or under `saver_below`; a held sleep's limit uses
  `warn_at` too, and so does `low` on `bluetooth.devices` and
  `link.devices`.

### 3.15 `vpn`
- Owns: `ip -o monitor link rule` (child), the SSID from `wifi` (in-process), its timers (tick 10 s
  connected / 3 s verifying, grace 25 s, stall 75 s, silent restart 45 s, backoff 10-300 s),
  `systemctl --no-ask-password start|stop|restart|reload-or-restart wg-quick@NAME` and
  `mars-vpn-killswitch@NAME`, `start|stop mars-vpn-lan.service` (Local Network), `wg`, `ip route`, `journalctl` for the last error,
  `pkexec /usr/lib/mars/root/vpn-helper import|remove` (its password arrives as an `auth` prompt), exit lookup
  (`am.i.mullvad.net`, then `ipinfo.io`), Mullvad relay list, latency
  pings (`ping -c 1 -W 1`, up to 6 in parallel), import work dir in tmpfs 0700.
- State `vpn {kind: "on"|"off"|"connecting"|"wait"|"silent"|"bypassed"|"blocked", busy: s?,
  status: s (the hero line, including the "Connected · 5:02" clock refreshed every 1 s while shown),
  place: {key, title, provider, glyph}?, exit: {place, ip}?, killswitch: b, killswitch_busy: b,
  auto: b, trusted: [s], ssid: s?, servers: i, error: s?, helper_missing: b,
  bar: {glyph, class, tooltip}}`. List `vpn.places` (while the places page shows) `{id: key,
  kind: "provider"|"country"|"city"|"server", parent: s?, title, glyph, provider, search: s,
  here: b, pending: b}`. List `vpn.servers {id, title, sub, glyph}`.
- Commands: `vpn.up {place?}`, `vpn.down`, `vpn.toggle`, `vpn.pick {place}`, `vpn.killswitch {on}`,
  `vpn.auto {on}`, `vpn.lan {on}`, `vpn.auto_place {place}` ("most-used", "last-used" or a place key: Auto-Connect's
  server), `vpn.trust|untrust {ssid?}`, `vpn.import {paths}` (paths from the ui's file
  dialog), `vpn.remove {names}`, `vpn.status` -> `{kind, text}`. `vpn.up|pick {place: "offer/warp"}`
  signs up for Cloudflare WARP (core asks Cloudflare, then `vpn-helper import`), then picks it. A dismissed
  password answers `cancelled`, other failures `failed`.
- Files: `~/.local/state/mars/vpn.json`, `vpn-places.json` (same formats, atomic, the "unreadable
  file moved aside" rule). Root: the helpers, units, polkit rule and networkd drop-in are separate.
- **Read side:** reads (/sys/class/net, /var/lib/mars-vpn/profiles.json, ~/.local/state/mars/vpn.json and
  vpn-places.json, /run/mars-vpn/killswitch and lan), woken by `SUBSYSTEM=net` uevents (not `ip
  monitor`), inotify, a 3 s look at a silent tunnel's counters and its 12 s edge, 1 s while
  `vpn` is shown. State `vpn {ready, kind, name, cli, bar: {glyph, class, alt, tooltip}, badge,
  badge_on, badge_alert, line, line_error, line_tip?, power, power_sensitive, location, ip,
  server: {title, glyph, value}, here, killswitch, auto, on_demand, manage, servers: i, exit:
  {ip, city, country, cc, org, at, fresh}?, trusted: [s], ssid?, trust_offer?, helper_missing,
  auto_row, auto_choice, auto_title, auto_choices: [{id, title, value}] (empty with no servers),
  auto_footer, warp: {place, action}, lan, app: {name, interface, package?, desktop?}?}`. `kind`
  is also `app` while another VPN app's tunnel carries everything and ours isn't up (`name` then
  the app's title, "another VPN" when no installed app claims its interface); `app` names that
  tunnel whether or not ours is up. Woken also by rtnetlink route changes
  (`vpn.places` rows also carry `value`, `about` and `offer`, the WARP offer while it isn't set up):
  the panel's main page (the field names are its widgets'), golden-
  tested with the bar's JSON, `mars-vpn status` and the places logic (`goldens/vpn.jsonl`).
  `busy`, `killswitch_busy` and `error` are set while an action runs or after it fails. List `vpn.places`
  `{id: key, kind: "country"|"city"|"server", parent?, provider, title, glyph, search, cities: i,
  here, pending}`, `vpn.servers {id, title, sub, glyph, names: [s]}` and `vpn.apps {id: package,
  title, icon?, desktop?, connected}` (the installed VPN apps; `desktop` only while its entry shows,
  for `spawn.app`), all only while `vpn` is shown. The exit is core's own lookup (vpn/CONTEXT.md). `vpn.status` answers; the rest is `denied` in observe mode.
  **Acting:** up, down, toggle, pick, killswitch, auto, lan, trust, untrust
  and remove act as the panel and CLI do (vpn/CONTEXT.md), answering `{}` or `failed`.

### 3.16 `session`
- Owns: logind on the system bus (`PrepareForSleep`; `LockedHint` if useful), the session actions
  (`mars-screen-lock`, `mars-sleep`, `uwsm stop`, `systemctl poweroff|hibernate`, detached;
  `systemctl reboot`, waited on), the locker's presence.
- State `session {locked: b, sleeping: b, resumed: ts?}`. Events `session.resumed` (the bar clock
  resyncs).
- **As built:** `session {ready, locked, sleeping, behind, resumed?, compositor:
  "notifier"|"none"}`. `behind`: another person's desktop is in front (always false with one person). `locked` is Hyprland's `hyprland_lock_notifier_v1` (core's own small
  Wayland connection, the protocol hypridle follows; it covers any ext-session-lock locker) or a locker connected to core showing `lock`. logind gives
  `PrepareForSleep` and the seat's desktop in front; `LockedHint` follows the compositor's lock. The event is
  `session.resumed {ts}` on the channel `session.events`. The bar's clock doesn't need it (the
  ui uses a CLOCK_REALTIME timerfd).
- Commands: `session.lock|sleep|logout|poweroff|hibernate` act now (`--allow session`), each
  starting its program detached and answering `{}`. The ui sends them after its
  160 ms fade (that delay is view timing).
- The restarts, `session.reboot {}` (`systemctl reboot`) and `session.reboot_firmware {}`
  (`systemctl reboot --firmware-setup`, into the firmware's settings), *act* → `{}` once
  systemctl has accepted the restart; `failed` with systemctl's words (a firmware that can't be
  asked to, an inhibitor), or "The computer didn't restart." when it said nothing or gave no
  answer within 5 min, the time a person has to type the password logind may ask for when
  another session is logged in. No command timeout; other verbs answer while one waits. Ask the person first: they restart the computer (Secure Boot's rows,
  3.25g).

### 3.17 `record`
- Owns: `$XDG_RUNTIME_DIR/wf-recorder.pid` and `.start` (re-read on `send bar recording`, checked with
  `kill(pid, 0)` every 1 s only while recording).
- State `record {on: b, since: ts?, seconds: n}` (whole seconds, 1 s while on; the pill words it with Format.clock). **As built:** + `beat: b`
  (the glyph's dim half-second); `since` is float seconds as the pid file has it. Starting and
  stopping is `capture.record` (3.17a).

### 3.17b `camera.in_use`
- Who reads a camera, for the privacy indicator; from the `camera` module (camera/CONTEXT.md).
- State `camera.in_use {apps: [{key, name: s?, icon: s?, cameras: [KEY], since: ts, live: b}],
  recent: [{key, name: s?, icon: s?, at: ts, picture: false}], off: b}`. `name` null is an app that
  can't be told ("An app"); an app that stops stays 3 s (`live` false); `off`: every camera is
  switched off. mars-ui's previews and core's own captures are never listed.
- Each app and recent entry also carries `site: s?, site_icon: s?, browser: pid?, tabs: [ID]`: a browser of the
  Firefox family is one row per website using the device (`key` "BROWSERKEY/SITE", `name` the
  browser's, `site` the host with its port, `tabs` the browser's tab ids for its `focus`),
  `site_icon` the site's favicon as a `data:` URL when the browser has one stored,
  `browser` the browser's pid on any of its rows; `site` null and `tabs` empty otherwise
  (util/browser_sites/CONTEXT.md). The same fields are on `audio.in_use` and `capture`.

### 3.17c `audio.in_use`
- Who reads a microphone, for the privacy indicator; from the `audio` module (audio/CONTEXT.md,
  "Who uses a microphone").
- State `audio.in_use {apps: [{key, name: s?, icon: s?, since: ts, live: b}], recent: [{key,
  name: s?, icon: s?, at: ts, picture: false}], muted: b}`, timed as `camera.in_use`: an app that
  stops stays 3 s (`live` false), then is `recent` (ten minutes, five at most). `name` null is an
  app that can't be told ("An app"). `muted`: every microphone a listed app reads right now is
  muted (an app sent to another microphone than the default counts that one); with no listed app
  reading, the default input's mute. Muted apps stay listed. Mars's own readers (the one
  microphone's loopback, the sound chains, mars-link, dictation) are never listed and don't
  count for `muted`. Empty while PipeWire isn't there.
- Command `audio.microphones {mute: b}` -> `{}`: sets the mute of the default input and of every
  microphone a listed app reads right now, each through `wpctl set-mute` with the 0.5 s
  pending-echo guard of `audio.set`. Acting (denied in observe mode). No `mute`: `bad_request`;
  no default input and nothing read: `not_found`; PipeWire away: `unavailable`.

### 3.17a `capture`
- Owns: nothing on disk. Follows socket2 (`marscapture>>` from the mars-capture plugin, else
  Hyprland's `screencastv2>>`), asks `hl.plugin.mars_capture.list()` on connect and on
  `configreloaded`, runs `pw-dump` once per capture through xdg-desktop-portal-hyprland.
- State `capture {apps: [{key, name: s?, icon: s?, shares: [{kind: "screen"|"window"|"area"|
  "workspace", target}], since: ts, live: b, picture: b, portal: b, stoppable: b}], recent:
  [{key, name: s?, icon: s?, at: ts, picture: b}], named: b, looked: b}`. `looked` is false until
  Hyprland first answered who is capturing: an empty list before that says nothing. `name` null is an app that can't
  be told ("An app"). A capture that ends stays 3 s (`live` false); `picture` is one that lasted
  under 1.5 s. Mars's own captures (GLOSSARY) are never listed.
- Command `capture.stop {key}` -> `{stopped: n}` (captures ended, plus browser tabs told to
  stop sharing); `not_found` when nothing of that app can be stopped.
- Mars's capture tools, run by this module so their captures are known as its own (all `{}`,
  `unavailable` when the program can't start, `--allow capture` in a dev core):
  `capture.screenshot {area: "region"|"window"|"screen" = region, clipboard: b}`
  (`mars-screenshot`), `capture.record {clipboard: b}` (`mars-toggle-screen-record`: starts a
  recording, or stops the one going), `capture.pick_color` (`hyprpicker -a`, or closes the one
  open). Front door: `screenshot [AREA] [--clipboard]`, `record [--clipboard]`, `pick-color`.
- Front door `send capture taken saved|copied PATH [PID TITLE [X,Y]]`: `mars-screenshot` took one. Posts its
  notification; a click on it opens the picture in the default app (`spawn.open`). `PID TITLE X,Y`: the window
  it is of, the start of its title as in a URL, and where in it the middle of the picture is. When that shows a web page that goes on, the note has "Full Page".
- `capture.whole_page {browser: pid, page: n}` -> `{}` at once: takes the whole of the page the browser
  gave that number (`share/mars/browser/features/whole-page.sys.mjs`) and tells of it as of any screenshot,
  or of why not. `not_found` for a process that isn't a browser with our hook. Acting.
- `capture.shot {output, path}` -> `{}` once grim has written the PPM: Lens's shot. Only core's
  own modules (hub.ask) may; a client gets `denied`.

### 3.17d `video_encoder`
The video encoder (GLOSSARY) this computer makes H.264 with, found by a trial encode the first
time a family is asked for and kept in memory until core restarts, the GPUs or the VA drivers
change, or `forget` (modules/video_encoder/CONTEXT.md). No topic: nothing shows the encoder.
- `video_encoder.pick {family: "ffmpeg"|"gstreamer"}` -> `{kind: "va", encoder: s, node: path,
  postproc?: s, low_power?: b}` | `{kind: "nvenc", encoder: s}` | `{kind: "software", encoder:
  s}`. `encoder` is the family's own name (`h264_vaapi`, `h264_nvenc`, `libx264`; `vah264enc`,
  `vah264lpenc`, `varenderD129h264enc`, `nvh264enc`, `openh264enc`), `node` the render node the
  trial passed on. `postproc` is GStreamer's only (the VA postprocessor of the same device),
  `low_power: true` ffmpeg's only (the encoder needs `-low_power 1`). No command timeout: a
  first ask waits for the trials, each of which has its own 5 s limit.
- `video_encoder.forget {family}` -> `{}`: the next `pick` for that family runs the trial
  again. Sent by whoever saw the picked encoder fail in use.
- Errors: `bad_request` (no such family); `failed` "this computer has no working video encoder"
  when every trial failed (each trial's last line is logged, not sent; nothing is kept, so the
  next `pick` tries again).
- Not acting: a trial encodes a test picture into a pipe and writes nothing, so a dev core
  answers both. The one file it may remove is GStreamer's plugin registry, a cache, when that
  has no `nvh264enc` on a machine NVIDIA's driver drives (modules/video_encoder/CONTEXT.md).

### 3.18 Claude
- An extension (`ext.claude.*`, its topics and commands): `src/extensions/claude/CONTEXT.md`.

### 3.19 `launcher`
- Owns: the app index (via `apps`), frecency `~/.local/state/mars/launcher.json` (12·log2(1+score),
  cap 25, half-life 3 days, last 20), windows (`hypr.clients`), VS Code projects (workspaceStorage,
  read per open), Things (built from the other modules' state in-process, acting through their
  commands: no reaching into other panels' objects), timers and reminders (parsing,
  `~/.local/state/mars/timers.json` with flock, `systemd-run --user … mars-timer-ID` with the
  ExecStart changed to `mars-core-ctl ring ID`, re-arm at start, ring = remove entry, `pw-play`
  the freedesktop alarm, critical notification with "Snooze 5 min" handled in-process), calculator
  (arithmetic with guards, `qalc -t` 250 ms after typing stops, cache 64), extras
  (`?web`, `:sh`, colours, Unicode symbols), lookups (`:def`, translation, one request at a time,
  newest wins), key bindings (via `hypr.binds`).
- State `launcher.results {gen: i, pending: b, rows: [{id, title, sub: s?, caption: s,
  alt_hint: s?, prose: b, note: b, lead: {icons?: [s], path?: path, glyph?: s, swatch?: s,
  running: b}}]}` (at most 8; core keeps selection-by-key hints: `keep: s?`). List
  `launcher.timers {id, kind, label, due: ts, set: ts, length: s?, sub: s}` (also the calendar's).
- Commands: `launcher.query {gen, text}` (fire-and-forget; results for the newest `gen` only),
  `launcher.activate {gen, row, alt: b}` -> `{close: b, armed: b, title: s?}` (confirm rows arm on
  the first Enter), `launcher.ring {id}`, `launcher.cancel_timer {id}`,
  `launcher.ring_closed {key, answer?}` (notify's `closed_to`, `denied` to clients). "Collected on each open" = when `launcher` enters `ui.shown`.
- **As built (Things):** the Things are made from the topics `wifi`,
  `wifi.bar`, `wifi.networks`, `bluetooth.paired`, `audio`, `audio.sinks`, `display`, `vpn`,
  `vpn.places`, `power.mode`, `power.battery`, `wifi.hotspot`, `notify`, `media.now`,
  `inbox.recent`, `inbox.accounts`, `inbox.overview`, rebuilt per source when one of them changes while `launcher` is shown (the
  results then come again with `keep: true`). `launcher.results {gen, rev, pending, keep, armed:
  [row id], rows}`: `rev` goes up whenever the rows change. `launcher.things` -> `{things: [{title,
  kind, sub, glyph, key, verbs, stated, weight, level, takes_level, confirm, act}]}` (reads).
  `launcher.activate {gen, row, alt?: b, rev?: i, token?}` (`denied` in observe mode, before anything):
  `token` goes on to the row's `spawn.*` steps;
  the row is looked up in the results of `rev` (else the newest of `gen`; gone: `not_found`).
  **A confirm row (Restart, Shut down, Log out, Hibernate, a timer's cancel) is armed by the first
  activate: reply `{close: false, armed: true, title: CONFIRM}` and its id in `armed`; a second
  activate of the same row, while the rows haven't changed, is the go-ahead**: a new `gen` or changed rows clear `armed`. The ui sends
  activate on every Enter and draws `title` (or `confirm` for ids in `armed`); it doesn't arm by
  itself. A note row: `{close: false}`. Otherwise `{close: true, do: {steps: [{do, args}],
  on_fail?: {app, summary}}}`: the steps are core commands sent in order from a task (each after the
  one before worked; `ui.open {panel, args}` goes out as the ui event at once); the reply doesn't
  wait for them. The verbs are the owning modules' (the translation is in
  `daemon/src/modules/launcher/CONTEXT.md`).
  Rows other than Things and a project's Shift+Enter (`spawn.cmd {argv: [], terminal: true,
  folder}`) answer `unavailable`.
- **Acting:** apps (`spawn.app {desktop_id, action?}`, a Terminal=true
  entry as `spawn.cmd {argv, terminal: true}`), a running app's Shift+Enter, and a project without
  a window (`spawn.cmd {argv: [code, PATH], app: true}`) act and count a use in `launcher.json`.
  The rest acts too (`--allow launcher` plus the module of each step):
  windows and a running app's or open project's Enter `hypr.focus_window {address}`; copy rows
  `clipboard.copy {text}`; a calculation's Shift+Enter (Open in Calculator) `spawn.app {desktop_id:
  com.marslinux.calculator.desktop, action: open-expression, parameter: EXPRESSION}`; web
  `spawn.open {uri}`; `:sh` `spawn.cmd {argv: [$SHELL, -c, CMD], app:
  true}` (Shift: `{argv: [$SHELL, -c, "CMD; exec $SHELL"], terminal: true}`); bindings
  `hypr.run_binding {keys}`; a new timer `launcher.set_timer {kind, label, length, due}`. `launcher.ring {id}`,
  `launcher.cancel_timer {id}` act (launcher/CONTEXT.md
  "Keeping timers"); pending timers systemd forgot are set again when the module starts.
- **As built (Zen pages):** rows `page:URL` (caption `Bookmark` or `History`, sub the
  site, history with "visited …", lead Zen's icon) from a copy of Zen's `places.sqlite` and its
  WAL, refreshed at the first lookup of each open. They join `launcher.results` after the first
  answer to a query (`pending` until then, `keep` unless the first row changed). Enter:
  `spawn.cmd {argv: [zen-browser, URL], app: true}`. Ranking and limits: launcher/CONTEXT.md
  "Pages from Zen".
- **As built (Zen tabs):** rows `tab:PID:ID` (caption `Switch to Tab`, sub the site
  and the Zen space, lead Zen's icon, `running`), asked once per open from each
  `$XDG_RUNTIME_DIR/mars-browser/zen/<pid>.sock` (the hook's protocol: launcher/CONTEXT.md "Open tabs in
  Zen"). Enter: `launcher.focus_tab {zen: pid, tab: id}` (acting): Zen selects the tab, then
  `hypr.focus_window` on that pid's window; answers `failed` when Zen refuses or says nothing,
  `not_found` when no window of that pid fits.
- **As built (Steam games):** rows `steam:APPID` (caption `Game`, sub "played …",
  lead the icon of Steam's own shortcut or the one Steam cached), read from Steam's library at
  each open. They take the place of the `app:` rows of Steam's shortcuts. Enter:
  `spawn.cmd {argv: [steam, steam://rungameid/APPID], app: true}`; a running game's (caption
  `Running`) is `hypr.focus_window`. What is read and why: launcher/steam/CONTEXT.md.

### 3.20 `calendar`
- Owns: `~/.config/mars/calendars` (0600, header line), cache `~/.cache/mars/calendars/` (0700,
  sha256-24 names, 0600 files), downloads every 10 min while a `calendar.events/*` topic is
  subscribed (20 s timeout, `BEGIN:VCALENDAR` check), iCal expansion (repeats, cancelled, declined
  by `X-WR-CALNAME` address, `X-WR-TIMEZONE`, floating times), meeting links.
- List `calendar.list {id: hash, name, color}` (the secret URL never leaves core). List
  `calendar.events/FROM/TO {id: "start|title", title, start: ts, end: ts, all_day: b, color,
  link: s?, past: b, join: "hidden"|"pill"|"primary"}` with timers from `launcher.timers` merged in
  as rows of kind `timer`. State `calendar {loading: b, next: {…}?, add: {busy: b, error: s?}}`.
- Commands: `calendar.add {url}` (errors "Already added", "That link isn't a calendar", "Couldn't
  open that link"; least-used colour; name from `X-WR-CALNAME`), `calendar.remove {id}` (deletes its
  cache), `calendar.join {id}`, `calendar.refresh`. The clipboard prefill is read by the ui (it needs
  a focused surface) and passed as `url`. A `webcal://` or `webcals://` link is read as `https://`.
- A `webcal:` or `webcals:` link anywhere goes by `com.marslinux.calendar.desktop` (`Exec=mars-shell
  open calendar %u`, `NoDisplay`) to `ui.open {panel: "calendar", args: [link]}`: the panel shows
  the Calendars page with the link in its field, and nothing is added until Add is pressed.
- **Acting:** `calendar.add {url}`, `calendar.remove {id}` and
  `calendar.join {id, token?}` act (`--allow calendar`); add's errors come back as code `failed` with
  the panel's words; join opens the gathered event's own link (the ui's `link` is ignored) as
  `spawn.open` does. `calendar.refresh` downloads every calendar now (code `failed` only when all fail); while
  `calendar` is in `ui.shown` the same download runs on showing and every 10 min, only on a
  core that may act. A failed download keeps the cached file.
  The state has no `add` member: the ui keeps its own busy flag (calendar/CONTEXT.md).

### 3.21 `clipboard`
- Owns: `cliphist -preview-width 400 list|decode|delete`, `wl-copy [--type MIME]` (spawned detached,
  not killed with core), `wtype -M ctrl -k v -m ctrl`, thumbnails `~/.cache/mars/clipthumbs/`
  (bounded by mars-cleanup's job `clipboard-thumbnails`, key = id + preview hash; `ffmpeg` for video; image decode off the loop). **As built:**
  every picture through `ffmpeg` (no `image` crate), a copied SVG file through `rsvg-convert` at
  90 dpi (GdkPixbuf's SVG loader is librsvg too).
- List `clipboard.items` (only while subscribed; read fresh each time, dropped after)
  `{id, kind: "text"|"image"|"files"|"color", preview: s, haystack: s, thumb: path?, color: s?,
  folder: s?}`. State `clipboard {state: "loading"|"ready"|"error", error: s?, total: i}`.
- Commands: `clipboard.paste {id}` (sent by the ui after its exit animation),
  `clipboard.copy {id}`, `clipboard.delete {id}`. The AND-of-words filter over `haystack` is the
  ui's (4.2).
- **Acting:** `clipboard.copy {id}` and `clipboard.paste {id}` act (ids of
  the last opening, kept after it closes); paste presses Ctrl+V no sooner than 120 ms after it was
  asked. `clipboard.delete {id}` (`cliphist delete`
  fed the item's line; the row goes), `clipboard.copy {text, sensitive?: b}` (`wl-copy --type text/plain`, the Inbox's; `sensitive` keeps a
  password out of clipboard history and the command log).

### 3.22 `emoji`
- Reads `$MARS_PREFIX/share/mars/data/emoji.tsv` and `kaomoji.tsv`; owns usage and tones
  `~/.local/state/mars/emoji.json` (shared with the inbox composer), the Kitchen list
  `~/.cache/mars/emoji-kitchen-v2.tsv` (one-time download, held only while used) and stickers
  `~/.cache/mars/emoji-kitchen/`, placement (`hypr.caret`, then pointer/window fallbacks, clamped to
  the monitor), typing (`$XDG_RUNTIME_DIR/mars-caret.sock` first, `wtype` fallback), copy (`wl-copy`,
  PNG for stickers).
- List `emoji.table` (static, subscribed while the picker or composer needs it) `{id: glyph,
  name, group, tones: b, keywords: s}`. State `emoji.results {gen, ids: [s], title: s}`. State
  `emoji.kitchen {state, msg: s?}`. List `emoji.mixes/GLYPH {id, path?}`. **As built:** + list
  `emoji.kaomoji`; `emoji.table` is the rows of `emoji.tsv` that the system's emoji face draws as
  one glyph (fontconfig's `emoji` family, asked at start), published once and again only when a skin tone
  changes; `emoji.kitchen` carries the Kitchen's list while it shows; `emoji.suggest {word}` -> `{items: [{id, glyph, name}]}`
  (`id` the base emoji, as in `emoji.table`; `glyph` in the chosen tone) is the composer's.
  **As built (core small items):** `emoji.table` rows have `mix: b` (whether the emoji has Kitchen
  mixes: the "⌃K mix" hint), from the Kitchen list's first fields, read at start and when the file
  changes; no list: every emoji `true` (kitchen_has()'s "offer it"). `emoji.mixes/GLYPH` (GLYPH
  percent-encoded, as in the table or without U+FE0F) is a list `{id: the sticker's gstatic path, as
  in `emoji.results`' mix items' `path`, partner, name, path?: the PNG in
  `$XDG_CACHE_HOME/mars/emoji-kitchen/`}`, in the Kitchen tab's order; following one loads the
  Kitchen's list (it is filled when the list is read; not an emoji: empty). `emoji.sticker {id}` ->
  `{path}` downloads one of an open `emoji.mixes`' stickers (only those: `not_found` otherwise) with
  curl, six at a time; the row gets `path`;
  it acts (writes the cache, reaches the network): `denied` in observe mode, `failed` "couldn't
  download it". `emoji.place {width, height, typed?: b (default true)}` -> `{monitor, x, y, origin:
  [x, y]}`: the picker's placement (monitor-local logical px of the picker's top-left, the point in it
  it grows from), from read-only `j/` queries, so a dev core answers it.
- Commands: `emoji.query {gen, text, tab}`, `emoji.place` -> `{monitor, x, y}`, `emoji.type
  {text}` (sent after the picker left; core waits 60 ms more), `emoji.copy {text}`, `emoji.use
  {glyph}`, `emoji.tone {glyph, tone}`, `emoji.sticker {id}` -> `{path}`, `emoji.paste_sticker {id}`,
  `emoji.build_data {csv}` (ctl only).
- **Acting:** `emoji.type {text}` (mars-caret first, else wtype 110 ms after
  the ask), `emoji.copy {text}` (wl-copy) and `emoji.use {glyph}` (frecency into `emoji.json`) act.
  `emoji.tone {glyph, tone: 0-5}` and `emoji.paste_sticker {id, copy?: b}` (PNG to
  wl-copy, then Ctrl+V 110 ms after the ask unless `copy`; a sticker of the last closed mixes
  topic still counts) act.

### 3.23 `dictate` (bridge; mars-dictate itself stays Python)
- Owns: the receiving end of mars-dictate's `send dictate …` datagrams (front door), the Dictation
  window's files in `~/.local/share/mars-dictate/` (`settings.json`, `words.tsv`, `snippets.tsv`,
  `history.jsonl` under `history.lock` flock; formats and headers as mars-dictate writes them; directory
  watch, 120 ms settle).
- State `dictate.pill {mode: null|"listening"|"loading"|"hands-free"|"working"|"done"|"message",
  live: s, message: {icon, text, role, chip: s?}?, learned: {heard, meant}?, seq: i}`. Stream
  `dictate.level f` (0..1, the learned noise floor applied in core). **As built:** `dictate.pill` and `dictate.level`
  (and the pill's Undo). **As built:** the window's lists, settings and commands
  below, all of them; history rows also carry `day` ("Today", "Yesterday", "Friday 14 November")
  and `sub` ("09:41 · Firefox", "9:41 AM · Firefox" on a 12-hour clock), what the window's headers and sub lines show.
  Lists `dictate.history {id, t: ts, text, app, icons}`,
  `dictate.words {id: heard, meant}`, `dictate.snippets {id: phrase, text}`; state
  `dictate.settings {…}` (unknown keys are kept on write).
- Commands: `dictate.setting {key, value}`, `dictate.word_add|word_remove`, `dictate.snippet_add|
  snippet_remove`, `dictate.forget {t}`, `dictate.history_clear`, `dictate.undo_learned {heard,
  meant}`, `dictate.copy {text}`. All act (`denied` in observe mode); a bad argument is
  `bad_request`, a failed write or `wl-copy` is `failed`. `word_remove` and `snippet_remove`
  answer `{removed}`; the setting's key must be one of settings.json's eight and its value of
  that key's kind.
- Setting up (opt-in: nothing of dictation downloads before it is turned on). State
  `dictate.setup {state: "unsupported"|"off"|"installing"|"failed"|"ready", share: f|null,
  message: s|null}`, the first that holds: `unsupported` when MemTotal is under 7 GiB (an 8 GB
  machine reports ~7.5) or the CPU has no AVX2, `off` while the `dictation` feature is
  switched off (installed or not), `ready` once `~/.local/share/mars-dictate/ready` exists,
  `failed` when `~/.cache/mars-dictate/install.json` (install.sh and fetch.py write it) says
  so, else `installing`. `share` (0..1) only while installing a download of known size;
  `message` only when unsupported (what is missing: "Dictation needs 8 GB of memory." or
  "...a newer processor.") or failed, in plain words. The file is read at every publish; it
  is watched only while someone follows the topic. Also `cleanup_off: s|null`, only when
  `ready`: why cleanup is off on this machine ("too slow on this machine (about 17 s a
  correction)"), from `~/.local/share/mars-dictate/cleanup-off`, which the dictation daemon
  writes while it is. And `gpu_support: {state: "missing"|"setting_up"|"failed", packages: [s],
  share: f|null}|null`, only when `ready`, on a machine with a Gen12-or-newer Intel GPU (a
  `/sys/class/drm/cardN` bound to the `xe` driver, or of vendor 0x8086 with a device id on the
  fixed list of Gen12-and-newer ones). `missing`: one of `packages` (`intel-compute-runtime`,
  `ocl-icd`) isn't installed, so dictation runs on the processor and the window offers Install
  (`store.plan {kind: packages, title: "GPU support", install: packages}`). Once they are (from
  the window, the Store or a terminal: pacman's local database is watched while the topic is
  followed and dictation is ready), core runs `mars-dictate-install.service` (after a run already
  going ends, once more) and it reads `setting_up` until systemd says that run ended: it
  compiles for the GPU (and may download the cleanup model again, `share` as above) and restarts
  the daemon (an observing core runs nothing and shows null). `failed`: that run didn't end
  well, until the runtime goes or the `dictation` switch moves (turning it on runs the install
  again). Read when the topic gains a follower while dictation is ready, not at start.
- `dictate.turn_on {}`: `unavailable` when `unsupported`; otherwise switches the `dictation`
  feature on (`activity.feature`, which enables and starts `mars-dictate-install.service`),
  answering `{}` once it has, or its error. `dictate.turn_off {}`: switches it off (the install
  unit stops, ending a download part way). Both act. `dictate.switched {}` is Activity's word
  that the switch moved. `dictate.retest {}` runs `mars-dictate retest` (cleanup's speed is
  measured again, and its model downloaded again if it was deleted), answering `{}` once it
  ran or `failed` with what it printed; acting. `dictate.set_up_gpu {}` (acting): runs the
  install unit again after `gpu_support` reads `failed` (Try Again), answering `{}` once it is
  `setting_up`; `unavailable` in any other state.

### 3.24 `inbox` (bridge to the separate Rust daemons)
- Owns: discovery of `org.mars.Inbox.*` (`ListNames` + `NameOwnerChanged`, Demo hidden unless the
  dev profile), `GetAll` + `PropertiesChanged`, all signals, accounts
  (`systemctl --user reset-failed|enable --now|disable --now mars-inbox@ID`, 30 s add timeout),
  the bar count, `recent` chats for the launcher (on connect and 3 s after `ChatChanged`/`History`),
  `Open(chat)` routing (-> `ui.open {panel: "inbox", args: [svc, chat]}`, starting the ui if needed),
  the call (`Call` property), Nominatim place search, pasted pictures to `~/.cache/mars/inbox/pasted/`.
- List `inbox.services {id: service, name, state, pairing_code: s?, account: s?, unread: i}`.
  State `inbox.call {…the Call dict…, pipes as paths}`. List `inbox.chats/SVC` (while shown).
  List `inbox.thread/SVC/CHAT` (while shown; the newest 40, older pages by `inbox.more`):
  messages merged from `ListMessages` and the signals `Message`, `Status`, `Deleted`, `Progress`,
  `Checked`, with `sent_id`/text matching for our own sends.
- Commands: typed ones for the common paths (`inbox.send`, `inbox.more`, `inbox.read`,
  `inbox.viewing` heartbeat every 20 s while attended, `inbox.react`, `inbox.media`, …) and
  `inbox.call_method {service, method, args: […]}`, a passthrough that converts JSON to the method's
  D-Bus signature from introspection, for the long tail (about 80 methods). Events
  `inbox.signal {service, name, args}` for what is not yet in a topic.
- The ui decodes call video from the pipe paths and plays voice/video files itself (view work).
- **Read side:** `inbox.services` rows `{id: service, name, bus, state, unread,
  pairing_code, account}` sorted by name, state `inbox.bar {on, unread,
  state: "quiet"|"unread"|"away", tooltip, glyph}` (the bar icon's `Feed.view()`, golden-tested),
  state `inbox.call` (the Call dict with `service` and `on: true`, or `{on: false}`: a state topic
  can't keep a null key; `quiet: true` on a ringing call that notify's rules hold back, so no card
  opens; while others see the screen, for the whole call, only what `call_manner.rs`'s `SAID_TO_ANYONE`
  lists goes out: no name, number or picture. `silent: true` is a call from a muted chat: a card, no
  ring). Discovery by ListNames + NameOwnerChanged (arg0namespace), properties by
  GetAll (never auto-starting) + PropertiesChanged; no other method is called, so nothing is
  sent, marked read or changed on a real account (tested with a fake daemon that logs every
  method). The Demo daemon is listed in the dev and test profiles.
- **Calls-only services:** a daemon whose `Chats` property is false (the phone link's
  `org.mars.Inbox.Phone`: `State` "connected", `Unread` 0, `Account` the device's name) is a source
  of calls and nothing else. Core leaves it out of `inbox.services`, `inbox.accounts`,
  `inbox.bar` (it never turns the icon on or "away"), the chat views and `inbox.recent`, and never
  asks it for chats or threads. Its `Call` feeds `inbox.call` like any other, with `service_name`
  its `Account` (the device) and the Call dict's `phone: true`, `line` (the number, may be empty),
  `answer` (Answer here takes the call on the laptop over hands-free), `decline`, `hang_up`
  (booleans: which presses work), `here` (the call's sound is on the laptop), `muted` (the laptop's
  mic is off), `taking` and `ending` (Answer, or Decline or Hang up, was pressed and is under way
  over Bluetooth), `status` (the phone's own words for an active call that isn't here, such as
  "Direct voicemail"; absent without) and `note` (a short failure line) passed on. `inbox.call_answer`, `inbox.call_hang_up`
  and `inbox.call_mute` reach it as `Answer`, `HangUp` and `Mute`, through the same gate as any call verb.
  A daemon that doesn't have `Chats` has chats.
  The Call dict's `state` is also `calling` (placed, not connected yet) and `ended` (kept up to
  20 s or until `call_close`), with `alerting`, `sim`, `keypad`, `to_phone`, `bring_here`,
  `close`, `again` and `sim_id` passed on as the daemon sends them. `inbox.call_tones {service,
  tones}`, `call_to_phone {service}`, `call_here {service}` and `call_close {service}` reach it as
  `SendTones`, `SoundToPhone`, `SoundHere` and `Close`; `call_tones` is `bad_request` unless the
  tones are 1 to 32 of 0-9, `*`, `#` and A-D. `call_start` is `bad_request` for a service without
  chats: a number is called with `inbox.call_number`.
- **The phone's calls and people** (`modules/inbox/phone/`): a daemon whose `Phone` property is
  a non-empty dict (the first such one) is the phone that places calls. The daemon keeps it while
  the phone is away, so the book and history stay; it alone matches numbers to people.
  - State `inbox.phone {on, device, device_name, linked, sims: [{id, label}], default_sim, missed,
    needs}`: `on` is linked with at least one SIM; `default_sim` the SIM id calls use unasked
    ("" if none); `needs` as the daemon says (`contacts`, `call_log`, `phone_calls`, …);
    `{on: false}` and empty fields without a phone.
  - List `inbox.phone_people`: `{id, name, numbers: [{number, label}], starred, picture?}` sorted
    by name, every person with a number (PhoneBook, asked again when the property's `people`
    stamp moves). `inbox.phone_people/search/Q`: the first 50 whose name holds Q, or whose number
    holds Q's digits (three or more). Numbers `phone_number::parse` refuses are left out.
    `picture` is the daemon's `picture_path` on every row; a search result or call row whose
    person has a `picture` hash and no path asks ContactPicture while the phone is linked, once per
    (id, hash) until the `pictures` stamp moves or the phone links again; the rows are read again
    when that stamp moves. The whole list never asks.
  - List `inbox.calls`: `{type: "call", id, number, name, person?, picture?, kind, when, count,
    sim?, sim_id?}` (`sim` the label, only on a phone with two or more SIMs; `sim_id` the raw id
    for Call again) from RecentCalls(200), only while the messages window shows (emptied when it hides;
    asked again when the `calls` or `pictures` stamp moves; a failed ask is asked again at the
    next change of an inbox service or when the window opens). `id` is the oldest call of the row, so it stays as calls join.
    `person`, `name` and `picture` are the daemon's. A run of calls of one kind with the same
    `person` (or, with none, the same digits) is one row with its `count`; `when` is worded as chat
    rows are; `name` falls back to the number as typed, then "Unknown number".
  - `inbox.overview.views` ends with `null` and `{view: "calls", glyph, name: "Calls", unread:
    missed or "", in_all: false, account: false, …}` while `inbox.phone.on`.
  - Commands: `inbox.call_number {number, sim?}` takes a number or a `tel:`/`callto:` link,
    cleans it (shared parser `mars_core_kit::util::phone_number::parse`) and calls `Dial(number,
    sim or "")`; `bad_request` when it isn't a number, `unavailable` without a phone that is on.
    `inbox.calls_seen {}` calls CallsSeen (sent when the Calls view opens).
  - Read `inbox.phone_number {text}` → `{number, shown, name?}` (`name`: the daemon's
    `NameFor(number)`, left out when "" or without a phone); `bad_request` when it isn't a number.
- **Read side:** the ui reaches the daemons only through core. Every
  call goes through one gate (`modules/inbox/bridge.rs`): the reads (every read except Media, Stream, ViewingTopic) always; those three (they write into the daemon's cache, or move
  what it fetches) only in a core that may act, never a dev core; nothing else in this build (every
  call that acts on an account, MoreHistory and Viewing and MarkRead too, is held back). Always
  NoAutoStart. Topics (row ids are strings; ids of rows that aren't chats or messages start with `#`):
  - state `inbox.overview {empty, views: [{view, glyph, name, account, unread, in_all}|null], status_services}`:
    the peek's empty text, the switcher's lines (null: the divider). `account` is true for an
    account's line, false for For you, All and Calls. `in_all` is
    false for an account hidden from All by `inbox.show_in_all {service, shown}` (answers `{}`).
  - list `inbox.recent`: each connected service's latest 40 chats (the launcher's "Message Alice"),
    asked as it connects and 3 s after ChatChanged/History; rows are the daemon's chat dicts with
    `id: "SERVICE/CHAT"`, `chat` (the daemon's id), `service`; services by name.
  - list `inbox.chats/peek[/LIMIT]` (the newest LIMIT first, pinned or not; default 7; a last row
    `{type: "more"}` when older ones exist) and `inbox.chats/VIEW[/LIMIT[/MODE]]`
    (VIEW `you` | `all` | a service; LIMIT default 80; MODE `archived`, `search/QUERY`, `folder/N`):
    rows `{type: "chat", id: "SERVICE/CHAT", chat, service, …the chat dict…, when, line, count,
    count_shown, dot, for_you, badge?}`, `{type: "heading", text}` (For you's), `{type: "vacancy",
    text}` (the window's vacancy line; the peek's empty text), `{type: "more"}` (a service gave all
    asked for: grow LIMIT). Kept in place (update in place on ChatChanged,
    asked again when its rules say), republished at midnight (`when`).
  - list `inbox.thread/SERVICE/CHAT`: `{type: "day", text}`, `{type: "unread", text}`, `{type: "msg",
    id, run, grid?: [messages drawn in its album grid], …the message dict…}`, `{type: "typing", who?, hue?, avatar?}` last
    (in a group, the first person typing: their name and picture, and the hue their messages have);
    state `inbox.chat/SERVICE/CHAT {loading, more, older_failed (the last page asked before these
    didn't come), about, typing, chat, pins: [{id, line}], calls,
    waiting?}`. Either topic opens the conversation (GetChat, then the thread opens); `media`,
    `thumb`, `poster` are the daemon's file paths (photos fetched by themselves by a core that may act).
  - list `inbox.status` (WhatsApp's Status strip, loaded while `messages` is shown): `{id:
    "SERVICE/SENDER", service, sender, me, name, picture, muted, unseen, latest, first_unseen, short,
    tooltip, posts}`; a post is its message (`ts` in seconds, worded by the ui) with `unseen` (someone else's, not yet looked
    at: what `inbox.view_status` takes) and `caption` (a photo's or video's words, "" for none).
  - events `inbox`: `inbox.signal {service, name, args}` for every signal; Open also as `ui.open
    {panel: "inbox", args: [service, chat]}`.
  - commands: `inbox.more {service, chat}` → `{asked}` (the page before; the ui sends it near the
    top while `more`), `inbox.go_to {service, chat, message}` → `{asked}` (lists what is around a
    message that isn't loaded; the state's `not_found` names one that isn't there, `not_reached` one
    the service failed to answer for), `inbox.newer`
    (the page after, while the state says `newer`), `inbox.latest` (the newest again),
    `inbox.reload {topic}`, `inbox.attend {service, chat, attended, bottom}` (the
    unread rules' inputs; what they'd send is held back), `inbox.call_method {service, method, args}`
    → `{result}` (the gate's reads; `failed` with the daemon's message). Every other `inbox.*`:
    `denied` in observe mode.
- **Acting:** a core that may act (never a dev core) calls the thread's
  MarkRead, MoreHistory and Viewing (every 20 s while attended, `""` when it goes) and fetches
  pictures. `inbox.call_method` also takes SendText, React, MarkRead, MoreHistory, Viewing,
  ViewStatus, MuteStatus, Media, MediaAsked, Stream, ViewingTopic. Typed: `inbox.send {service,
  chat, text, reply_to?, preview?}` (your message shows at once as `sending-N`, status 0, and
  becomes the daemon's under its id; kept as failed if not sent), `inbox.mark_read {service, chat}`,
  `inbox.react {service, chat, message, emoji}`, `inbox.media {service, chat, message, asked?}`,
  `inbox.view_status {service, id}` (someone else's unseen post only, else `not_found`),
  `inbox.mute_status {service, sender, muted}` (the strip follows once the daemon agrees); each
  → `{result}` or `failed`.
- **As built (conversation):** message rows of `inbox.thread/SVC/CHAT` also carry
  the bubble's words (golden-tested): `rich` (StyledText after the caption rules; inbox/CONTEXT.md),
  `stamp` ("★ edited 14:02", a channel's views first), `ticks` (`sending|sent|delivered|read|
  failed`, yours), `big`, `code`, `who` + `hue` (groups, theirs), `reaction_pills [{emoji, count,
  mine}]`, `length_seconds` (voice, audio), `video_seconds` + `video_size` (bytes), `doc_size` (bytes), `moment` + `caption` (photos, videos),
  `progress` (an asked fetch, any kind: a share 0..1, the stamp "Fetching…" meanwhile), cards' `wide`,
  `site`, `href`, `doc_kind`, `doc_line`, `contacts [{name, number, chat}]`, `place_line`,
  `map_tiles [{path, x, y}]` (OSM, cached in ~/.cache/mars/maps), a poll's `asks` + `total`, and
  yours `edit_until` + `delete_until` (unix s). `inbox.thread/SVC/CHAT/N`: a forum topic's
  messages alone (ViewingTopic). List `inbox.folders/SVC {id, key, name, count}` ("All" first).
  `inbox.chats` rows with `badge` also have `badge_tint`, overview views a `tint` (the app's colour
  role), status posts an `ago`. Reads a dev core answers: `inbox.search {service, chat, query}` →
  `{rows: [{id, ts, when, words}], said}`, `inbox.message_info {service, chat, message}` →
  `{sections: [{title, rows: [{name, when}]}]}`, `inbox.starred {}` → `{rows: [{service, chat,
  chat_name, id, ts, when, words}]}`, `inbox.chat_info {service, chat}` → `{name, picture, group,
  sub, about, made, expiration, expiration_name, lengths, can_invite, admin, blocked, members:
  [{id, name, picture, role, role_name, you}]}` (`lengths` is empty for a service with no
  disappearing messages), `inbox.place_search {query}` → `{places: [{name,
  address, latitude, longitude}]}` (Nominatim). Acting (a core that may act): `inbox.send {..,
  text, mentions, reply_to, preview, group?, quoted?}` (an unsent one stays, failed, its id in the
  error's `detail.message`; with `group`, `reply_to` is that group's message and `quoted` its words:
  a private reply, offered where `inbox.chat/SVC/CHAT` has `private_replies`), `send_again|drop_unsent {message}`, `edit {message, text, mentions}`,
  `delete {message, everyone}` (status@broadcast: DeleteStatus), `forward {message, to}`,
  `star {message, starred}`, `pin_message {message, length: day|week|month|""}`, `vote {message,
  options}`, `press {message, row, column}` → `{answer}`, `fetch {message, open, for: copy?}` → `{path}`,
  `named_file {message}` → `{path}` (a downloaded file under its proper name, to drag out; any core),
  `save_as {message}` → `{path}` ("" closed; picks while it downloads), `cancel_fetch {message}`
  (CancelMedia: that fetch, and a save waiting on it, answer code `canceled`; an asked row has
  `fetching: true` until then),
  `played`, `typing {what}` (told every 8 s at most, taken back 5 s after the last), `record`,
  `stop_recording {send}`, `send_file {path, text, mentions}`, `send_poll {question, options,
  selectable}`, `send_contact {person}`, `send_place {latitude, longitude, name, address}`,
  `choose_file {}` / `pick_file {purpose}` → `{path}` (the portal), `pin {pinned}`, `archive
  {archived}`, `mute {seconds}` (-1 always, 0 unmuted), `mark_unread`, `set_expiration {length}`,
  `invite_link` → `{link}`, `block {blocked}`, `leave`, `change_member {member, to}`,
  `status_post {text, background} | {path, caption}`, `account_add {unit}`, `account_remove
  {name}`, `account_password {service, password}`, `call_start {video}`, `call_answer`,
  `call_hang_up`, `call_mute|camera|share|hand {on}`, `call_react {emoji}`, `call_add {chat}`.
State `inbox.accounts {installed, accounts: [{name, unit, glyph, tint, sub, sub_error, dot, word, trail, linked_by_phone, ask: scan|password|sign_in|signed_out|"", state, qr, steps, hint}], addable: [{unit, name, glyph, tint, sub, caution, adding, error, another}]}` follows the daemons and the add/remove verbs. `another`: the app has an account already. A non-empty `caution` is asked before adding (WhatsApp: experimental).
- **As built (Gmail):** the daemon `org.mars.Inbox.Gmail` (unit `mars-inbox@gmail`).
  `inbox.accounts`: Gmail is addable (`sub` "Sign in with an app password"); its row in State
  "sign-in" has `ask: "sign_in"`, `hint` (the address last used, from PairingCode), `word` "Needs
  signing in", `dot` "attention", `trail` "", three `steps`. `inbox.account_sign_in {service,
  address, password}` -> SignIn (acting; `failed` carries the daemon's words; the password never
  reaches the command log). `inbox.chat/SVC/CHAT`'s `chat.kind` is "mail" for a Gmail thread;
  each `type: "msg"` row of its `inbox.thread/SVC/CHAT` also has `mail {subject, from, address,
  to, cc, when, rich, attachments: [{index, name, size (bytes), glyph}], starred, original}`: `to` and
  `cc` one line each of names ("me, Alice Jones, frank@example.com": the name, else the address,
  "me" for the account's own; "" for none), `when` "18 Nov 2026, 14:02", `rich` Qt RichText (the
  daemon's cleaned html, else the plain text escaped with links and `<br>`), `size` "0.2 MB"
  ("" when unknown), `original` true when there is html. Acting: `inbox.reply {service, chat,
  message, text, everyone, files}` (shown at once as `sending-N` of kind "mail", as
  `inbox.send`; `send_again` repeats it), `inbox.attachment {service, chat, message, index}` and
  `inbox.original {service, chat, message}` -> `{path}`, the file opened through `spawn.open`.
- **As built (Gmail, part 2):** a mail's `mail` object also has `quote` (the quoted
  history cut off the body: the daemon's `quote_html`, else `quote` escaped with links, as `rich`;
  "" for none). `inbox.folders/SVC` rows have `label` (true for an app that writes mail's ids from
  1000 up: the account's labels), and a mail app's first row is "Inbox" (key 0) where others' is
  "All"; asked again on the service's `History("")`. List `inbox.chats/SVC/LIMIT/find/Q` (an
  account view only; else empty): FindChats(Q, LIMIT), the account's own search, rows as a
  folder's (archived included; listed chats change in place on ChatChanged, nothing else comes
  in; `more` when the answer was full). A mail app's `folder/N` lists keep their rows the same way.
  `inbox.overview` views have `finds` and `compose` (true for an app that writes mail: Gmail).
  `inbox.chat/SVC/CHAT` has `labels` (the chat's label names, [] for none), and its `chat.labels`
  and `chat.draft` follow ChatChanged. `inbox.chats` rows have `draft` (the chat's draft text, ""
  for none). Commands, for an app that writes mail only (`unavailable` "WhatsApp can't"
  otherwise): `inbox.label {service, chat, label, on}` -> `{result}` (acting; Label);
  `inbox.draft {service, chat}` -> the draft `{message, everyone, to, cc, bcc, subject, text,
  files}` or `{}` (Draft; it fetches the attachments into the daemon's cache, so `denied` in a dev
  core); `inbox.save_draft {service, chat, message, everyone, to, cc, bcc, subject, text, files}`
  -> `{chat}` (the thread the draft lives in; `chat` "" for a new mail's first save) and
  `inbox.drop_draft {service, chat}` -> `{result}`, both acting but quiet (a failure is logged and
  answered `failed`; the ui shows no wait and no error); `inbox.compose {service, to, cc, bcc,
  subject, text, files, chat}` -> `{chat}` (acting; the sent mail's thread, "" when Gmail hasn't
  filed it yet; `bad_request` with nobody in to, cc and bcc); `inbox.people {service, query}` ->
  `[{name, address, line}]`, at most 8, `line` "Name <address>" or the address (a read).
  
- **As built (Slack, milestone 1):** the daemon `org.mars.Inbox.Slack` (unit
  `mars-inbox@slack`, `slack2`, ...). The app Slack (glyph U+F04B1, tint `purple`) has
  `replies`, `availability` and `pauses`; `inbox.overview` views carry those three, and
  `picture`. A daemon's `Title` and `Picture` name its account wherever it is named: the view's
  `name`, the bar's tooltip, `inbox.call`'s `service_name`, the Accounts row's `title` (its
  `picture` beside it). Accounts rows also have `workspaces` ([] unless asked); a Slack row in
  State "sign-in" has `ask: "workspace"` with `workspaces: [{id, name, domain, picture,
  taken}]` (Workspaces; `taken`: another Slack account's `Account` is that domain), `ask:
  "zen"` when none is signed in in Zen (asked again every 10 s while the window shows, and as it
  shows), `ask: ""` until Workspaces answered. `inbox.reload
  {topic: "inbox.accounts"}` asks Workspaces again; `inbox.account_workspace {service, id}` ->
  ChooseWorkspace (acting). List `inbox.replies/SVC/CHAT/PARENT`: the parent as `{type: "msg",
  id: PARENT, head: true, run: false, ...}` (once known: from ListReplies' page that reaches the
  first reply, a held copy in an open conversation, or its Message), `{id: "#count", type:
  "count", text: "3 replies"}`, then the replies as `inbox.thread`'s rows (the unread line says
  "N unread replies"). State `inbox.replies_head/SVC/CHAT/PARENT {loading, more, older_failed, following,
  count, chat_name, typing}` (`chat_name` "#general" for a channel or private one, a DM's name
  as is). Either opens the replies (GetChat, ListReplies(chat, parent,
  before, 40) paged as ListMessages, ViewingReplies(chat, parent) while attended and every 20 s,
  ViewingReplies("", "") as attention goes or the last replies of that service close (another
  still on screen is told again),
  MarkRepliesRead(chat, parent) as the newest is seen; no Pins, no MoreHistory). A Message with
  a `parent` (and no `origin`) goes to those replies and to the chat only with `in_chat`; a
  parent's Message updates the head. Deleted, Status, Progress and Presence go to the
  chat and all its open replies; Activity to the chat, or to its `parent`'s replies. `inbox.thread` rows: `replies {count, people: [{name,
  picture}], last_at (ms; the ui words "Last reply 2 h ago"),
  unread, following}` (null when the message's `replies` is 0, absent when it has none),
  `in_chat_line` ("replied to a thread: " and the parent's first 60 characters, or "replied to
  a thread" when the parent isn't loaded) on a reply shown in the chat, and `in_chat_rich`, the
  same line as StyledText through the message markup (custom emoji as their `<img>`, mentions
  as names); a listed-elsewhere row
  (`origin` set) has `opens {chat, parent, message}` (parent: its own, or its id when it has
  replies, else "") and, on Activity, `activity_line` ("mentioned you", "reacted ✅️ to yours",
  "replied", "invited you"); rows of different origins never make a run. `rich`: each named
  link (`links`) `<a href="ADDRESS">words</a>` (whole words, one occurrence per link), each
  custom emoji (`emoji`) `<img src="file://PATH" width="18" height="18">`, a mention whose `mention_ids` entry is a channel
  (C… or G…) `<a href="mention:N"><b>#name</b></a>`; `reaction_pills` mark `mine` from `yours`
  (else `reacted`) and carry `picture` for a custom one. `inbox.chat/SVC/CHAT` has `replies`
  (the app has them). Commands take `parent` to address the replies: `inbox.send {.., parent,
  in_chat}` -> SendReply (shown at once as `sending-N` in the replies, with `parent` and
  `in_chat`), `inbox.send_file {.., parent, in_chat}` -> SendReplyFile, `inbox.more`,
  `inbox.attend`, `inbox.typing` (Typing(chat, what) as for the chat), `inbox.fetch`,
  `send_again`, `drop_unsent`; `inbox.record` with a parent answers `unavailable`.
  `inbox.follow {service, chat, parent, on}` -> Follow -> `{result}`. For an app with replies,
  `inbox.chats/all` and `/you` (no search, folder or archive) and `inbox.chats/peek` list a chat
  of kind "channel" or "private" only while it is for you, marked, or `loud` with something
  unread, and the listed-elsewhere chats (kinds "threads", "activity", "scheduled") only while
  their `unread` is above 0; DMs and group DMs as always, and the account's own view lists
  everything. A ChatChanged that takes a listed chat out asks that list again. Rows of a list
  with badges (all, you, peek) also carry `badge_picture` (the account's `Picture`) when it has
  one. The signal `OpenReplies(chat, parent)` (a reply's notification was clicked; the daemon
  sends `Open(chat)` too) goes to the UI as `ui.open {panel: "inbox", args: [service, chat,
  "replies", parent]}`. Gate reads: ListReplies,
  Workspaces, Reactors (typed, for `call_method`).
- **As built (Slack, milestone 2):** statuses, for an app with `availability`
  (Slack; every other app's rows and states are as before). Chat rows of `inbox.chats/...` whose
  chat has a `person` carry that person's availability flat (`presence`, `paused`,
  `paused_until`, `huddling`, `status_text`, `status_until`) and `mark` ("active", "away",
  "active-paused", "away-paused", "huddle", ""; huddle wins, then the pause), `status_emoji` (a
  character to draw, "" for none or a custom one) and `status_emoji_file` (a custom one's
  picture, ""); a status or pause past its until shows nothing. No mark on channel rows. State
  `inbox.chat/SVC/CHAT` (that app) always has `mark`, `status_emoji`, `status_emoji_file`,
  `status_line` ("In a huddle · Out sick until 15:00 · Notifications paused until tomorrow
  09:00", the parts there are; times as "15:00", "tomorrow 09:00", "Friday 09:00", "3 Dec"; ""
  for none: the head's line when nobody types). State `inbox.chat_marks/SVC/CHAT {marks:
  {PERSON: {mark, status_emoji, status_emoji_file}}}`: the members of the last
  `inbox.chat_info` of that chat (the first 100), live; follow it only while the details pane
  shows, since its people are watched only while it is followed. `inbox.chat_info`'s `members`
  also carry `mark`, `status_emoji`, `status_emoji_file` as known then. Rows and states are
  published again when a shown status or pause runs out. Message rows with a `sender_emoji` have it as the character to draw ("" for a custom one)
  and `sender_emoji_file`; `org` comes as the daemon says. Whose availability is fetched: Watch
  (people) 1 s after the people on screen change (one-to-one chats' people in followed lists and
  conversations, the members in a followed `inbox.chat_marks`), `Watch([])` once none;
  the `Availability` signal updates rows and states in place (Watch, then Availability() for
  the people newly watched, in that order). Your own: state `inbox.me/SVC
  {mark, presence, away_by_hand, emoji, emoji_file, text, until, until_line ("until 15:00", ""),
  paused_until, paused_line ("Paused until 18:00", ""), name, picture, choices: [{emoji,
  emoji_file, text, clear, seconds, ends}], clear_after: [{name, seconds, ends}]}`: `emoji` is
  what `set_status` takes back (a character or ":name:"), draw `emoji_file` when it is set;
  `clear_after` is Never, 30 min, 1 h, 4 h, Today, This week; `ends` is "today" (Today, and a
  choice that clears "Today") or "week" (This week), else "". Republished every minute while
  followed; StatusChoices is asked as it is followed. The you row
  `{id: "#me", type: "me", service, ...the same fields but choices and clear_after}` is first in
  `inbox.chats/SVC[/LIMIT[/folder/N]]` of such an app (not All, For you, the peek, a search, a
  find or the archive). Commands (acting): `inbox.set_presence {service, away, all}`,
  `inbox.pause {service, minutes, all}` (0 resumes), `inbox.set_status {service, emoji, text,
  seconds, ends, all}` (send the pill's or choice's `seconds` and `ends`: `ends` "today"/"week"
  is worked out as the command comes, else seconds from now, 0 never clears) -> `{result}`; `all` does it on every
  connected account of such apps; `unavailable` "WhatsApp can't" without `all` for another app.
  The DND ask, for an app with `pauses`: state `inbox.pause_ask {asking, where: "center"|
  "toast"|"", workspaces: [{service, title, picture}]}`, asking as DND turns on (`notify.dnd`
  with `from: "center"` from the center's button: `where` "center", shown under it; anything
  else: "toast", core's critical note "Also pause Slack notifications?" with the workspaces'
  titles as lines and actions Pause Slack too / Not now / Remember my choice) for the connected
  accounts with no remembered answer; remembered "pause" ones are paused without asking.
  `inbox.pause_answer {answers: [{service, pause}], remember}` -> `{}` (`not_found` when nothing
  is asked; answers it, remember keeps each in `~/.local/state/mars/inbox.json`
  `pause_with_dnd`, a dev core in memory and it pauses nothing). A pause is 24 h, renewed by
  the clock 12 h before it ends while DND stays on (looked at again as an account comes back);
  DND off resumes only pauses core made that weren't changed in Slack meanwhile (kept in
  inbox.json `paused_for_dnd`, so a restart still undoes them), and takes the ask and its note
  away. `inbox.pause_toast` is the toast's answer, from notify only. Gate reads: Availability, StatusChoices, EmojiFile; Watch, SetPresence,
  PauseNotifications, SetStatus act.
- **As built (milestone 3):** additions only. Threads in All: the Threads, Activity
  and Scheduled chats (kinds "threads", "activity", "scheduled") are never listed beyond their
  account. A chat whose dict has `replies_unread` > 0 (the daemon's unread replies in followed
  threads, with `replies_ts`, `replies_line`, `replies_parent`) is listed in `inbox.chats/all`,
  `/you` and `/peek` whatever its kind and is "for you" (`for_you` true in every view); in those
  three its `count` is unread + replies_unread and it sorts by max(ts, replies_ts), and when
  replies_ts > ts its row has `thread_line` (`replies_line` as plain text) and `opens {chat,
  parent: replies_parent, message: ""}`; in the account's own view the row is as before. Order:
  `~/.local/state/mars/inbox.json` `order` (service names; a dev core keeps it in memory);
  `inbox.order {services}` -> `{}` (`bad_request` without `services`) puts those first, the
  ones it leaves out keep their old order after them; accounts never ordered come last, by
  name. `inbox.overview.views` (and so All's filter), `inbox.accounts.accounts`,
  `inbox.services`, the bar's tooltip, `inbox.recent` and `status_services` follow it. Each
  view line has `key` ("`" For you, "1" All, "2".."9" the connected accounts in order, "" past
  the ninth line) and `creates: [{label, action}]` (Gmail: New mail `new_mail`; Slack: New
  channel `new_channel`, Browse channels `browse`; [] for the rest, For you and All); `finds` is
  true for Gmail and Slack (`/find/Q` is FindChats). Accounts rows have the same `key`. Telegram
  has the status strip (`status_services`); `inbox.status` rows of yours carry `text_posts`
  (WhatsApp true, Telegram false: hide "Text"), and view lines carry the app's `status_text`. Slack: `inbox.browse {service, query}` ->
  `{rows: [{chat, name, about, members_line ("42 members", "1 member", ""), private}]}` (Browse,
  at most 100; a read a dev core answers); acting: `inbox.join {service, chat}` (Join),
  `inbox.create_channel {service, name, private, about}` -> `{chat}` (CreateChannel;
  `bad_request` without a name), `inbox.topic {service, chat, name, topic}` (DescribeGroup),
  `inbox.schedule {service, chat, parent?, text, mentions?, at}` -> `{id}` (ScheduleSend; `at`
  unix s, `bad_request` unless it is to come), `inbox.reschedule {service, id, at}`
  (Reschedule; `at` 0 or past sends it now), `inbox.huddle {service, chat}` -> `{link}`
  (HuddleLink, then `spawn.open`), each -> `{result}` unless named. `inbox.chat/SVC/CHAT` has
  `huddle` (follows ChatChanged; rows carry the chat's own `huddle`) and `schedules` (the app can
  schedule: Slack). Edit and Delete with chat
  `~scheduled` act on a scheduled message as the daemon does. Rows of a listed-elsewhere conversation with `scheduled` have `goes`
  ("Sends today at 18:00", "Sends tomorrow at 09:00", "Sends Friday at 09:00", "Sends 3 Dec at
  09:00"; a time already gone by a day or more says its date). Gate: Browse reads; Join, CreateChannel, DescribeGroup, ScheduleSend, Reschedule,
  HuddleLink act.

### 3.25 `setup`
- State `setup {state: "idle"|"running"|"paused"|"done"|"problems", title, text, clock: s,
  started: ts, dismissed: b}` (new run when EPOCH differs by > 0.5 s; clock refreshed 1 s while
  running and shown). Commands `setup.dismiss`. On `done|problems` with `dismissed`: notification
  "Setup applied" / "Setup applied, with problems".
- The state survives a ui restart in the middle of setup.sh.

### 3.25a `about`
- No topic. Command `about.read {}` → `{os: {name, version}, mars: {version, changes: b,
  deployed?: ms}, name: s|null, device: null|{name, is_board: b}, firmware: null|{version,
  month: "YYYY-MM"|null}, processor: {name, maker: s|null, cores: i}, graphics: [{name,
  maker: s|null, built_in: b}], memory_bytes: i, disk: {total, free} (bytes), kernel: s|null,
  hyprland: s|null}`, read when asked (modules/about/CONTEXT.md).
  `os` comes from os-release, `mars` from what setup.sh last deployed (`version` its commit,
  `deployed` its time, `changes` when the tree had uncommitted ones), else core's build id
  (`MARS_BUILD` at compile time) as `version`, `device` from DMI without placeholder strings
  (`is_board`: a desktop known by its motherboard). Never a serial number.
  Not acting: a dev core answers it too.
- `about.rename {name}` *acts* → `{name}`: the computer's name through systemd-hostnamed, which
  asks for a password through polkit (no command timeout); at most 40 characters. Password
  dismissed → `denied`.
- `about.report {}` → `{computer: s, errors: s|null, whole_log: b}`: the facts and this start's
  errors for a problem report, without names, addresses or serial numbers. `errors` is "" when
  there are none, null when the journal could not be read. `whole_log` false: only this user's
  own messages could be read. Up to 5 s for the journal and 2 s for the services asked for names.
- `about.report_text {said, computer?: s, errors?: s}` → `{text, body, link}`: the report as
  shown, as Markdown, and as a GitHub new-issue link (cut to fit). `said` is cleaned too, and
  `errors` once more: a service may have told its names only after the report opened.
- `about.report_save {text}` *acts* → `{path, name, folder}`: a new file in Downloads.

### 3.25b `region`
- State `region {time_zone: s, time_zone_city: s, hours24: b, week_start: s, month_first: b}`.
  `time_zone` is an IANA id ("Asia/Kolkata") and `time_zone_city` its last part ("Kolkata").
  `hours24` and `week_start` ("monday" to "sunday") are settings.toml's `[clock]`; without one,
  `hours24` is true and `week_start` the formats' own. Every time Mars writes follows `hours24`. `month_first`: the formats write the month
  before the day (the shell's own dates follow it, in English).
- State `region.page {city: {id, name, country, latitude, longitude}|null, offset: i, ntp: b|null,
  ntp_available: b|null, last_check: i|null, windows_found: b, windows_time: b|null,
  language: {id, name, paper: s|null}, formats: {id, country_code: s|null, country, paper: s|null,
  same_as_language: b}, waits_for_sign_out: "language"|"formats"|null}`. Worked out only while
  followed. `offset` is minutes east of UTC now; `last_check` (epoch seconds) the last time a time
  server answered; `paper` "A4" or "Letter"; `waits_for_sign_out` what this session still has the
  old value of. The nullable booleans are null until timedate1 has answered.
- Command `region.cities {query: s}` → `{cities: [{id, name, place, gap, offset, latitude,
  longitude, chosen: b}]}`, at most 60, best first. An empty query gives the chosen city, then
  the biggest of each country; "UTC+9", "+5:30" or "+0530" gives cities at that offset. `place` is "state,
  country", `gap` the difference from here in words. Not acting, like the three below.
- Command `region.city_at {latitude, longitude}` → `{city: row|null}`: the city a click there means, the
  biggest near the spot in the zone of the city nearest to it.
- Command `region.languages {query: s}` → `{languages: [{id, name, english_name: s|null}]}`: `name`
  in the language itself, `english_name` null when it says the same. This country's come first.
- Command `region.countries {query: s}` → `{countries: [{id, country_code, name, paper}]}`: `id` is
  the locale those formats use, in the chosen language when that country has it.
- Command `region.set {city?: s, ntp?: b, turn_clock?: i, windows_time?: b, hours24?: b,
  week_start?: s, language?: s, formats?: s}` → `{}` once the state shows it. `city` sets its time
  zone too. `turn_clock` moves the time shown by that many minutes (refused while `ntp` is on).
  `windows_time` keeps the hardware clock in local time. `formats: ""` is the same as the
  language. A new language replies `{keyboard: {language, layouts: [{layout, variant}]}}` when it
  is typed with a layout of its own. polkit may ask for a password (dismissed: `denied`); a second
  system change while one runs is `busy`. Acting. Up to 6 min (password asks, then localedef).

### 3.25c `users`
Settings > Users through accounts-daemon (modules/users/CONTEXT.md). Nothing runs while no
`users/*` topic is followed.
- State `users/all {me: {uid, name, full_name, picture, home, admin, signs_in, last_sign_in}, others: [same], first: uid|null, unavailable?: s}`:
  `name` the user name, `picture` accounts-daemon's copy of the picture (a path, "" when none;
  the path stays the same when the picture changes), `home` the home folder, `admin` account type Administrator. `last_sign_in` is Unix
  seconds, null when the sign-in log has none. `signs_in`: a person's account that isn't locked and
  has a login shell. `first`: whose lock screen the computer starts with, null for whoever used it last.
  `others` are the other non-system accounts by user name. Read on open and again on each
  change accounts-daemon signals while followed. Without accounts-daemon: `me` null,
  `unavailable` its error.
- State `users/lock`: the same for the lock screen; `me` null and `others` empty with only one person.
- Every command below is acting (`denied` on a dev core) and has no timeout (a polkit ask can
  wait). A dismissed or refused ask is `denied`; accounts-daemon's other errors `failed`.
- `users.set_name {name}` → `{}`: your full name (trimmed).
- `users.set_picture {path?}` → `{path: s|null}`: without `path` core opens the file chooser
  (Pictures, jpg/png); `null` when cancelled. Also copied to `~/.face`. Over 1 MB, or a
  photo stored turned, core shrinks it (480 px longest side) and turns it upright before handing it to accounts-daemon.
- `users.password {old, new}` → `{}`: runs `passwd` for you, so PAM checks `old` and the
  system's rules check `new`; the login keyring follows if it had the old password.
  `wrong_password` when PAM says `old` is wrong, `refused` with passwd's reason ("BAD PASSWORD: …"), `bad_request` for an empty `new`.
- `users.add {full_name, name, password, admin}` → `{name}`: `name` must match
  `^[a-z_][a-z0-9_-]{0,31}$` (`bad_request`); the password is hashed (yescrypt) in core. If
  the password can't be set, the new account is removed again and the answer is `failed`. `refused`
  for a name in use, or a home folder already there that isn't one kept for that name.
- `users.set_password {uid, password}` → `{}`: a new password for someone who forgot theirs,
  hashed in core. What their old one locked (the login keyring) stays locked.
- `users.remove {uid, delete_files?}` → `{}`: the home folder stays unless `delete_files` is true.
  `refused` while they are signed in, or when the folder to delete isn't only theirs.
- `users.set_admin {uid, on}` → `{}`.
- `users.show {uid}` → `{}`: that person's desktop to the front, started if they aren't signed in.
  Only while your own is in front and locked; `failed` otherwise. Theirs shows its lock screen.
- `users.set_first {uid: u|null}` → `{}`: `first`, for an administrator's password.
- `show`, `set_password`, `remove` and `set_admin` are for others only: your own uid, or leaving no administrator, is
  `refused`; an unknown uid `not_found`. `remove` and `set_admin` run one at a time, each checking
  right before its call.
- The passwords never reach a topic, a reply, an error or the log (cmdlog redacts them).

### 3.25d `firewall` (Settings > Firewall)
ufw and Mars's table of what is closed on public networks, through the root helper
`/usr/lib/mars/root/firewall` (modules/firewall/CONTEXT.md). Following `firewall` reads the state
at once and again within about 150 ms of any change to ufw's settings, the choices or the
networks, whoever made it; what is running is looked at every 2 s meanwhile.

`row = {id: s, title: s, about: s, ports: s, removable: b, trusted: b, public: b}`: an app, a port
allowed in Settings or a rule added in a terminal, and whether other devices reach it on trusted
networks and on public ones. `ports` is for people ("Port 8088 (TCP)", "Ports 41000 to 41255",
"All ports"). A rule's `about` says what limits it ("From 10.0.0.0/24 · On wg0"). The SSH row is
there only while its server runs; the hotspot's rule never is.

`network = {id: s, wired: b, title: s, about: s, reach: s, current: b, trusted: b,
always_public: b}`: one joined now (`current`, first), a saved Wi-Fi network, or a trusted one that
is neither. `reach` is the sentence saying what other devices reach on it. `always_public`: it
can't be trusted (no password, no router to know it by, mobile data), and `about` says why.

- State `firewall {read: b, on: b, blocked: b, rows: [row], networks: [network], changed: b,
  shut_out: [{id: s, program: s, port: s}], unavailable: s|null, changing: [s]}`. `read` false until the
  first answer (show the controls without values). `on` ufw is running. `blocked`: an older
  "Block all incoming connections" is on (Mars's deny from anywhere on every interface, `in on +`,
  is ufw's first rule in every family it uses), so no row is reachable whatever its switches say.
  `changed`: some row isn't how it started. `shut_out`: this person's programs that wait for
  connections on a TCP port no row covers. `unavailable` a sentence when the state can't be read
  ("Firewall control isn't set up yet: run setup.sh.", "The firewall (ufw) isn't installed yet:
  run setup.sh.", "The firewall's helper didn't answer."); the rest is empty then. `changing`
  names what the running and waiting changes are about: "on", "blocked", "allow", "defaults", or
  the row's or network's id.
- Commands, all *act* → `{}` once the state shows the result, one at a time in the order they came:
  - `firewall.set {on?: b, blocked?: b}`; with both, `blocked` goes first, and a second step that
    fails leaves the first one done.
  - `firewall.reach {id: s, place: "trusted"|"public", on: b}` a row's switch.
  - `firewall.trust|untrust {id: s}` a network's.
  - `firewall.allow {name: s, ports: s, protocol: "tcp"|"udp"|"both"}` a port, or a range like
    "27015-27030", open on trusted networks; `name` may be "".
  - `firewall.remove {id: s}` a `removable` row; a rule added in a terminal is deleted from ufw.
  - `firewall.defaults {}` every row's switches back to how they started. Ports stay in the list.
  What closes needs only the seat (no password). What opens (turning off, unblocking, trusting) is
  admin-only: wheel at the seat without a password, anyone else gets an admin's password ask
  (mars-core's polkit sheet). A refused or dismissed ask is `denied` (nothing changed); the
  helper's socket missing or ufw not installed is `unavailable`; anything else is `failed` with a
  sentence ("That port is already in the list."). The first `on` (before apply ever turned ufw on)
  puts Mars's allowances in place first and is `failed` while one fails. A value already in effect
  changes nothing and asks nothing. No timeout (a password ask can wait); `denied` on a dev core.
- The first time a network is joined on which something running is closed, core posts a notice
  (only a core that may act): Trust This Network, and Always Allow NAME when one app is closed.
  Its answer comes back as `firewall.note_answered {key: s}`.

### 3.25e `welcome`
The Welcome window's state (modules/welcome/CONTEXT.md). Its file is
`$XDG_STATE_HOME/mars/welcome.json {stage, hidden: [row], tried: [key], notes: i, done: [row]}`;
setup.sh writes `{"stage": "first"}` on a run that found no `$XDG_STATE_HOME/mars`, and a missing
or unreadable file is `finished` (never shown).
- State `welcome {stage: "first"|"after"|"finished", open: b, trying: null|"launcher"|"overview"|
  "lens"|"shortcuts", tried: [key], rows: [{id: "secureboot"|"github"|"dictation"|"phone"|"fingerprint", state:
  "todo"|"busy"|"done"|"hidden", detail: s?}], left: i, pictures: path?}`. `open` is `welcome` in
  `ui.shown`. `pictures` is the folder of the window's pictures, `$MARS_PREFIX/share/mars/welcome`,
  left out when that folder is missing.
  `left` counts rows `todo` or `busy`; rows are kept current while the stage isn't `finished`
  or the welcome is open.
  A row is listed only where it applies, in this order: `secureboot` while `secureboot.applies`
  (3.25g), done once its state is `on` (no `detail`: the ui's words), busy while `enrolling`,
  todo for any other state (`off`, `setup_mode`, `pending`, `switch_off`, and one added later);
  `github` while `github.account` is
  `installed`, done once `signed_in` ("Signed in as LOGIN."), busy while `signing_in`, todo
  otherwise (failed too); `dictation` while `dictate.setup`'s
  state isn't `unsupported` and the machine has a Copilot key (a key record that parses, 3.1i2;
  read once at start), done when `ready` ("Ready. Hold the Copilot
  key and talk."), busy when `installing`, todo when `off` or `failed`; `phone` while `link.present`, done once `link.devices`
  has one ("Linked to NAME."), busy while a pairing code or the setup network is up;
  `fingerprint` while `fingerprint.reader` is `supported`, done once a read `fingerprint` page
  lists a print ("NAME added."), busy while an enrol runs (not `failed`). A row once seen done
  stays done (`done` in the file, with no `detail`): prints are read only while someone follows
  `fingerprint`, so the panel follows it while the row shows. Done wins over hidden, hidden over
  busy. No `touchpad` here: the panel reads `input.has_touchpad`.
- Once a login, when the ui first connects: stage `first` opens the welcome; stage `after` with
  something left and under 3 notes so far posts the note "Finish setting up" / "N things left,
  about a minute." (app "Mars", a click on it or its "Open" opens the welcome, `answer_to`
  `welcome.note`), counted only once `notify` was told. A core restart in the same login does
  neither again. A stage never finishes at a login: rows from a source that publishes late
  would be lost for good.
- `trying`: set by `welcome.try {key}`, or by the thing opening (the `launcher`, `overview` or
  `lens` surface appearing in `ui.shown`, or `settings.page` naming `shortcuts` again) while
  the welcome is open and nothing is tried. When the thing opens, its key joins `tried`; when it
  closes again (the surface leaves `ui.shown`, the Settings window ends) `trying` turns null and
  the card comes back. A key asked while its surface already shows is tried at once.
- Commands, each `{}` once the state shows the result: `welcome.open {}` (sends the ui
  `ui.open {panel: "welcome"}`), `welcome.close {}` (`ui.close`; with nothing left the stage
  becomes `finished`, else `first` becomes `after`), `welcome.toggle {}` (the front door's),
  `welcome.hide {row}`, `welcome.unhide {row}`, `welcome.try {key: key|null}` (null cancels),
  `welcome.note {id, key}` (the note's answer: opens the welcome). Not acting: a dev core keeps its file in its own state folder.

### 3.25f `github`
Signs in to GitHub through `gh` (package `github-cli`, optional) so `git push` over https works;
the Welcome's row (modules/github/CONTEXT.md). No Settings page.
- State `github.account {installed: b, signed_in: b, login: s?, signing_in: {code: s?, url: s?,
  copied: b?, finishing: b?}?, failed: s?}`. `installed` is a PATH lookup for `gh` at each read. `login` is
  `gh config get -h github.com user` (a local read, no network; `signed_in` when it exits 0 with
  a name), read when the module starts (so the first state is already read), each time a client
  starts following the topic, and after a sign-in. `signing_in` is there while a sign-in runs:
  `{}` until gh has said the code and then the github.com URL, then `{code, url, copied}`
  ("ABCD-1234", "https://github.com/login/device"; `copied` when gh said it put the code on
  the clipboard), and `{finishing: true}` from an approved login or a stop until gh is gone,
  git set up and the account read again (nothing to cancel, `sign_in` is `busy`). `failed` after
  a sign-in that ended badly: "The code ran out. Try again." when gh says it timed out, else
  "Couldn't sign in to GitHub."; cleared by the next sign-in.
- `github.sign_in {}` → `{}` once gh runs: `gh auth login --hostname github.com --git-protocol
  https --web --skip-ssh-key` with no terminal and without `GH_TOKEN`/`GITHUB_TOKEN` (gh
  refuses to log in while one is set; it copies the code to the clipboard itself); core opens
  the URL in the default browser (`spawn.open`) once it is known. Approved, core runs
  `gh auth setup-git --hostname github.com`, so git asks gh for the token. `busy` while one
  runs, `unavailable` without `gh`, `failed` if gh can't start. Acting. The token stays in
  gh's keeping; core never reads it.
- `github.sign_in_stop {}` → `{}`: ends a running sign-in (no `failed`); nothing while finishing.
  Acting. The last client to stop following the topic ends it too. A stop kills and reaps gh,
  then reads the account: a login gh saved just before (approved as it was stopped) counts,
  and gets `setup-git` as an approved one does.

### 3.25g `secureboot` (the Welcome's row, Settings > Secure Boot)
Turning Secure Boot on for the installer's layout: systemd-boot, the boot image
`/efi/EFI/mars/mars.efi` (on `/boot` where Mars shares Windows' ESP), re-signed by sbctl's hook after updates; the machine's own keys,
made by the installer or else by the helper when it enrols, kept with sbctl's list of files to
sign on the `@boot-state` subvolume (`/var/lib/mars-boot/sbctl`, `/etc/sbctl/sbctl.conf`) so an
undo never brings back keys the firmware no longer holds (modules/secureboot/CONTEXT.md). `SecureBoot` and `SetupMode` are read from
efivarfs as the user when the module starts and with every read (a firmware that couldn't be
read at start is a failed read, `unavailable`, never "no Secure Boot", and is read again on the
next follow, `secureboot.read` or `secureboot.enroll`); whether the image is there, the firmware's platform
key is sbctl's, whether sbctl is installed, whether every boot file is signed and listed, and
whether Windows shares the ESP come from the root helper `/usr/lib/mars/root/secureboot`
(`status`, over `/run/mars/secureboot.sock`, which answers with or without sbctl), asked only where the firmware has a `SecureBoot`
variable, and only when a client starts following the topic or `secureboot.read` asks (the
Welcome's module, while its stage isn't `finished`). Nothing polls.
- State `secureboot {read: b, listed: b, applies: b, state: "off"|"setup_mode"|"pending"|"switch_off"|"on",
  enrolling: b, message: s|null, unfinished: b, fwupd_unsigned: b, fwupd_message: s|null, sbctl: b,
  unavailable: s|null, firmware_setup: b, other_os: b}`. `read` once a read
  finished, or at start where the firmware has no `SecureBoot` variable or couldn't be read.
  `listed`: Settings and its search show the page: the firmware has a `SecureBoot` variable and no
  read has said it doesn't apply here, or a read failed.
  `firmware_setup`, from the last firmware read, is bit 0 of the firmware's `OsIndicationsSupported` (it can be asked to open its
  settings at the next start): while false, offer no restart into the firmware settings and say to
  open them with the key the firmware names while it starts. `other_os`: Windows is on the ESP; a new
  platform key changes what the TPM measures, so BitLocker asks for its recovery key once: say so
  before turning on. `applies` only where the firmware has one and the boot image is there, and
  sbctl is installed or the firmware's platform key is already the machine's own: show no row
  while it is false, and ignore `state`. `sbctl` false (only with the keys in) means updates
  won't sign the boot files again until sbctl is installed again: say so, with no button and no
  steps. `on`: `SecureBoot` is 1. `setup_mode`: `SetupMode` is 1 (the firmware's keys
  were cleared). `pending`: the keys went in during this boot and Secure Boot isn't on yet (it
  turns on at the next start, or with the firmware's switch); it wins over `setup_mode`, which
  some firmware still reports until the next start. `switch_off`: the firmware's
  platform key is sbctl's from an earlier boot and Secure Boot is still off: only the firmware's
  own switch turns it on. `off`: none of these. `enrolling` while `secureboot.enroll` runs (it
  may be waiting on a password). `message` the last enrolment's failure as a sentence ("Secure
  Boot wasn't turned on: WHY."), null after a dismissed password, from the next
  `secureboot.enroll` on, once nobody follows, and when `state` changes; "Secure Boot wasn't
  turned on: it stopped before it finished." when the enrolment ended without an answer, which
  reads the state again. `unfinished` from the helper's status: the platform key is the machine's
  own and a boot file Mars signs isn't signed by its key or isn't listed for re-signing after
  updates, so restarting might not start, whatever this core remembers. An enrolment that put
  the keys in and left it so ("… the keys went in, but …") keeps that sentence in `message`
  (under a later failure, and back once that one goes) while `unfinished` stays, until a later
  `secureboot.enroll` succeeds; neither nobody following nor a dismissed password clears it.
  Without such a sentence (a core started since) the ui words it itself. `fwupd_unsigned` from
  the helper's status too: the platform key is the machine's own and fwupd's loader
  (`/usr/lib/fwupd/efi/fwupdx64.efi`, where fwupd-efi is installed) has no copy signed by its key
  or isn't listed for re-signing, so firmware updates that finish at a restart fail with Secure
  Boot on. The machine still starts, so it is never `unfinished`, and false while `unfinished`
  (finishing signs both); a helper that doesn't say counts it signed. `fwupd_message` the last
  enrolment's failure to sign it ("fwupd's loader isn't ready: WHY."), never in
  `message`, shown only while `fwupd_unsigned` and gone once a `secureboot.enroll` succeeds or the
  status says it is signed. `unavailable` why the last read failed (the helper, or a firmware
  variable that couldn't be read), a sentence, while the state stays the last one read; null once
  a read works. A first read that failed shows `read` and `unavailable` with `applies` false: the
  Welcome sends `secureboot.read` again once each time it opens while it shows so, and Settings >
  Firewall shows the row with that reason (no button, no steps) and sends it once when it opens.
- `secureboot.read {}` → `{}` at once: reads the state again (nothing where the firmware has no
  `SecureBoot` variable, nor while an enrolment runs).
- `secureboot.enroll {}` *acts* → `{}` once the state shows the result. The helper asks polkit
  `com.marslinux.secureboot.enroll` (an admin's password every time, given up after 3 min),
  refuses while an update runs ("an update is running; try again when it finishes"; once
  allowed it holds pacman's lock itself until it answers, so none starts meanwhile), without
  sbctl ("sbctl isn't installed"), and, while the keys aren't in (checked before the password
  and again under pacman's lock), outside Setup Mode, while mars-undo keeps an undo point whose
  snapshot has no `/etc/sbctl/sbctl.conf` ("an undo point from before this computer was ready
  for Secure Boot is still kept; try again after the next update") and where a loader on the ESP that isn't Mars's carries
  no signature at all (a boot menu entry's file, another system's `.efi` in `EFI/*/`,
  `shellx64.efi`, or `EFI/BOOT/BOOTX64.EFI` when it isn't systemd-boot: "… has no signature, so
  it wouldn't start with Secure Boot on"; Mars never signs those). It signs whichever of the
  boot image, systemd-boot on the ESP (and as `BOOTX64.EFI` where that is it), its `.signed`
  copy and mars-undo's copies is unsigned (signed means the file's certificate table holds this
  machine's db certificate, read by the helper itself), enrols nothing unless all of them are
  then signed, lists the first four in sbctl's files_db so its hook signs them again after
  updates, enrols the keys with the certificates other systems and graphics cards' option ROMs
  are signed with kept (`sbctl enroll-keys --microsoft`, plus the firmware's own default db and
  KEK lists where it has them), and checks all of them are still signed, signing any that isn't
  once more. With the firmware's platform key already the machine's own (`pending`,
  `switch_off`, `on`) it finishes instead and never enrols again: `{}` at once, without a
  password, when every file is signed and listed; otherwise, after the password, it signs and
  lists what is missing. A failure once the keys went in says so ("… the keys went in, but FILE
  isn't signed. Don't restart until it is.", "FILE, FILE aren't signed. Don't restart until
  they are.", or "… updates wouldn't sign the boot files again (WHY). Try again before the next
  update."); the state is then `pending` (or whatever it was) with that `message` and
  `unfinished`. fwupd's loader is signed to its `.signed` copy and listed the same way, only
  once the keys are in and every boot file is done, so it never stops the keys going in: failing,
  it is `failed` with "fwupd's loader isn't ready: WHY." (sbctl's words), kept as
  `fwupd_message` with `fwupd_unsigned`; a machine whose keys went in before fwupd came finishes
  it with one more `secureboot.enroll`, and while that is all that is left every failure but
  `denied` is worded so, refusals too. `denied` for a refused,
  dismissed or timed-out password, `failed` with the sentence `message` shows, `unavailable`
  when the helper's socket isn't installed yet ("Secure Boot can't be turned on from here until
  the next update."; also, before any helper is asked, where the firmware has no `SecureBoot`
  variable), `busy` while one runs. No timeout; `denied` on a dev core.
- The restarts: `off` and `switch_off` restart into the firmware's settings with
  `session.reboot_firmware` (3.16) where `firmware_setup` is true, `pending` with
  `session.reboot` unless `message` is set; both answer once systemctl did. `pending`,
  `switch_off` or `on` with `unfinished` offers "Try again" (`secureboot.enroll`, which finishes)
  and no restart and no firmware steps: restarting then might not start.

### 3.25h `history` (Settings > About > Update History)
The undo points mars-undo keeps, read from root's `/var/lib/mars-boot/history.json` only while
a client follows the topic, and re-read on a change of that file, of `undone`, `undone.new` or
`undo-missing` beside it, pacman's lock, `/run/mars-undo/trouble` or `/run/mars-undo/good`, and
after `history.undo_to` or `history.cancel` finishes; nothing polls (modules/history/CONTEXT.md).
- State `history {updated: s|null, points: [{n: i, when: s, kind:
  "update"|"install"|"remove"|"undid", changes_summary: s, kernel_changes: b, undoes: i |
  redoes: i}], undoing: {n: i, before: i}|null, blocked:
  null|"old-system"|"trouble"|"undo-pending"|"counted"|"busy"}`.
  `updated` is the last finished transaction's time and `when` the point's, both in unix seconds.
  Points come newest first; `undid` is "Before you undid it" (offer Redo). `changes_summary`
  ("12 changes, including a new kernel and Firefox", "" with no changes) names a new kernel,
  then apps, else packages; for `install` and `remove` it is only the names ("Steam"). `kernel_changes`: undoing to it starts another
  kernel. A point a listed undo reverted (root's `undid` point B carries `to: N`, the point it
  went back to: N up to B−1) isn't listed; an undo that is itself reverted (redone) hides
  nothing. An `undid` row has `redoes`: the reverted points that weren't `undid` and were listed
  when it ran, which its Redo brings back (1 when root didn't say `to`). Every other row has `undoes`: the listed points that aren't `undid` from this one to
  the newest, the number the button names ("Undo 3 Updates…"). One bad point is left out, not
  the whole list. `undoing` while an undo waits for the restart (N, and B,
  the "Before you undid it" point made for it): show Restart Now and Don't Undo. `blocked`
  says why no undo can start now: `old-system` the running mars-undo has no `undo-to` (after
  undoing to an older system, or without mars-undo), `trouble` this start failed its check or
  an update was cut off, `undo-pending` an undo isn't finished, `counted` the system hasn't
  proven itself since its last update (restart, and wait for the check), `busy` an update is
  running. Until the first follow it is `{updated: null, points: [], undoing: null, blocked:
  null}`.
- `history.undo_to {n}` *acts* → `{}` once mars-undo armed the undo (it happens at the next
  restart: `session.reboot` for Undo and Restart). `n` a positive integer, else `bad_request`.
  Runs `pkexec /usr/lib/mars-undo/mars-undo undo-to N` (polkit `com.marslinux.undo.undo-to`, an
  admin's password every time). `busy` ("An undo is already being set up") while another
  `history.undo_to` hasn't answered. `refused` with mars-undo's line when it refuses (counted,
  trouble, an undo pending, an update running, a point it doesn't list or can't start),
  `canceled` for a dismissed or refused password, `failed` with its line otherwise. No timeout;
  `denied` on an observing core.
- `history.cancel {}` *acts* → `{}`: Don't Undo, `systemctl start mars-undo-cancel.service`
  (allowed without a password at the active seat). `failed` with systemctl's line; `denied` on
  an observing core.
- The `undone` notification (no topic) also tells of undos from this list: "3 updates were
  undone" / "The update was undone" / "The update was redone" (a redo names no held packages),
  or "Nothing was undone" when the computer started without undoing; a click opens Settings >
  About at "Update History…" (`undone.history_answered`).

### 3.25i `ext` (the installed extensions)
Each installed extension's own topics and verbs, passed between clients and the extension's
program (modules/ext/CONTEXT.md). Its manifest names them; nothing else of its is reachable.
- Topic `ext` (state): `{installed: [{id, surface, name, summary, line, devices, on, unit, slice, package,
  parts: [{name, surface, file, layer}], uses: {topics: [s], commands: [s], hooks: [{point,
  KEY: [s]}]}}]}`, the installed extensions as read at core start, with each UI part's whole QML
  path. `summary` is the manifest's (`""` when it has none), and so are
  its `line` (the few words under its name in a list) and `devices` (what it controls, "Galaxy Buds";
  only a `wake = "devices"` manifest may name them). `unit` (`mars-ext@ID.service`) and
  `slice` (`app-mars\x2dextensions-ID.slice`) carry the id with its dashes escaped as `systemd-escape` does
  (`my-notes` is `my\x2dnotes`); `package` is `mars-ext-ID`. `on: false` for one switched off: its program doesn't
  run and the ui loads none of its parts, which are listed all the same. `layer` is `bar`,
  `panel`, `card` or `device` (the page of one Bluetooth device whose `product.extension`, 3.8,
  is this id, loaded by the Bluetooth panel and not as a panel of its own; only a `wake =
  "devices"` manifest may have one). `surface` (`ext.ID`)
  is the bar item's id in the `bar` topic's `items`
  (3.1y) and a bar part's surface; a panel's, card's or device page's is `ext.ID.NAME`. `uses` is what the
  manifest's `[uses]` and `[hooks]` name; a hook carries its point and its narrowing keys as
  written (`{point: "notify.incoming", apps: [...]}`). A manifest may not use `ext.*` or
  `activity.feature`. A live core restarts itself when an extension is installed, removed or
  its manifest changes (after a running Store job ends).
- `ext.switch {id, on: b}` → `{on}`: switches an installed extension (acting). Both ways first
  write `[extensions] off` in settings.toml (`failed`, nothing changed, when that fails); off
  then ends its connection and stops its `unit` and socket, on connects as at core start. Its
  settings are kept; its topics are emptied as at any connection's end.
  `bad_request` for an id that isn't installed.
- Topic `ext.status` (state): `{ID: {stopped: b, line: {text, needs_you: b, button: {label, verb} |
  null} | null}}`, only for the extensions with something to say now. `stopped` once a run ended or
  didn't start 4 times in a row, until one has stayed up for 30 s; core goes on trying all the
  while. Never for a `wake = "triggers"` one, which ends after each run. Published at most every 250
  ms, the newest only. `line` is what the running extension publishes as its own topic `status` (a
  `state` in its `[topics]`): `text` shows in place of its `line` in Settings > Extensions,
  `needs_you` moves it to the top there, and `button` runs its own `verb`, one its manifest's
  `commands` names (else there is no button). `text` is cut at 80 characters and `label` at 24, each
  to one line; a value with no `text` says nothing. Kept apart from `ext`, whose every change makes
  mars-ui build the extensions' panels again.
- `ext.restart {id}` *acts* → `{}`: Start Again. Ends the extension's connection, stops its unit and
  socket, forgets their failures and connects again at once; answered before the program has
  started. A first run that fails says `stopped` again at once. `unavailable` for one that is off,
  `bad_request` for one that isn't installed.
- `ext.open {id}` *acts* → `{}`: shows the extension: its `panel` part (the ui event `ui.open
  {panel: "ext.ID.NAME", args: []}`), else the controls of its first connected device in the
  Bluetooth panel (`{panel: "bluetooth", args: [DEVICE_ID]}`). `unavailable` for one that is off or
  whose devices aren't connected, `bad_request` for one with neither part or not installed.
- Topics `ext.ID.NAME`, state or list as the manifest's `[topics]` says, published by the
  extension (`ready: false` until it first does). When its connection ends, whatever ended it,
  core publishes each one it had published as empty (`{}` for a state, `[]` for a list), so no
  value outlasts the run that published it; one never published stays `ready: false`.
- `ext.ID.VERB {...}` for each VERB in the manifest's `commands`: passed to the extension, whose
  answer is the reply. `unknown` for an extension that isn't installed or a verb its manifest
  doesn't name, `unavailable` when it is off ("NAME is off"), didn't start or stopped before
  answering, or wakes on devices and has none connected ("NAME has no device connected"). No timeout of
  core's; `denied` on an observing core.
- The manifest's `wake` says when core connects, and so starts, the program: `"while-on"` all
  along (again whenever it ends), `"triggers"` at a change under a `[[trigger]] path` or a
  command, `"devices"` while any `bluetooth.devices` row (3.8) is `connected` or `wired` with
  `product.extension` equal to the extension's id. Several such devices share the one
  connection; when the last has been gone for 30 s core closes it, which is the program's sign
  to exit, and a command then wakes nothing; one back within the 30 s keeps the connection, so
  earbuds going in and out of their case don't restart the program. A program that stops while
  no device of its own is connected is not started again until one is, and that stop counts as
  no failure. A `devices` manifest must name `bluetooth.devices` in `[uses] topics` and may have
  no `[hooks]` (nor may `triggers`); what it, as any extension, is told of that topic is only its
  own devices (the wire, below).
- The offer of a device's extension: a connected `bluetooth.devices` row whose
  `product.extension` names no installed extension gets one `notify.post`, once ever per device
  address (app "Bluetooth", "Controls for PRODUCT NAME", "Get its extension to change its
  settings here.", key `mars-bluetooth-extension-EXTENSION`, the extension's id, so no address
  is in the note; actions `default` and `get` "Get"). `ext.offer_answered {id, key}` → `{}` is
  its `answer_to` and, for `key` `default` or `get`, opens the Bluetooth panel (the ui event
  `ui.open {panel: "bluetooth", args: []}`), where the device's gear leads to the install;
  `bad_request` for any other key. The addresses notify took a note for are kept in
  `$XDG_STATE_HOME/mars/bluetooth-extension-offered`, one per line, and are logged nowhere;
  acting cores only.

The extension's wire, one JSON object per line on `%t/mars-ext/ID.sock` (core connects; the
child wire's shapes, 3.1w, in both directions):
- core → extension: `{id, op, args}` a call of its own verb (op without `ext.ID.`), `{id, hook,
  event}` a hook its manifest's `[hooks]` names (`notify.incoming`: `{id, again, app, app_id,
  summary, body}`, `again` when asked a second time after a `wait`), `{tell: {shown: [SURFACE...]}}` the shown
  surfaces named `ext.ID` or `ext.ID.*` (on connecting and on every change), `{topic, value}` a
  core topic its `[uses] topics` names (on connecting and on every change; `null` while
  unpublished; followed as any client following it would be, so a topic made only while followed
  is made; of `bluetooth.devices` an extension, whatever its `wake`, gets only the rows whose
  `product.extension` is its id, connected or not, on connecting and when those rows change, and
  never another device's), `{id, done}` / `{id, failed: {code, msg}}` the answer to its call.
- extension → core: `{id, done}` / `{id, failed: {code, msg}}` its answer (`note`s are dropped);
  to a hook `done` is `"pass"`, `"cancel"` or `"wait"`, and anything else, a failure, or no
  answer within 200 ms is `pass`;
  `{id, op, args}` a call of a core command its manifest's `[uses] commands` names, made as a
  `ctl` caller (`failed` `denied` otherwise, `bad_request` when args isn't an object), `{publish: NAME, value}` a whole new value of `ext.ID.NAME` (dropped
  unless the manifest names it with that kind).

### 3.25j `printers` (Settings > Printers)
CUPS through its own tools (modules/printers/CONTEXT.md). Nothing runs while `printers` isn't
followed, apart from the live core's D-Bus match for new jobs; following it reads at once, again
after 3 s (network printers are still answering), then every 15 s, or 3 s while a job is
unfinished. Printers are told as they answer.

`choice = null | {chosen: s, offered: [[label, value]]}`: null when there is nothing to choose.

`printer = {id: s, name: s, way: "usb"|"network"|"added", status: s, attention: b,
look: "laser"|"inkjet"|"printer", supply: "toner"|"ink", supplies: [{name: s, colour: s,
percent: n, low: b}], picture: s|null, paper: choice, sides: choice, colour: choice}`. `id` is
the CUPS queue. `status` is words for a person ("Ready", "Out of paper", "Not answering"; empty until it is read),
`attention` whether nothing prints until someone does something (low toner isn't that). `picture` is the path of the printer's own PNG.

- State `printers {read: b, unavailable: s|null, printers: [printer], jobs: [{id: n, printer: s,
  title: s, printing: b, pages_done: n}], active: s|null, why: "printing"|"last"|"found"}`.
  `jobs` are this user's unfinished ones. `active` is the printer printing, else the one last
  printed to, else the first found.
- `printers.set {printer, setting: "paper"|"sides"|"colour", value}`: the user's own default for
  that printer. `value` is one of the choice's offered values.
- `printers.test {printer}`, `printers.cancel {job}`.
- `printers.add {address}`, `printers.remove {printer}` (only `way: "added"`): an admin's
  password each time; `canceled` when the person doesn't give it, `failed` with a sentence.

### 3.26 Command lines (ctl)
`mars-core-ctl` (Rust, std only, fast start): `sub TOPIC…` (prints JSON lines), `call CMD [k=v…|JSON]`,
`snap TOPIC`, `topics`, plus the old command lines as subcommands so the shims become one line each:
`mars-vpn up|down|toggle|import|remove|killswitch|lan|auto|trust|untrust|status`,
`mars-power mode|limit|full-once`, `mars-media play-pause|next|previous`, `ring ID`, `snooze KIND
LABEL`, `emoji build-data FILE|update-kitchen`. `mars-shell-send` (C) stays for the front door.

---------------------------------------------------------------------------------------------------

## 4. What stays in the ui

### 4.1 By design
- All drawing, layout, layer-shell surfaces, per-monitor bars, frost, glass, blur, shadows.
- All motion: springs, Presence, Grow, Glide, marquees, the OSD pill's art and touch
  (drag, scroll, rubber band), the dictation pill's bars and ripple, the wave's easing and hills,
  the media backdrop, the lock-screen Now Bar's springs (in the locker).
- Hit testing, focus, keyboard navigation inside panels, pages, scroll positions, selection,
  hover, tooltips' display, detach of the media card, `panel_at` / `icon_span`, click-outside.
- Timers that only change what is on screen: the OSD's 1.5 s hold, captions fading, toast reflow
  animation (not toast expiry), "show 'Its window wasn't found' for 2.5 s" is core's text but the
  fade is ui's.
- The bar clock (local time, `%a %-d %b`, `%H:%M`, next-minute timer, resync on `session.resumed`)
  and numbers drawn while dragging (seek times, percentages).
- Things that need the ui's Wayland connection: xdg-activation tokens (passed to `notify.invoke`,
  `spawn.*`), reading the clipboard (calendar prefill, inbox paste), drag and drop, file chooser
  dialogs (portal; paths go to core), the icon theme, fonts.
- Media decoding for display: images, animated stickers, voice and video playback, call video from
  the pipes.

### 4.2 The rule for borderline cases
Put it in **core** if any of these is true:
1. It must still happen with no ui (a timer rings, a toast expires and closes a transient note).
2. Another program can observe the outcome (D-Bus signals and replies, files, processes,
   hardware, the network).
3. It interprets system data: error codes to words, device kinds, sort orders by signal or recency,
   text that depends on system state or the clock.
4. Both toolkits would otherwise need the same non-trivial rule (ranking, frecency, time parsing).

Keep it in the **ui** if it is about pixels, time on screen, input gestures, or a toolkit service
that needs a Wayland surface. A plain case-insensitive substring filter over text core supplied
(clipboard `haystack`, VPN places `search`) may stay in the ui.

When unsure: core. Moving code from core to the ui later is cheaper than keeping it twice.

---------------------------------------------------------------------------------------------------

## 5. Process model of core

### 5.1 Runtime
**tokio, `current_thread` runtime, plus tokio's blocking pool and a dedicated thread.**
- Idle: tokio blocks in `epoll_wait` with no timer armed, so an idle core does not wake. The
  blocking pool's threads exit after 10 s idle. Wake-ups: the watchdog (every 5 s), the stall detector (every 7.5 s) and the
  modules' own timers.
- Memory: one runtime thread; no per-module threads.
- Fits the needs: zbus 5 runs on tokio (feature `tokio`, as in mars-inbox), child processes
  (`tokio::process`), inotify / netlink / pidfd / evdev / acpid fds through `AsyncFd`, timers.
- One dedicated thread, for a library that paces its caller: ALSA's blocking writes (`clicks`, only
  while key sounds are on; dlopen, poll without a timeout). No GLib thread: audio and polkit are pure Rust.
- Rejected: a smaller executor (zbus's default async-io) because mars-inbox already settled on tokio
  and two runtimes in one binary cost more; threads per module because agents hold
  D-Bus replies for minutes and cancellation through threads is hard.
- Why one thread: deterministic order inside core, less memory, simpler debugging. zbus already
  requires `Send` futures, so switching to `multi_thread` with 2 workers is a one-line change if the
  stall detector (5.2) ever reports real stalls.

### 5.2 Module isolation
- Each module is a task run by a supervisor: `run(ctx) -> Result`. A panic (release keeps
  `panic = "unwind"`) or an error ends that task only; the supervisor logs it, sets
  `core.modules[id].status = "restarting"`, drops what the module owned (its bus connection, so its
  names and agents go; its children, which have `PR_SET_PDEATHSIG`), and restarts it after 1 s,
  doubling to 60 s. Its topics get a fresh snapshot with `ready: false` meanwhile.
- Modules never call each other directly while holding their own loop: they read other modules'
  state from the hub (a cached value, never blocking) and send commands through the hub; waiting for
  another module's reply happens in a spawned sub-task, so no cycle can deadlock.
- A hang in an `.await` (a lyrics fetch with no answer) is just a pending future: other modules run
  on. All network and subprocess calls have timeouts anyway.
- **No blocking calls on the loop thread.** Sysfs battery reads, file parsing over ~1 ms (iCal,
  the Kitchen list, lyric matching, image decode, thumbnails) go to the blocking pool.
- Stall detector: every module poll is wrapped to store (module id, start time) in atomics; a small
  thread that wakes every 7.5 s logs "module X has held the loop for N ms" when a poll
  runs longer than 1 s. On a real hang (about 15 s without a sign of life from the loop) core has
  systemd restart it.
- Per-module D-Bus connections for modules that own names or export objects (`notify`, `polkit`,
  `wifi`, `bluetooth`), so a module restart cleanly drops its names and agents. Plain proxies share
  one connection per bus.

### 5.3 Secrets
- Passwords, passphrases and PINs pass through core memory only: from `prompt.answer` (or
  `wifi.join_hidden`, `wifi.join_code`) to the helper or the D-Bus reply. Never in a topic, a reply, or a log line,
  save the `wifi.password` reply (a saved network's passphrase, after an admin's password; the
  command logger writes no replies).
  The command logger redacts any top-level `secret`, `password`, `old` or `new` argument of any
  verb, the `text` of `prompt.answer`, `hotspot.qr`, `wifi.join_code` and a sensitive `clipboard.copy`, and
  `inbox.call_method` args of `Password` and `SignIn` methods.
- Written to disk only here: `hotspot.json` (0600), the VPN import work dir in
  tmpfs (0700, removed after), the calendars file (0600). The calendar URLs never leave core.
- The hotspot password is in the `hotspot` topic because the panel shows it.
- Same-uid processes are trusted, as on the session bus; the socket's 0700 dir and the uid check
  keep other users out. Optional hygiene: check `/proc/PID/exe` of a client claiming role `ui`.

### 5.4 Logging
- stderr to the journal (`journalctl --user -u mars-core`), `env_logger`, filter
  `MARS_CORE_LOG` (default `info`). Targets per module (`mars_core::wifi`). Repeated errors are
  rate-limited ("iwd isn't running" once until it changes). Notification bodies, messages and
  clipboard contents are never logged above `debug`.
- `core.modules` shows status and the last error to the ui and to `mars-core-ctl snap core.modules`.

### 5.5 Units and children
- `mars-core.service`: `Type=notify`, `WatchdogSec=15` (core keeps it itself, so a sleep is no
  hang), `Restart=always`, `RestartSec=1`, `KillMode=process` (so `wl-copy`, apps and `systemd-run` children are not killed; core's own
  long-lived children die with it through `PR_SET_PDEATHSIG`), `PartOf=graphical-session.target`.
  It needs the session environment (WAYLAND_DISPLAY, HYPRLAND_INSTANCE_SIGNATURE) for its children
  only; core itself never connects to Wayland.
- `mars-ui.service`: `Restart=on-failure`, `Wants=` and `After=mars-core.service`. Neither it nor
  `mars-core.service` has a start limit: a crash is followed by a restart after 1 to 10 s, always.
- D-Bus activation for `org.freedesktop.Notifications` points at `mars-core.service`.

---------------------------------------------------------------------------------------------------

## 6. Separate daemons

| daemon | decision | reason |
|---|---|---|
| root helpers (`vpn-helper`, `vpn-killswitch`, `hotspot`, `galaxybook`, `sleep-hook`, `wifi-power-save`, udev rules) | keep as they are | They are the privilege boundary, already small, already reviewed, run as root with `python3 -I`. Porting them adds risk and no benefit to the shell. Core talks to them through systemctl via polkit rules, pkexec, files in `/run` and `/var/lib` |
| `mars-inbox@SERVICE` (Rust) | keep separate; core bridges | They carry unofficial client libraries, network sessions, `MemoryMax=256M`, exit codes 3/4 and one process per account; a panic there must not touch notifications or the polkit agent. Folding them in loses that. "Same protocol" would mean rewriting a working interface now; it can come later (each daemon could connect to core as a provider). The bridge keeps the ui on one protocol |
| `mars-dictate` (Python ML) | stays; core is its shell-side peer | By decision. Its datagrams to `mars-shell.sock` reach core unchanged; core answers its `hear` protocol for lyric auto-sync |
| mars-caret | stays outside | Not part of core; it is C and core uses its socket and plugin. (The lid and hotplug watcher that sat beside it is the arrangement module's now.) |

---------------------------------------------------------------------------------------------------

## 7. Tests

Unit tests sit beside the code. Integration tests in `daemon/tests` start `mars-core --profile
test` against fakes (`daemon/tests/standins` holds the fake daemons). `goldens/` holds fixed
expected outputs for the pure logic (goldens/CONTEXT.md). `README.md` ("Build and test", "From the
shell with nc") has the commands.

---------------------------------------------------------------------------------------------------

## 8. Running a dev core

### 8.1 A dev core next to the live shell
`mars-core --profile dev` (or `MARS_CORE_PROFILE=dev`):
- everything under `$XDG_RUNTIME_DIR/mars-dev/` (`core.sock`, `front.sock`, pictures, pidfile);
  `XDG_STATE_HOME` and `XDG_CACHE_HOME` pointed at a scratch copy of the user's files;
- **claims nothing**: no `org.freedesktop.Notifications` (`notify` serves
  `org.mars.DevNotifications` instead, for tests with `gdbus call --dest`), no polkit agent, no iwd
  agent or signal-level agent, no BlueZ agent, no discovery, no front door at the live path, no
  D-Bus activation;
- **observe mode** by default: modules read and publish but answer every command that would change
  the system with `err denied` (sysfs writes, EPP boost, systemctl, systemd-run, launching, typing,
  pasting, volume, Hyprland dispatches). `--allow audio,launcher` lifts it per module when the user
  is there;
- the inbox bridge shows the Demo daemon and calls only read-only methods on real accounts. The read side calls none of those either,
  only Properties.GetAll; and a dev or test core's XDG_STATE_HOME and XDG_CACHE_HOME are its own
  scratch dirs, a reader of the user's files (cliphist, the calendars' cache, vpn.json) asks for
  the user's through `options::user_dir`.

### 8.2 Needs the user present
Never unattended: **anything with PAM** (`polkit`, VPN import/remove through pkexec, setup's root
step). A cancelled or failed conversation counts toward faillock; three lock the account for 10 min,
the screen lock included. Also with the user present and a 10 s warning before anything disruptive:
Wi-Fi power/join/forget (network drops), Bluetooth pairing and power, VPN connect and kill switch,
the hotspot (root daemon, takes the Wi-Fi channel), power writes, session actions, volume and brightness (audible, visible), clipboard
paste and emoji typing (they type into the focused window), launcher activation (launches apps),
dictation (microphone), inbox actions on real accounts (they send real messages; use the Demo daemon),
taking over `org.freedesktop.Notifications`.
