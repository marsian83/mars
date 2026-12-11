# mars-camera

Every camera on the machine, each one the same for every app. Apps never open a real camera:
`mars-camerad`, running as the system user `mars-camera`, makes one v4l2loopback device per
camera (the built-in camera, each USB camera, each linked phone or tablet) and turns that
camera on only while an app or a preview reads its device, so the sensor, its light and its
processing are off the rest of the time. The real devices belong to the `mars-camera` group
(`root/etc/udev/rules.d/73-mars-camera.rules`), so an app running as the user can't read one
around it, and the camera key and the in-use count can't be faked from the session. With
nothing reading, it's one sleeping process of a few MB with no timers.

The Galaxy Book Pro (940XHA) has an OV02E10 sensor behind Lunar Lake's IPU7. The kernel's
staging driver captures the raw Bayer frames; turning them into a picture is the IPU7's
processing unit (psys), which needs Intel's driver and Intel's camera HAL. Without them,
libcamera does that work in software on the CPU, which leaves the picture grainy and
flat: no real denoising, no lens shading, no tone mapping. mars-camera uses Intel's path
where it can and libcamera where it can't.

## Pieces

- `main.c`, `cameras.c`, `streams.c`, `control.c`, `feed.c` → `mars-camerad`
  (mars-camera.service, a system unit; `/usr/lib/mars-camera/mars-camerad`):
  - `cameras.c` finds the cameras and keeps one loopback device each (below).
  - `streams.c` runs each camera's `mars-camera-stream` (below).
  - `control.c` serves `/run/mars-camera/control` (the session's socket), the camera key and
    each camera's settings file.
  - `feed.c` serves `/run/mars-camera/feed` (mars-link's socket).
- `stream.c`, `framer.c`, `framing.c`, `faces.c` → `mars-camera-stream`, one per live camera,
  run only by the daemon (it needs the fds below), from `/usr/lib/mars-camera/` beside it.
  `framing.c` (where the crop goes) and `faces.c` (the face finder) are Auto framing's (below).
  `mars-camera-stream --camera KEY --kind builtin|usb|link --conf PATH [--device /dev/videoN]
  [--preview PATH]`; bad arguments exit 2.
  - At start it runs a two-frame trial through `vapostproc` (a turn, then YUY2 in system
    memory) and `vacompositor`. Where that fails or takes past 3 s (no VA-API, NVIDIA without
    a VA driver, a VM's virgl), everything below that is drawn with VA-API is drawn on the
    processor instead, chosen once for the stream and logged: the turn is `videoflip` then
    `videoconvertscale` to I420 (a copy, which icamerasrc's frames need), the look
    `videobalance` (saturation, contrast, brightness; skin tone and sharpness have no
    equivalent and are left out, logged), YUY2 and the preview's halves `videoconvertscale`,
    the stack `compositor`, MJPEG `jpegdec`, a linked device's H.264 `avdec_h264` where
    installed, else `openh264dec`.
  - `--kind builtin`: Intel's `icamerasrc` where `/dev/ipu7-psys0` opens and the plugin
    loads, `libcamerasrc` otherwise. Only this stream gets Intel's stack in its environment
    (`LD_LIBRARY_PATH`, `GST_PLUGIN_PATH`, `CAMERA_CFG_PATH` under
    `/usr/lib/mars-camera/intel`, and a GStreamer registry of its own), set by the daemon. Noise reduction (`denoise.c`, below) works on each frame
    in place while it is still in ordinary memory; then it is copied onto the GPU
    (`vapostproc`, which also turns it): icamerasrc recycles its buffers without regard for a
    second holder, so its frames can't go to a `tee` directly ("unexpected item dequeued",
    then a data-flow error).
  - `--kind usb`: `v4l2src` on `--device`, at the largest mode of 24 fps or more up to
    1920x1080 (raw YUY2/NV12 first at equal size, else MJPEG decoded by `vajpegdec`, or
    `jpegdec`), written at the loopback's size. Effects off (the default): only converted to
    YUY2, no noise reduction, look or mirror. On: the built-in camera's path from the noise
    reduction on.
  - `--kind link`: a linked device's H.264, fed by the daemon: `appsrc` → `h264parse` →
    `vah264dec` → `vapostproc add-borders` into `capsfilter name=fitted` → `vapostproc
    name=turn` (the device's rotation and Mirror). `vapostproc` works out its borders from the
    size before its own turn, so one that does both stretches a phone held upright; here the
    borders are made first, into the loopback's size, or its sides swapped for a quarter turn,
    and the turn changes no shape. Square pixels are asked for (`pixel-aspect-ratio=1/1`): a
    scaler given only a size keeps the shape by making the pixels oblong, which nothing past
    it heeds, and adds no borders. The decoder runs with `compliance=flexible`: by default it
    holds frames back in case later ones belong before them (4 at 1080p level 4, 137 ms
    measured), and a device never sends them out of order. No noise reduction (the device's own processing runs first).
  - From there: the look (`vapostproc name=post`, the Look settings below; it also crops for
    Auto framing, below), then YUY2 at the loopback's size (`VIDIOC_G_FMT` on fd 3; the daemon set it) to the gate, and through it
    into the loopback device for apps;
  - the preview, `shmsink` at `--preview`: NV12 960×1080, the camera alone (top) over the
    camera with the look (bottom), stacked by `vacompositor`. Its two branches stay shut
    (valves) until a reader connects. The shmsink is `async=false`: with its branches shut it
    never prerolls, and the pipeline would stop after one frame. The stack's output caps carry
    the stream's frame rate and it starts at its first frame (`start-time-selection=first`):
    without a rate it divided by zero working out its latency and the stream died as the
    first viewer connected. The preview can't end the stream: each branch's tee pad hands its
    frames on itself (a pad probe) and answers the tee OK whatever comes back, and a failure
    there or an error from any element past it shuts both valves for good, logged once, while
    apps keep their picture. Its shared memory gets the
    preview folder's default access list (below), set by the stream on its own fds.
  - The shmsink listens in a private folder (`g_dir_make_tmp`, in the service's own `/tmp`);
    the stream itself listens at `--preview` and gives each viewer its own connection to the
    shmsink, passing the bytes both ways. shmsink treats some failures of one connection as
    its own end: a viewer gone before it was sent the shared memory's name stops it accepting
    anyone (an element error), an acknowledgement of a frame not sent to it aborts the
    process, and a viewer that never reads holds every frame until the shared memory is full
    and the preview stops for everyone. So the stream closes its side of a pair only once
    the shmsink's greeting (the shared memory's name) has come through, passes on only
    acknowledgements of frames sent to that viewer and not yet acknowledged, and lets go
    (closes) a viewer holding 16 frames or one 16 frames old. A viewer that goes or is let go
    is a shmsink client that left, nothing more; a few frames each, every viewer within the
    last 16, stay well under the shared memory's 64 MB.
  - Exposure is metered at the middle of the frame, where a face sits at a laptop
    (`blc-area-mode=on` with an `ae-region`; the HAL uses only the region's centre, and only
    with backlight compensation on). Without it a bright window behind you set the exposure
    and the face went dark.
  - `awb-shift-r/g/b` look like the way to warm the picture but change nothing: the HAL
    scales the AWB result's `accurate_*_per_g`, and the ISP doesn't follow them (measured
    2026-11-19). An assumed colour temperature (`cct_range`) does: 2500 K → R/B 0.85,
    auto 1.33, 5500 K → 2.06 in a warm-lit room. Changing it live takes a second or two to
    settle.
  - The sensor is mounted upside down, and libcamera leaves its flip bits set, which
    reorders the Bayer pattern under the HAL (the picture goes magenta): the stream clears
    them and turns the picture on the GPU instead.
- `intel.sh`: builds Intel's userspace from pinned commits (ipu7-camera-bins, ipu7-camera-hal,
  icamerasrc) into `~/.local/opt/mars-camera`; `root/apply.sh` copies it to
  `/usr/lib/mars-camera/intel/`. setup.sh runs it detached on IPU7 machines.
- `kernel/`: the drivers (psys, ipu-bridge, ov02e10), a repo of their own
  ([mars-camera-dkms](https://github.com/marsian83/mars-camera-dkms), GPL-2.0) checked out
  here as a submodule by setup.sh on IPU7 machines. One DKMS package, `mars-camera`, built by
  root/apply.sh for kernels matching its `BUILD_EXCLUSIVE_KERNEL` (7.3 now). On a kernel
  outside the pattern the package doesn't build, the stock modules load, and the camera runs
  on libcamera. Its README explains each driver and patch. Change it in its own repo, then
  move the submodule here to the new commit.

setup.sh runs `make` (both binaries into `build/`, built with stack protection, `_FORTIFY_SOURCE=3`,
PIE and full RELRO) and `face-model.sh` (Auto framing's face finder into `build/` as
`face-finder.onnx`, at the commit and sha256 `face-model` pins); `root/apply.sh` installs them into
`/usr/lib/mars-camera/` in its password prompt (`make install PREFIX=/usr DESTDIR=...` puts the same files under
`$(PREFIX)/lib` for a package; the face finder only when its sha256 is the pinned
one, mode 644, restarting the streams so they read it; a finder left under another name by an
earlier pin goes), with the unit, the sysusers entry, the udev rule and `v4l2loopback` loaded at boot with
no devices. It installs only plain files the owner owns (no links), read as the owner, and
copies Intel's stack again when its stamp (`.built` and a list of the folder's files, kept in
`/usr/lib/mars-camera/.intel-stamp`) changes.

## Cameras

- **Built-in**: one, where the IPU7 driver is loaded (`/sys/module/intel_ipu7`) and its
  sensor's sub-device is there. The IPU7's own ISYS capture nodes are never cameras. The
  stream picks Intel's HAL or libcamera. The psys device may come later than the service,
  whose device list (`DeviceAllow=char-psys`) is fixed when it starts: when the built-in
  camera is wanted and psys refuses to open (`EPERM`) though it was made after the daemon
  started, the daemon exits to be started again (exit 1, `Restart=on-failure`).
- **USB**: every non-virtual video4linux node whose USB interface `uvcvideo` drives and whose
  device caps say `VIDEO_CAPTURE` (metadata nodes are skipped); one camera per USB device.
  A device with several (a colour camera and an IR one) gives the node that offers YUYV,
  NV12 or MJPEG (an IR node offers greys), then the lowest `bInterfaceNumber`, then the
  lowest `index`. Found through udev, plugged and unplugged live.
- **Not served**: other video devices (an IPU6 or other MIPI camera, a PCIe capture card, a TV
  tuner, a USB device not driven by `uvcvideo`) are neither cameras here nor taken from the
  seat user by the udev rule; apps open them as before, around the camera key.
- **Linked**: each device mars-link offers on the feed socket, at most 4.

Each camera has an id (`KEY` in the sockets and files below; not to be confused with the camera
key, the switch), readable and never hashed, from the device rather than `/dev/videoN`:

| camera | id |
|---|---|
| built-in | `acpi:` + the sensor's ACPI device, e.g. `acpi:OVTI02E1:00` |
| USB with a serial no other connected camera shares | `usb:VVVV:PPPP:SERIAL` (serial bytes outside `A-Za-z0-9._-` as `%XX`) |
| other USB | `usb:VVVV:PPPP@` + its `ID_PATH` (the port) |
| linked | `link:` + mars-link's device key |

A USB camera keeps the id it got when it was found: a second one with the same serial,
plugged in later, takes the port form.

### One loopback device per camera

The daemon adds each camera's device through `/dev/v4l2loopback` (`V4L2LOOPBACK_CTL_ADD`;
the module loads with `devices=0`), named after the camera: the USB product name, "Built-in
Camera", or "Linked: " and the linked device's name
("Linked: Camera" if it sends none), cut to 31 bytes on a character boundary; a second camera
of the same name gets " 2". A linked device chooses its own name, so the daemon puts the mark
in front itself: no linked camera can pass for the built-in one or a USB camera, in apps'
lists, in Settings or to a rule matching the device's name. Names from devices (USB strings,
mars-link offers) are made valid UTF-8 first (bad bytes become U+FFFD), control characters and
other blanks become one space (trimmed at the ends), and what renders as nothing or moves text
around is dropped: format and direction characters (U+202E and the like), zero-width
characters (a zero-width joiner stays only between emoji), variation selectors other than
emoji's, tags, private-use code points and noncharacters, and combining marks past two in a
row (`plain_name` in `cameras.c`). Up to 16 apps open a device at once (`max_openers`). A device the daemon
made but then can't open is removed again (or, while an app holds it, retried every 2 s). All caps are announced (`exclusive_caps=0`), so apps see a camera
while it is off. The daemon keeps each device open for writing with a black frame and its
format set: 1920×1080 YUY2, or a USB camera's size, picked once when it is found (only
YUYV/NV12/MJPEG modes at 23.9 fps or more count, the largest up to 1920×1080 wins, at equal
size YUYV, then NV12, then MJPEG; if none reaches 24 fps the fastest mode wins;
`pick_size` in `cameras.c`). It waits for v4l2loopback's client-usage event (an app started
or stopped streaming).

- A camera that goes (unplugged, unlinked) keeps its device while apps still stream from it,
  with black frames ten a second; the device is removed once they stop, retried every 2 s
  while an app still holds it open. The same camera coming back gets it again, with its
  restart count (below) started again.
- A linked device offered again under a new name gets that name in the snapshot (unique as
  above); its device keeps the name it was made with until the camera gets a new one.
- Devices outlive the daemon: `/var/lib/mars-camera/loopbacks` lists them (number, name, key;
  one the daemon couldn't open or remove yet included) with the boot id. A new run takes back the ones whose name still matches for the same
  key (a linked camera's only if its name starts with "Linked: "), so a restart (an update) doesn't move an app's camera, and removes the rest; devices
  other software made (OBS's) are never touched.

### Streams

Per camera: an app reading its device, or a preview, starts its `mars-camera-stream`;
1.5 s after the last one stops it ends: the daemon shuts its gate (`c` on fd 5) and sends
SIGTERM, and a stream still there 1.5 s later is killed (SIGKILL). A stream that fails is
started again while someone still wants it, after 2 s, doubling up to 60 s for each failure in
a row (a stream that can't be started at all, its pipes or fork failing, counts as one); one
that ran 30 s or more starts the count again, as does switching the camera back on. While it waits the camera shows ENGINE `failed`. One that was ending when a reader came
back, or that left to restart (exit 75: a new `fps`, a USB camera's `effects`), starts again
at once. When the daemon stops it does the same for every stream (gate, SIGTERM, SIGKILL after
1.5 s) and doesn't wait longer.

The stream gets the loopback device as fd 3, but writes to it only through its gate: a
mutex-guarded flag around the write in the output's `fakesink` handoff. It starts shut and
says `ready <engine>` (`intel`, `libcamera`, `v4l2`, `remote`) on fd 4 for each frame that
waits there; the daemon opens it (`o` on fd 5). A stream whose gate shuts (SIGTERM, or
leaving to restart) copies the frame it last wrote into a memfd (fd 6, the loopback's frame
size) and says `held` (or `shut`). While no gate is open and an app streams, the daemon
rewrites that frame 30 times a second, so an `fps` change shows the last frame for the ~1-2 s
the camera takes to start, not black; black, ten a second, only before the first frame (the
copy is dropped when the last reader stops, so a new call never opens on an old picture), and
while the camera key has it off. While a stream's own input stalls (a device's frames stop),
the stream rewrites its last frame itself every 50 ms.

A linked camera's stream gets the units over a pipe (fd 7): u32 LE length, then the feed's
frame payload after its key (flags, rotation, capture time, access unit). Its end is
non-blocking; a unit that doesn't fit is dropped and the next keyframe asked for, and what was
left of a unit is dropped when the pipe fails (the stream gone) instead of waiting on it.

## The camera key

`/var/lib/mars-camera/off` present means off, through reboots, until the key or Settings
turns it back on. While off no stream runs for any camera: a running one is ended at once,
and apps still streaming get black frames, ten a second, so a call carries on with a black
picture instead of a frozen one. `/run/mars-camera/switched-off` is there while it is off, for
a program that only wants to know (the Inbox in a call). An app starting to read any camera while off sends
`notice blocked` (once per reader arriving) so the session can say "Camera is off". Switching
off shuts each running stream's gate at once, before its SIGTERM. `on` is open to any program
running as the seat user, as `off` is: the switch keeps apps out while it's off, not a program
that turns it back on.

## The control socket

`/run/mars-camera/control`, `AF_UNIX` stream, mode 0666; on every connection the daemon checks
`SO_PEERCRED`: root, or a user with an active session on seat0 (`sd_uid_is_on_seat`), else it
closes at once. The daemon follows logind (`sd_login_monitor`): when a connected user no longer
has the seat (a user switch, a logout), their connections close, the feed's too, and a camera
they were previewing starts its stream again (see the preview) so their shmsink connection
ends with it. That is all a seat change does: an app that opened a loopback device before the
switch keeps reading it, since the kernel doesn't take back open fds. At
most 32 connections, 12 per user (root has no cap; a 13th closes that user's oldest pending,
then watching, then previewing connection), lines of at most 1 KiB, and a client that doesn't read
(256 KiB queued) is dropped, never waited for; once the daemon has its last answer queued for
a connection it closes, it stops reading it (`SHUT_RD`). A connection that isn't a `watch` or a
live preview closes after its answer, or after 5 s if it has sent no request by then. Lines end
in `\n`, fields are separated by TAB.

| request | answer |
|---|---|
| `watch` | the snapshot now and after every change, `notice` lines between, until the client closes |
| `state` | one snapshot, then the daemon closes |
| `off`, `on`, `toggle` | `ok\t0\|1`, the switch after the change (1 off); `err` if it couldn't be turned on |
| `select\tKEY` | `ok`, or `err\t...` for a camera not shown; kept in `/var/lib/mars-camera/selected` |
| `set\tKEY\tname=value\t...` | `ok`, or `err\tmessage` and nothing written |
| `preview\tKEY` | `preview\tPATH` once the stream's preview socket is there (`err\t...` for an unknown camera or one without a preview folder, and the connection closes; `err` when the camera goes, and the connection closes) |

```
off	0|1
selected	KEY
camera	KEY	KIND	NAME	/dev/videoN	LIVE	READERS	EFFECTS	ENGINE	FRAMING	VIEWERS
end
```

`selected` is the camera Settings edits and the Inbox uses (`/run/mars-camera/selected` is a link
to its device, for a program that wants only that one): the one chosen with
`select` while it is shown, else the built-in camera, else the first; no line with no camera.
One `camera` line per present camera: KIND `builtin|usb|link`, NAME its device's name (unique,
" 2" and so on), LIVE 1 while its stream runs, READERS the apps streaming from its device
(v4l2loopback's client-usage count) plus previews, EFFECTS 0|1, ENGINE `intel|libcamera|v4l2|remote` while
live, `failed` while a failed stream waits to start again, else `none`. FRAMING is what Auto
framing does, not what was chosen: `off` while the camera's `effects` is off, `unavailable` while
its stream said it can't run (`framing unavailable` on fd 4: no face finder, no onnxruntime, no
VA-API, or the finder failed; forgotten when the stream starts again), else `on` or `off` as
`framing` is set. Settings shows the choice from its own settings and uses this only to grey the
row. VIEWERS are the process ids (`SO_PEERCRED`, when they connected; with commas, empty for
none) holding a preview, one per preview counted in READERS: the session tells its shell's own
preview from any other program's by them. Notices: `notice\tblocked\tKEY`,
`notice\ton`, `notice\toff`.

### Settings

`set` writes `/var/lib/mars-camera/conf/KEY` (the key with bytes outside `A-Za-z0-9._:@-`, and
a leading `.`, as `%XX`; a name that would pass 250 bytes, so that `.NAME.new` beside it still
fits in 255, is cut and ends in `#` and a 64-bit FNV-1a hash of the key), `key = value` per line, by rename, holding only the values that differ
from the defaults (no file at all when none do); the camera's stream gets the path as `--conf`
and applies changes at once (a removed file too), except `fps` (and `effects`, and `framing` where
Auto framing can run, on a USB camera, which change the mode it captures), which restart it as above. Names and ranges are checked against the table below
(`settings` in `camera.h`, which both programs read) before anything is written; `effects` is
0|1, by default 1 for the built-in camera and linked devices, 0 for USB; `framing` (Auto
framing) is 1 only for the built-in camera, the one that can't be aimed. Effects off sets every picture setting to neutral and Auto framing off (the sensor's turn and a phone's rotation stay). Missing keys
are neutral. A camera's file is touched whenever the camera is found; a linked device's file
unseen for 30 days goes (at start and when a new linked camera comes), and past 64 of them
the oldest go.

### The preview

Each camera has a folder `/run/mars-camera/preview/N/` (`/run/mars-camera/preview` is 0711);
its stream always gets `--preview /run/mars-camera/preview/N/socket`, the same path for the
camera's life, shared by every viewer. `preview\tKEY` counts as a reader (the camera starts
and stays live) until that connection closes. The folder, the socket and the stream's shared
memory (`/dev/shm/shmpipe.<stream pid>.*`) get an access list naming the uid of each viewer
connected now, and nobody else: the folder's own and default lists are set by the daemon
before the stream starts; the stream copies the folder's default list onto its shared memory
through its own fds (`/proc/self/fd`) once its pipeline runs, then says `preview` on fd 4, and
the daemon sets the socket's list and tells the viewers its path. When a viewer comes or goes
the daemon sets the folder's and the socket's lists again and sends `s` on fd 5, and the
stream copies the list onto its shared memory again. Each new stream of the camera is told to
its viewers again (same path). An access list doesn't end a connection or a mapping already
made, so when a uid that the running stream has let in stops viewing, the daemon ends it:
- While it has the seat and nobody else is viewing, the daemon sends `h` on fd 5 and the stream
  hangs up on its viewers, so no frame reaches the shared memory any more. The stream runs on:
  apps on the camera see no break. The uid still counts as let in, since it may keep the memory
  mapped.
- Once it has left the seat, or while another uid is viewing, the daemon starts the stream again
  (gate, SIGTERM, started at once while someone still wants it): the old shared memory and
  shmsink go with it.

A uid with another preview of that camera still open is not a uid that left. The preview's
two branches pass frames only while a viewer is connected to the shmsink and the stream's gate
is open: shutting the gate (the camera switched off, the stream ending) stops the preview at
once, and a viewer connecting while it is shut doesn't open them.

## The feed socket

`/run/mars-camera/feed`, mode 0666, the same peer check; the mars-link daemon connects (one at
a time: a new connection replaces the old). Each message: u32 LE length (type byte +
payload), u8 type, payload; over 16 MiB or 0 closes the feed. The daemon reads once per wake
and handles the whole messages that read completed (the buffer shrinks back once a big one is
done); what it sends waits in a queue when the socket is full (over 64 KiB unread closes the
feed), so a message never goes out cut.

| type | way | payload |
|---|---|---|
| 1 offer | link → daemon | utf-8 `key\tname\tlenses`: the camera `link:key` appears with its own device (not past 4 present linked cameras; a key that isn't valid UTF-8 or holds a control, blank other than a space, or invisible character is ignored); offered again, its name changes |
| 2 gone | link → daemon | utf-8 key |
| 4 frame | link → daemon | u16 LE key length, the key, u8 flags (bit 0 keyframe), u16 LE rotation, u64 LE capture µs, one access unit |
| 5 want | daemon → link | u8 on/off, utf-8 key: on while the camera's stream runs (readers, previews, the grace) |
| 6 keyframe | daemon → link | utf-8 key |

3 (use) and 7 (state) are gone: there is no source to choose. When the feed closes, every
linked camera goes. With nobody reading, the socket is a sleeping fd.

## Picture settings

The keys of each camera's settings file (above). "camera" rows are the built-in camera's.

| key | range | neutral | runs on | |
|---|---|---|---|---|
| `fps` | 5–30 | 30 | camera | lower lets each frame expose longer: less grain in dim light (not yet, see the frame rate below) |
| `exposure` | -3–3 | 0 | camera | icamerasrc `ev` (whole steps) |
| `shadows` | -100–100 | 0 | camera | icamerasrc `wdr-level` 0–200 |
| `warmth` | -100–100 | 0 | camera | 0: auto white balance; else `awb-mode=cct_range` around 4000 K + 15 K per step (Settings offers -100 cool, 50 warm, 100 extra warm) |
| `mirror` | 0–1 | 0 | stream | flips left to right (the turn the picture takes anyway), live |
| `framing` | 0–1 | 1 (linked and USB 0) | stream | Auto framing (below), live (a USB camera restarts) |
| `saturation` | 0–200 | 100 | look | |
| `contrast` | 50–150 | 100 | look | |
| `brightness` | -50–50 | 0 | look | |
| `skin` | 0–100 | 0 | look | `skin-tone` 3 (off) to 9 |
| `denoise` | 0–100 | 0 | stream | `denoise.c` on the CPU, before the split; 100 is full strength |
| `sharpness` | -100–100 | 0 | look | `sharpen`: 44 is off, 0 softest, 64 sharpest |

"camera" settings are Intel's (they do nothing on the libcamera path) and show on both
halves of Settings' before/after, as does `denoise`; "look" settings run on the GPU (on the
processor without VA-API, brightness scaled to `videobalance`'s range, skin and sharpness
left out) and show only on its right half. Measured (2026-11-19): the look adds no processor time you can
measure.

## Noise reduction

`denoise.c` is a motion-adaptive temporal filter (the algorithm follows [aurora-silicon/camera-denoise](https://github.com/aurora-silicon/camera-denoise)'s
CPU backend, written anew). Each pixel keeps a running mean of up to 8 frames; two motion
tests (the 3x3 sum of |frame − history|, and |5x5 sum of the signed difference|, which
catches a dark thing moving over a dark background) restart it where something moves, so
motion doesn't smear. Where the running mean is young, an edge-clipped 3x3 mean does the
work instead; chroma follows the luma's motion and gets two wider clipped passes, since
low-light colour noise is blotchy. Thresholds follow a noise level measured every frame
(the median |frame − history| over a 16x9 grid of blocks), so it follows the sensor gain.

- The seam down the middle at high gain (columns ~955–964: the frame is read or processed in
  two halves that differ by ~1.7 levels in the dark) is measured from the history every 8th
  frame: per column, the median over rows of the column minus its ±12-column mean. Real
  content varies from row to row and its median is ~0; the seam is the same in every row.
  Offsets under half a level are left alone (else every column gets a little noise), over 6
  are content; at most 4 are taken off. Measured: ±1.7 → mostly ±0.6.
- Specks that remain are the filter's: noise that looks like motion restarts a pixel's mean
  (a lone-pixel clamp on the input changed nothing, so they aren't hot pixels).
- Measured on 60 frames of the dark room at full gain: frame-to-frame luma noise 8.6 → 1.0,
  chroma 4.4 → 1.1. A still scene; motion is the part to judge by eye.
- About 6 ms a 1080p frame on one core, built `-O3 -march=x86-64-v3` (the loops are written so
  GCC vectorizes them: `restrict` rows in helpers, min/max not branches, a float reciprocal
  for 1/(age+1)). Without AVX2 it was ~25 ms. Only `denoise.c` is built for x86-64-v3, so one
  build runs everywhere: on a processor without it (`__builtin_cpu_supports`) mars-camera-stream
  makes no denoiser, and `denoise` does nothing.
- Running it on the GPU's copy instead (VA → system memory and back) cost ~7 ms more a frame
  in the download alone: VA's mapped memory is slow for the CPU to read.

## Auto framing

A crop that follows the people in view, after the look, for any kind of camera with effects
on, drawn with VA-API. Apps get it, and so does the preview's half with the look; the half
without it shows the whole picture, which is also what the face finder looks at. On the
processor path it's unavailable: `videocrop` there changes its caps on every frame of a move,
and the stream renegotiates each time, so a glide stutters.

- Room: the stream works on the picture at the size it captured, up to twice the loopback's
  (`FRAMING_ROOM_MOST`), and the crop is scaled to the loopback's size, so it zooms without
  upscaling up to capture/output. A USB camera with Auto framing on (and VA-API) captures at
  its largest mode that keeps the frame rate, up to twice the loopback's size (past the
  loopback's size only NV12, or MJPEG where `vajpegdec` decodes it: no mode that needs a CPU
  conversion); the built-in camera (1920x1080 into
  1920x1080) and a phone have no room, so there the crop upscales, never past 1.3x
  (`FRAMING_LEAST_ZOOM`). It zooms in at 1.3x or more, and once in, goes back to the whole
  picture only when under 1.15x is wanted (`FRAMING_LEAVE_ZOOM`), so a face sitting at the edge
  of 1.3x doesn't make it pump.
  At a laptop's distance a face is too tall for 1.3x with that room, and the whole picture has
  no slack to pan in, so one far enough off centre that centring it takes 1.3x is framed at 1.3x
  with tighter room (`TIGHT_*`), and stays so until it comes too close for 1.15x.
- Cropping: the stream puts a `GstVideoCropMeta` on each frame going into `post`
  (`disable-passthrough=true`; a crop already on the frame is narrowed, not replaced), which
  crops and scales in the pass the look already takes. `framing_crop` is where the crop lands:
  even sizes, always inside the frame.
- The face finder: YuNet (opencv_zoo, 232 KB, installed as
  `/usr/lib/mars-camera/face-finder.onnx` whatever `face-model` pins) through onnxruntime
  (packages.txt `onnxruntime-cpu`, loaded with `dlopen` once, the first time Auto framing is
  switched on; its session opens then and closes when it's switched off, so a stream with it off
  holds no session). Its input is fixed at 640x640 in the
  file; `faces.c` rewrites the two sizes in memory (same varint length) to the thumbnail's,
  rounded up to a multiple of 32 (320x192 for 16:9): ~4 ms a look on one thread, where
  640x640 took ~23 ms. One intra-op thread, no spinning. Faces score
  sqrt(cls·obj) ≥ 0.6, overlaps over 0.3 IoU go.
- The thumbnail: a branch off the `camera` tee (`valve name=sight_gate`, a leaky one-frame
  queue, scaled to 320 wide NV12, `appsink name=sight drop=true max-buffers=1`). The valve opens
  only while the finder thread waits for a frame (`gst_app_sink_try_pull_sample`, up to 1 s,
  after dropping any older one), so the branch costs nothing between looks; each sample carries
  its caps. It is fenced at its tee pad the way the preview's branches are, so a failure in it
  never reaches the `camera` tee. Its errors, and the finder's, make Auto framing unavailable for the stream's life
  (logged once, `framing unavailable` on fd 4, the crop goes back to the whole picture), never
  stop the stream.
- When: every 0.5 s, every 0.25 s while moving or while the people framed are missing. The
  finder runs off the streaming thread; the video path only reads where the crop is now.
- How it moves (`framing.c`, checked by `make test`): a face counts after 1 s in view; one
  that leaves is kept 2 s; faces under 40% of the tallest one's height are background. The
  target is the union of the faces counted, plus a face width beside, 0.6 face heights above
  and 1.4 below. Nothing moves while the faces stay inside the middle 70% of the crop and the
  zoom wanted is within 1.2x; a move needs two looks in a row that agree. Pan eases over
  1–1.5 s by distance, zoom 1.3 times as long, both capped in speed and never past the target
  (cubic Hermite from where the crop is shown). A new move keeps the speed it had: ahead, up to
  3 times the new move's average so it stays monotone; turned around, as much as keeps it short
  of the move it left (halved until it fits), so it slows and turns instead of stopping dead.
  With nobody for 3 s it drifts back to the whole picture three times slower.
- Without the model or VA-API the stream says `framing unavailable` at start, logs why, and
  builds no framing parts (a USB camera captures as with Auto framing off and doesn't restart
  when it's switched); without onnxruntime it says so when Auto framing is first switched on.

## The frame rate the sensor really runs at

icamerasrc delivers ~40.7 fps whatever `fps` asks for (frame durations 24.6 ms, every frame
distinct). The mainline ov02e10 driver writes VBLANK as the frame length to page 1 register
0x35, which the sensor doesn't take (setting vblank to 6000 mid-stream changed nothing);
Intel's out-of-tree driver writes it to the dummy-line register 0x05 instead. Unpatched, `fps`
doesn't slow the sensor, and the longest exposure is ~24 ms: in dim light AE runs out of
exposure and raises gain sooner than it would at 15 fps.

`kernel/patches/sensor-ov02e10-frame-length.patch` writes the frame length as dummy lines
(0x05), as Intel's driver does; the DKMS package installs it. Unverified: whether `fps` now slows the
sensor (the driver's line-time model is off: 2244 lines take 24.6 ms, not 33.3).

## Known limits

- READERS, and whether a camera starts at all, come from v4l2loopback's client-usage event,
  which counts apps that stream (`VIDIOC_STREAMON`). An app that reads with `read()` I/O
  instead isn't seen: its camera doesn't start for it and it gets black frames.
- An fd opened on a loopback device before a user switch keeps working for that app: the
  kernel doesn't revoke open fds, and the daemon only restarts the streams the leaving user
  was previewing so their previews end.

## Checking it

```
journalctl -u mars-camera -f              cameras found, loopback devices, each stream's pipeline
printf 'state\n' | socat - UNIX-CONNECT:/run/mars-camera/control
v4l2-ctl --list-devices                   one entry per camera
ffmpeg -f v4l2 -i /dev/videoN -frames:v 1 x.png
dkms status mars-camera
make -C src/mars-camera test              Auto framing's motion and face-finder checks
~/.cache/mars/camera-install.log          intel.sh's last build
```

Hibernate leaves the IPU's firmware unable to boot until a reboot ("FW authentication failed
-110"); after one, the stream fails until then.
