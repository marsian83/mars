# display

`display` (INTERFACE 3.10): the screen's backlight, the keyboard's, and whether the night light
is on, as the OSD, launcher and hotkey service read them. All sysfs paths sit under
`MARS_SYSROOT` (default `/`).

## Writes

- `display.brightness {set}` (the OSD's drag, the launcher's
  "brightness 40"): `brightnessctl -q -d DEVICE set N`, N the share of max rounded half-even,
  never under the floor (1 % of max, at least 1: the screen never goes all the way off).
  The OSD's keys run their own step through `backlight.rs` too (osd/CONTEXT.md).
- `display.nightlight {on}` sends `on`/`off` on the daemon's socket (the same client as
  `reload` and `preview`; the daemon treats an agreeing one as nothing to hold). No daemon
  listening is `unavailable`. The daemon writes its state before it answers, so the republish
  after the reply already shows the change.
- `display.brightness {step}` is the OSD key's step without its pop-up (`up`/`down` 5 %, `+N`,
  `-N`; nothing past the top or under the floor); the OSD uses the same step (`Step`).
- `display.kbd {level}`: `brightnessctl -q -d KEYBOARD_LIGHT set N`; fails on a machine without one.
- `display.dim {light: "screen"|"keyboard"}` and `display.undim {}` are hypridle's
  (`mars-idle-dim`). A dim keeps the level it found, once, and sets the screen to 2.5 % of its
  range (never under the floor) or the keyboard to 0; a light already that dim is left alone
  and not restored later. A second dim before the undim changes nothing, so the kept level
  is never an already dimmed one. The undim puts back every kept level, each on the device
  it was read from. The kept levels are also in `$XDG_RUNTIME_DIR/mars-idle-dim.json`, so a
  core restarted while dimmed (every deploy restarts it) still puts them back.
- `display.boost {on}`: on keeps the level it found (once; on the way back, the level that way
  goes to) and eases to max; off eases back, but only if the brightness is still the last one it set
  (±1; someone pressed a key meanwhile otherwise). 8 steps 25 ms apart, ease-out
  `1 - (1 - i/8)^2`, rounded half-even.
  brightnessctl writes each step, as in the module's other writes. A ui that goes away while
  boosted (crash, restart) gets the same off.

## Sources

- Which lights (`lights.rs`, the one place that decides; power's battery saver asks it too,
  and every write names the device it found, never a pattern for brightnessctl to match: its
  own pick is the first in directory order, which can be a backlight that drives nothing):
  - The screen's backlight: the kernel's order of `type` first, firmware, then platform, then
    raw (Documentation/ABI/stable/sysfs-class-backlight; systemd and GNOME rank the same way,
    and a firmware one beside a raw one means the raw one may move nothing, as `nvidia_0` on
    laptops whose EC drives the panel).
  - Among equals, the one whose `device` is a connected built-in connector (`card*-eDP-*`,
    `-LVDS-`, `-DSI-` with `status` "connected") or the GPU that has one (`nvidia_0` hangs off
    the PCI device). Laptops with two GPUs register several raw ones (`amdgpu_bl0` beside
    `amdgpu_bl1`) and a DDC driver adds one per outside monitor; only this link says which
    moves the panel. Then the name.
  - A desktop whose only backlight is an outside monitor's DDC one gets that one: its idle
    dimming then dims the monitor. Returning none there would also take the brightness keys
    from a laptop whose panel connector has a name not listed above.
  - The keyboard's is the first LED whose name contains `kbd_backlight`: drivers call theirs
    `tpacpi::kbd_backlight`, `asus::kbd_backlight`, a second one `..._1`, per-zone ones
    `rgb:kbd_backlight`.
  - A machine with neither publishes no `backlight` and no `kbd`.
