# camera (INTERFACE 3.1g)

The Settings > Camera page's core half. The cameras are the system service
`mars-camera.service` (`src/mars-camera`, run as the `mars-camera` user): it owns every real
camera, gives each one its own v4l2loopback device and runs a `mars-camera-stream` for each
camera something reads. Core never starts or stops either; it keeps the picture choices, hands
them to the service and reports what the cameras are doing.

## The control socket

`/run/mars-camera/control` (under `MARS_SYSROOT` for tests), one connection per request: a
`watch` connection is held for snapshots (`off`, `selected` when there is a camera, a `camera`
line each, `end`) and notices; `set`, `select`, `on` and `off` each get their own connection and
one `ok` (`ok\t0|1`, the off value, for `on`/`off`) / `err\tWORDS` line.
- Every `off` line starts a new snapshot (it is always first), so one cut short never merges into
  the next.
- The service's runtime folder comes and goes with it, so `util::state_file_watch` watches for
  `/run/mars-camera` and the socket in it, also while connected (its inotify queue drained, so
  it can't overflow while nothing reads it). A missing socket is waited for on that watch alone,
  with no timer. A lost or refused connection (one closed before its first `end`: the service's
  seat check failing for an inactive session, its client cap) is tried again after 1 s, doubling
  to 5 s, or as soon as the socket changes; a snapshot resets the wait. The cap is low because a
  session that becomes active again is only noticed this way. A refused connection publishes
  nothing.
- An inotify error drops the watch (logged) instead of ending the module: it is built again at
  the next attempt, and while it can't be, attempts run on the timer alone.
- Lines are read as bytes and decoded lossily: a camera name that isn't UTF-8 never costs the
  connection.
- Requests run as tasks in a `JoinSet` (`requests.rs`) whose answers come back through the
  module's loop, so a service that is slow to answer (up to 2 s) never holds up commands,
  snapshots or sampling. One `set` per camera is in flight at a time; a change meanwhile sends
  the newest choice once that one is answered.

## Choices: settings.toml, pushed to the service

- settings.toml `[camera]` holds the shared presets (`[camera.presets."NAME"]`, `order`) and a
  table per camera, `[camera.cameras."KEY"]` (`preset`, `fps`, `mirror`, `effects`, `framing`,
  `[...values]`). A camera key can hold dots (a USB serial, a port path), so the per-camera table
  is written whole as one entry of `camera.cameras` (`Entry::Table`), never by a dotted table
  name.
- The service keeps its own copy per camera (`/var/lib/mars-camera/conf/KEY`) and applies it
  live; settings.toml stays the source. A camera's choices are sent whenever it shows in a
  snapshot it wasn't in before, on every (re)connection, and after each command that changes
  them; only a camera the service took them for counts as sent (a refused or failed `set` makes it
  unsent again, so the next snapshot sends it again), and a camera that leaves is forgotten. Core
  doesn't follow logind: a session that becomes active again is caught by the reconnection (the
  service refuses an inactive one, so at most 5 s late) or by that retry. A camera with no table is left at the service's defaults (effects on for the
  builtin camera and phones, Auto framing for the builtin camera alone).
- Mirror, Effects and Auto framing are the per-camera flags (`flag.rs`, the one list): one word
  each for the settings.toml key, the `set` field, the `camera.set` argument and the topic's
  `flags`; settings.toml's reader takes every boolean in a camera's table and leaves the meaning
  to `Flag`. Mirror has core's own default (off for every kind), so it is always written and
  always sent (`mirror=0|1`, as services before the flag list expect). Effects and Auto framing
  are the service's: with no choice they are neither written nor sent, and shown as the service's
  default for the camera's kind (Effects on for all but USB, Auto framing for the builtin alone);
  `Flag::unchosen` must follow the service's own.
- Whether Auto framing runs comes from the service: the 10th field of its `camera` line, the
  effective state (`on`, `off` (also while effects are off), `unavailable` while the stream
  can't load its face finder), absent from a service older than the field, which reads as
  `off`. The ui shows the choice (`flags`) and uses this only to disable the row or say why.
  A dev core sends nothing.
- Old settings move once (`old_settings.rs`): the flat `preset`, `fps`, `mirror`, `effects`,
  `[camera.values]` one camera had before tables become a camera's table (unless it has one) and
  go, in one write, as soon as a snapshot has a camera: the builtin one, else the selected one,
  else the first. A `selected` key stays until its camera shows in a snapshot and the service
  answers its `select` with `ok` (or already has it selected); only then is it removed, so a
  webcam unplugged at the update keeps the choice for when it comes back.
- A forgotten preset leaves every camera that had it chosen with `preset = ""`: no preset has
  that name, so the camera shows the preset its values match, else none (edited). Absent would
  read as `Natural`. `~/.config/mars/camera.conf`, which the old stream read,
  is no longer written (nor deleted).

## The selected camera

What Settings edits and the Inbox captures from is the service's (`selected` in its snapshot,
persisted there; its default is the builtin camera, else the first). `camera.select` sends
`select`; the state shows the new one as soon as the service took it, before its next snapshot.
`on`, `source`, the values and the preset in the state are its.

## The off notice

