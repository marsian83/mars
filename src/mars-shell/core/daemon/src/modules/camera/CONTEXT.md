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
  table per camera, `[camera.cameras."KEY"]` (`preset`, `fps`, `mirror`, `effects`,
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
  builtin camera and phones, off for USB). A dev core sends nothing.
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

## Who else uses each camera

A process uses a camera when one of its `/proc/PID/fd` links points at that camera's `device`.
Programs whose `comm` starts with `mars-camera` are the service's (`comm` is cut at 15 bytes).
A browser reads the camera from a child process with an unhelpful name, so the holder's
ancestors are matched against Hyprland's window pids, and a window is named by its class's
desktop entry. Rescanned on every snapshot and every sample, only while the topic is followed
(`apps` is empty otherwise); Hyprland is asked only when someone holds a device.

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
- A capture reads the loopback, so it would show in its camera's `apps`: the running clip's pid
  and every finishing capture's are left out. By pid, not by being core's child or descendant:
  apps started through core's `spawn` are its children (`util::app_scope` keeps the parent).
- A failure's `msg` is gst's first `ERROR: from element …: WORDS`, else its last stderr line.