- `level` is value / max (the OSD's); `percent` is round(100 * value / max), None when max is
  0 (the launcher's Brightness).
- Night light: the mars-nightlight daemon's `$XDG_RUNTIME_DIR/mars-nightlight.state` line
  (format: src/mars-nightlight/CONTEXT.md), read again on each inotify event for that name in
  the runtime dir the module already watches. No file = not running (`running: false`, off).

## Outside monitors (monitors/)

- Brightness over DDC/CI through ddcutil's program (3.0), run per change as brightnessctl is:
  no idle cost and no linking. Not ddcci-dkms (a kernel module whose sysfs backlights would
  join the panel's pick in lights.rs), not our own DDC code (ddcutil carries the per-monitor
  workarounds and retries). Access is the udev `uaccess` rule in
  `root/etc/udev/rules.d/60-ddcutil-i2c.rules`, not the `i2c` group.
- `ddcutil detect --terse` names each answering monitor in a `Display N` block (`Invalid
  display` for the eDP panel and monitors without DDC) with its `I2C bus: /dev/i2c-N` and
  `DRM connector: cardN-NAME`; NAME is Hyprland's connector name. Reads and writes go by
  `--bus N` (`getvcp 10 --terse` answers `VCP 10 C <current> <max>`; `setvcp 10 N
  --noverify`). Every run gets 3 s, then the child is killed. The parser's fixtures are
  `daemon/tests/fixtures/ddcutil/` (made up until a real monitor's output replaces them), read
  by ddc.rs's tests and the fake ddcutil in `tests/display_monitors.rs`.
- A DDC write takes ~50-200 ms, so it never runs on the display loop: one task per monitor
  holds the newest target in a `watch` and writes it, then the next newest. A drag or a held
  key is at most one write in flight and one waiting. The topic's `level` is that target, so
  nothing waits on the cable. A failed write puts `level` back to the last written one (logged
  at the first of a run); three in a row drop the monitor.
- Which monitors: `found.rs` follows the `arrangement` topic's lit outside screens (`internal`
  false, `use` not "off"). When that set changes it looks (detect, then a read per bus) 2 s
  later, and again 5 s and 15 s after a look one of them didn't answer in (monitors wake
  slowly; access can fail briefly after sleep). Then it stops: no polling. A look also follows
  `display.monitors_read` at once, and an arrangement change after the machine slept
  (`time_asleep`). A dropped monitor comes back only at such a look. No ddcutil means no look
  and no `monitors`, as before. An observing core runs no ddcutil.
- `latest_key` is the verb and the screen, so changes to two screens never replace each other.

## Night light (night_light.rs, night_setting.rs, night_state.rs, night_socket.rs)

- The daemon keeps the schedule, the timer, the override and the fade; core only stores the
  choice and shows the state, so a core restart (every deploy) never moves the screen.
- One warmth for the whole night (owner's choice): the earlier second, deeper warmth after
  00:30 is gone.
- `[nightlight]` in settings.toml: `schedule` ("off" | "sunset" | "custom"), `from`, `to`
  ("HH:MM", 24-hour), `warmth` (kelvin, 2700-5000: `Kelvin::WARMEST`/`COOLEST`, published as
  `warmth_min`/`warmth_max` so the page's slider has no range of its own), and optional
  `latitude`/`longitude` (both or neither, no UI) that beat the time zone's point. Nothing saved
  is custom, 21:00 to 07:00, 3400 K; a saved value that doesn't read falls back to its default
  alone. `display.nightlight_set` writes only the keys it was sent (its `latest_key` names them,
  so a quick `from` then `to` are both kept).
- Core renders the table to `$XDG_STATE_HOME/mars/nightlight.conf` (key=value, the daemon's
  format) at start (acting only) and after each set, written by rename only when the text
  changed (`util::atomic_file::written_if_changed`); only a write is followed by `reload` on
  `$XDG_RUNTIME_DIR/mars-nightlight.sock`. A daemon that isn't running is logged, not an error:
  it reads the file when it starts. Not beside settings.toml: it is generated, like the
  daemon's other state, and never edited by hand.
- `schedule: "sunset"` is refused while the state says `place=0` (UTC, `Etc/*`): the page
  disables it and says why. With no state file it is allowed (the daemon falls back to the
  custom default window itself).
- `display.nightlight_preview {warmth}` is the page's warmth slider resting mid-drag
  (`preview K`); the daemon holds it 2 s after the last one, then fades back.
- `until_words` and `stated` ("On until 07:00", "Off" when nothing will change it) are made
  here, once (`NightState::words` with a `Clock`), for the topic (Settings, the launcher's
  rows) and the OSD's second line (`NightLightNow::read`, which reads the state file itself and
  the schedule from the `display` topic). The hour is in the `region` topic's `time_zone` and `hours24`, both
  followed, so a zone or clock change republishes at once (never jiff's cached system zone,
  which lags up to 5 min; that is only the fallback with no `region` topic). For `sunrise` and
  `sunset` the words name the event and its `until_sun` time ("until sunrise (06:18)"): the
  `until` instant of a sunrise is the morning fade's start, 30 min early. Within 24 h the time
  alone is unambiguous; further off it gets its day: "tomorrow", the weekday ("Tue 10:58") up
  to 6 days ahead, else the date ("12 Jan 10:58", polar night). Only Sunset mode (polar) puts
  an edge more than a day ahead. Weekday and date stay true as days pass; "tomorrow" is redone
  at midnight because the edge's day has a sun time, so the daemon's midnight wake changes the
  state's `sunset`/`sunrise` and the topic is republished. A `time` edge in Sunset mode with a place is
  a polar day's or night's midnight edge, named by the sun: "until sunrise" while on (polar
  day ahead), "until sunset" while off.
- `display.nightlight_set` refuses a `from` equal to `to` (an empty window would mean "never")
  whenever the request sets either of them, or sets `schedule: "custom"`.

## How changes are followed (kernel facts)

- The kernel notifies `actual_brightness` with POLLPRI on every change, whether made through
  sysfs (logind, brightnessctl) or by a hotkey, so the backlight needs no polling.
- The keyboard LED's `brightness_hw_changed` gets POLLPRI only when the driver's own hotkey
  changes it; reading it fails (ENODATA) until the first such change, so read errors there are
  ignored. Changes made through brightnessctl (hypridle) aren't
  announced and show at the next re-read, which happens with every backlight change too.
- sysfs re-arms POLLPRI only after the attribute is read again from the start, hence the rewind
  and read after each wakeup.
- Regular files (a test's fake tree) can't be registered for POLLPRI; then the backlight's
  `brightness` file is watched with inotify instead.
- With no backlight at all, the tree is looked at again every 30 s.
