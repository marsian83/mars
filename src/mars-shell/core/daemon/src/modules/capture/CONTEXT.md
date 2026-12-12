# capture: who is using the screen

The privacy indicator's data (topic `capture`, INTERFACE 3.17a). What Hyprland, its plugin and
PipeWire can and cannot say is here; the guarantee and its limits are in
`src/hypr/plugins/mars-capture/README.md`.

## Where captures come from

- With the mars-capture plugin loaded, `marscapture>>start,ID,PID,STARTED,PARENT,KIND,TARGET`
  and `stop,ID` on socket2 are the truth: every wlr-screencopy, toplevel-export and
  ext-image-copy-capture session, with the process holding the Wayland connection (README). `hl.plugin.mars_capture.list()` gives
  the same start lines for the captures live now; core asks on every connect and every
  `configreloaded` (Hyprland reloads its config after a plugin loads or unloads), ends what the
  list no longer has and starts what it adds. `gone` is posted on unload.
- Without the plugin, Hyprland's own `screencastv2>>1|0,KIND,TARGET` still says that something
  captures, but not who, and it calls a capture stopped 0.5 s after its last frame even while the
  client waits for the next one. Those captures are shown as "An app", can't be stopped, and
  `named` is false. One stop ends the oldest live unnamed capture of that kind and target. When
  the plugin leaves, its live captures become unnamed ones so Hyprland's stops can end them; when
  it comes, unnamed captures are dropped and its list replaces them.
- KIND is Hyprland's: `monitor` (screen), `window`, `region` (area; wf-recorder and the portal
  ask for an output this way too), `workspace`. TARGET is the output name, window title or
  workspace name, newlines made spaces; it may hold commas, so it is the last field.

## Who it is (`viewer.rs`)

- A unit name only ever names, never hides: any process can start itself in a unit of any name
  (`systemd-run --scope --unit=...`) or a cgroup leaf of any name. `Requester::of` (util, as the
  password prompts do) names the app and its icon from the pid's unit, so a script an app runs
  is that app's capture; a process in no app unit is named by its process name. A pid gone
  before core reads it shows as "An app": unknown is shown, never hidden.
- Mars's own captures light nothing, told by who started the process (`own.rs`, `tools.rs`):
  - what this module started itself: `capture.screenshot|record|pick_color` (the PRINT keys
    through `mars-shell screenshot|record|pick-color`, the bar's pill, the overview's swipe)
    and `capture.shot` (Lens's grim, core's own callers only). Each child's pid and start time
    are kept until 30 s after it is reaped. The plugin gives the capturer's pid with its start
    time and parent, checked through a pidfd (pid 0: not verified, never own, never the shell);
    the event reader adds the parents' (pid, start time) from /proc the moment the start
    arrives (`util::process_stat`), so a grim that is done before the module looks is still
    known. A capturer is Mars's own when that lineage holds one of them (start times guard
    reused pids; a parent younger than its child ends the lineage). The PRINT tools run in an
    app scope, so a recording
    outlives a core restart; then its parent is gone and it shows as an app, never the other
    way round. mars-toggle-screen-record waits on wf-recorder so the recorder stays its child.
  - mars-ui: the pid is `mars-ui.service`'s MainPID (the user manager's word, not a name).
  Anything that asks core for a screenshot is seen anyway: the frozen screen, Lens itself, the
  "Screenshot saved" notice and its sound, or the recording pill.
- The portal is the process owning `org.freedesktop.impl.portal.desktop.hyprland` on the session
  bus. Its readers are only ever named, never hidden: a reader's `application.process.id` is the
  app's own word (any pid it likes), so it may name wrongly but can't make a share vanish, and
  another owner of the name (when the real one isn't running) shows the same way. `pw-dump` runs
  once per portal capture (not while idle) and the apps are the PipeWire clients whose nodes are
  linked to a node of the portal's client. A client the portal connected for an app carries
  `pipewire.access.portal.app_id`, and its `pipewire.sec.pid` is xdg-desktop-portal's, not the
  app's: an empty app id means the app's own `application.process.id` names it, a set one (a
  flatpak, whose pid lives in its own namespace) names it by that desktop id. Any other client
  is named by `pipewire.sec.pid`. The portal's nodes don't say which Hyprland session they
  carry, so a new portal capture goes to the readers no live portal capture already has (all of
  them if none is new). No reader found: one "An app" row.
- The share picker (hyprland-share-picker) captures nothing; anything in the portal's unit that
  does is shown like any app.

## The board (`board.rs`)

- A capture that ends stays shown for HOLD (3 s), so a single picture (grim's one frame, about
  0.5 s) is seen; one that lasted under 1.5 s is a `picture`. After HOLD it moves to `recent`
  (one per app, newest first, five at most, ten minutes).
- Rows are per app (`key`, the lower-cased name), in the order they started; `shares` are the
  live ones (all of them once none is live), `since` the earliest start (epoch s),
  `stoppable` while a named capture of it is live.
- `capture.stop {key}` calls `hl.plugin.mars_capture.stop(ID)` for each live named capture of
  that app. Hyprland ends the session; a wlr-screencopy client gets `failed` and may ask again,
  and then shows again.

## Screenshot notes

- `mars-screenshot` hands its notification to this module (`send capture taken`), which posts it
  with a click that opens the picture. `notify-send -A` would have to stay running until each
  note is dismissed.
- A clipboard shot is kept under its own name in `~/.cache/mars/screenshots` (`cleanup.toml`
  clears it), so an older note still opens its own picture.
