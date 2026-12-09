# mars-capture

Tells the shell which process starts and stops capturing the screen, so the privacy indicator
on the bar can name it, and stops a capture when asked.

## The guarantee

Every client that reads the screen's pixels through the compositor shows up while it does,
named after its app. In Hyprland 0.57 wlr-screencopy (OBS, grim, wf-recorder,
xdg-desktop-portal-hyprland for every app that shares through the portal),
hyprland-toplevel-export and ext-image-copy-capture all go through one
`Screenshare::CScreenshareSession`, which this plugin watches. It hooks no function: it listens
to Hyprland's `screenshare.state` event and compares the manager's sessions with the ones it
has announced.

What it can't see, as it is:
- Code already running unsandboxed as the user can drive Hyprland's control socket (unload this
  plugin, run Lua), ask Mars's core for a screenshot (which then shows Mars's own notification),
  pick its own unit name (and so the name it shows under), or rewrite the user's own files,
  Mars's included. A sandboxed app (flatpak, mars-box) reaches none of them. What it can't do is
  hide by name: only the processes core started, and mars-ui's own, capture unseen.
- X11 apps under XWayland can read other X11 windows without the compositor.
- Root, and DRM master with CAP_SYS_ADMIN (kmsgrab), read the framebuffer directly.
- Unloaded or broken, the shell still lights the indicator from Hyprland's own `screencastv2`
  event, naming no app.

## When a capture is live

Hyprland calls a session shared from a frame it copied until 0.5 s after its last one. A
recorder on a still screen gets no frame until something redraws, so by that rule it would
flicker off while it still records. Here a capture is live while it shares or has a frame with a
buffer waiting in the manager's pending frames; while one only waits, a check runs every second
until the client lets go (none runs while nothing captures). Sessions outlive their clients
(Hyprland keeps a wlr-screencopy session per client and output), so the session itself is never
the measure.

## socket2 and Lua

- `marscapture>>start,ID,PID,STARTED,PARENT,KIND,TARGET`: KIND is `monitor`, `window`, `region`
  or `workspace`; TARGET the output name, window title or workspace name, newlines made spaces,
  last because it may hold commas. PID is the process that holds the Wayland connection, with
  its start time (`/proc/PID/stat` field 22) and parent pid, read through the socket's
  `SO_PEERPIDFD` and checked alive after the read. SO_PEERCRED alone would name whoever
  connected even after it exited and its pid went to another process; then (or when the kernel
  has no SO_PEERPIDFD) all three are 0 and the shell shows "An app".
- `marscapture>>stop,ID`, and `marscapture>>gone` when the plugin unloads or turns itself off.
- `hl.plugin.mars_capture.list()`: one `start,...` line per live capture.
- `hl.plugin.mars_capture.stop(ID)`: ends that session (true if it was live). The client is told
  the capture failed.

socket2 lines can't be forged into this name by others: Hyprland's `custom>>` events carry their
own name, and every event's newlines are made spaces before it is sent.

## When something goes wrong

The event handler, the waiting check and `stop` run inside a guard. An error turns the plugin
off, posts `gone` (the shell falls back to Hyprland's own event) and shows a notification.

Build: `make` (installs with `make install`; `mars-hypr-plugins` builds it from setup.sh and
after every Hyprland update). Loaded by `hypr/.config/hypr/mars-capture.lua`.