`notice\tblocked\tKEY` (an app opened a camera while the key has them off) becomes a
`notify.post` with one key, so repeats replace each other instead of piling up. Only an acting
core posts it (a dev core next to the real one would post it twice). With several cameras it
names the one opened.

## Power, only while on and followed

Nothing runs on a timer while the selected camera isn't live or nobody follows the `camera` topic
(`Hub::subscribed`: the Settings page or the Inbox's viewfinder). While both hold, every 2 s, the whole
package's watts from RAPL (`util::package_energy::read_once`, the same socket and zones as
Activity's meter) over the time between the two replies. It is the laptop's draw, not the
camera's share. The stream's CPU and memory aren't read: it runs as `mars-camera`, and that
user's `/proc` isn't readable from the session.

## Who uses each camera (`in_use.rs`, `util::viewers::UseBoard`)

The privacy indicator's camera half, topic `camera.in_use`, and each camera's `apps` in `camera`.
Looked up on every snapshot of the service in which a camera is read (and off isn't set), 400 ms
after a camera began to stream, and every 3 s while one streams (`use_watch.rs`): v4l2loopback
gives one reader at a time its frames and says only 0 or 1, so several apps share a camera through
PipeWire, whose apps come and go with no word from the service. A look runs as a task, one at a
time, so a slow `pw-dump` never holds up the module. No camera read, nothing runs.

- The service says how many read a camera and which processes hold a preview (VIEWERS,
  `SO_PEERCRED` pids). A preview by mars-ui (the MainPID of `mars-ui.service`) or by the
  Settings window core started (`settings.window`'s `pid`) lights nothing: the person is looking
  at it. Any other counts, since any program of theirs may ask for one.
- The rest read the loopback device. v4l2loopback says how many stream, never who, so every
  process with the device open is listed (`/proc/PID/fd`), named by its unit as the screen's
  viewers are (`util::viewers`), else by its program. One that only holds it open while another
  streams is listed too: over-telling, not under-telling.
- `pipewire` holds the device for apps that reach cameras through it; `pw-dump`'s links to the
  node with that `api.v4l2.path` name them.
- More streams than processes holding the device means a reader whose `/proc/PID/fd` can't be read (another
  user's, or one that made itself undumpable): it shows as "An app". Only a look 400 ms or
  more into the streaming says so, because a capture of core's own may end between the snapshot
  and the scan; the camera takes longer than that to give its first picture. A service older than VIEWERS counts mars-ui's
  previews as readers without saying so, and then nothing unnamed is shown.
- Core's own photo and clip processes (the clip's pid and every finishing capture's) are no app.
  By pid, not by being core's child: apps started through core's `spawn` are its children.
- An app that stops stays 3 s (`live` false), then is `recent`, as on the capture board.
- A program connecting to a stream's preview socket while the shell holds a preview open isn't
  seen: the socket takes any process of the same user. Nor is one that maps the loopback without
  streaming while only the shell holds a preview.

## Photos and clips (the Inbox's camera)

The ui shows the picture and holds the selected camera live through its own `preview`
connection to the service while its viewfinder is open; core only turns "now" into a file. Both
read the selected camera's loopback (`device`) as any app would, so the look and mirror are
already in the frames.
- `gst-launch-1.0`, one process per capture (the program is found on `PATH`; tests put a fake
  first). A photo is one buffer to JPEG (measured 54 ms for 1920x1080). A clip is H.264 on the
  GPU (`vapostproc` scales to 720p in VA memory, `vah264enc` 2.5 Mbit/s, a keyframe every 60
  frames, 2 s at 30 fps) with AAC (`fdkaacenc`, 96 kbit/s; x264, avenc_aac and voaacenc
  aren't installed) from `pulsesrc`, in MP4: about 20 MB a minute, as WhatsApp and Telegram
  take it.
- A clip ends by SIGINT: with `-e` that sends EOS and mp4mux writes the index (`faststart`).
  Any other ending leaves a file nothing plays, so a clip dropped or killed is deleted, never
  kept.
- A clip lives only while someone can end it. The ui drops it when its viewfinder closes. The
  service doesn't say who reads a camera, only how many (`readers`, the clip and the preview
  included), so core drops it when the camera goes off, stops being live or leaves, and, once
  the camera has shown more readers than the clip alone, when it falls back to the clip alone
  (the ui died). A clip that stops by itself is dropped and logged with gst's words.
- It records as `.Video ….mp4` and is renamed when kept, so a core that dies mid-clip (its
  children get SIGTERM) leaves a dot file that the next start of the module removes.
- `$XDG_CACHE_HOME/mars/camera/` (a dev or test core's scratch one), names a person
  recognises in a chat ("Photo 2026-11-21 01.30.12.jpg", " 2" on a clash). Before each capture,
  files there older than a day go: by then they were sent or abandoned.
- A photo (up to 5 s) and a kept clip's finish (up to 10 s) run as tasks of the module
  (`finishing.rs`) that answer the command when done, so snapshots, notices and other commands
  keep flowing meanwhile. Dropped with the module, they kill their gst (`kill_on_drop`).
- A failure's `msg` is gst's first `ERROR: from element …: WORDS`, else its last stderr line.
