# mars-nightlight

## File formats (the contract with core's `display` module)

**Settings in: `$XDG_STATE_HOME/mars/nightlight.conf`** (`~/.local/state/mars/nightlight.conf`
when unset). Written by mars-core from settings.toml `[nightlight]`, never by hand, never
committed. One `key=value` per line, spaces around `=` allowed, `#` lines and blank lines
skipped, unknown keys skipped. A missing file, or a missing or bad key, means that key's default.

```
schedule=custom        # off | sunset | custom                  default custom
from=21:00             # HH:MM, 24-hour local wall time          default 21:00
to=07:00               # HH:MM                                   default 07:00
warmth=3400            # kelvin, 1000-6500                       default 3400
latitude=19.07         # optional, degrees north (-90..90); both or neither
longitude=72.88        # optional, degrees east (-180..180); beats the time zone's point
```

After writing it, core sends `reload` on the socket (SIGHUP does the same).

**State out: `$XDG_RUNTIME_DIR/mars-nightlight.state`**, one line, written by rename only when
it changes, removed when the daemon exits (no file = not running). Fields always in this order,
space-separated, newline-terminated; read them as `key=value` words and skip unknown keys:

```
on=1 until=1765080000 until_is=sunrise until_sun=1765081800 held=0 sunset=1765023120 sunrise=1765065480 place=1
```

- `on`: 1 while the light is on (warm or heading warm), 0 otherwise.
- `until`: epoch second the light next turns the other way (on -> off or off -> on), holds
  included; 0 when nothing will change it (schedule off, or no change within a year).
- `until_is`: what `until` is: `sunset`, `sunrise` (Sunset mode), `time` (Custom mode, the
  fallback window, or the midnight edge of a polar day/night), `none` when `until=0`.
  For `sunrise`, `until` is when the morning fade starts (30 min before sunrise).
- `until_sun`: epoch second of the sun event behind `until` (that edge's own day, so at 22:00
  it is tomorrow's sunrise): the sunrise itself for `until_is=sunrise`, the sunset for
  `sunset`; 0 for `time` and `none`. Show this one in words ("On until sunrise (06:18)").
- `held`: 1 while a manual on/off disagrees with the schedule (it ends by itself at the next
  time the schedule agrees; in schedule `off` a manual on is held until turned off).
- `sunset`, `sunrise`: today's (local date) sun times from the place, for the "Sunset X,
  sunrise Y today" line; written only with `schedule=sunset`, else 0. Also 0 when there is no
  place, or no sunset/sunrise today (polar day or night).
- `place`: 1 when a place is known (latitude/longitude keys, or the time zone's point), 0
  otherwise (zones such as `UTC`, `Etc/*`, or a link into another country's zone). With
  `schedule=sunset` and `place=0` the daemon runs the user's `from`-`to` window.

**Socket: `$XDG_RUNTIME_DIR/mars-nightlight.sock`**, one line in, `on\n` or `off\n` back:
`on`, `off`, `toggle`, `status`, `reload` (re-read nightlight.conf and the time zone),
`preview KELVIN` (show that warmth now; it lasts 2 s after the last preview, then the screen
fades back to what the schedule wants).

**Theme schedule**: `mars-nightlight --scheme-times sunset` or `--scheme-times HH:MM-HH:MM`
(daytime, local time) prints `day START END` or `night START END`, the current interval's
inclusive start and exclusive end in epoch seconds. Sunset uses the same place as Night Light
and prints `no-place` when none is known. The shell switches at sunrise itself, without the
warmth ramp. A polar day or night is checked again at local midnight. This reads no daemon
state and needs no running daemon, so Theme and Night Light can be scheduled independently.

**Hold file (daemon-private): `$XDG_STATE_HOME/mars/nightlight-override`**: `on|off UNTIL`,
UNTIL the epoch second the hold ends (0 = until turned off, schedule `off` only). Any other
content, such as the old `on|off WARM SET_AT` line, is dropped on load.

## How it works

- The daemon: `main.c` (commands), `daemon.c` (the loop and its signals), `control.c` (what the
  daemon is told), `ctm.c` (the Wayland client, `hyprland_ctm_control_manager_v1`), `fade.c`,
  `hypr.c` (Hyprland's damage tracking), `ipc.c` (the socket), `settings.c`, `state.c` (the
  hold and state files), `timers.c`; `nightlight.h` holds the state they share.
  `sun.c`, `zone.c`, `schedule.c` hold all the timing and take no clock reads: each takes `now`
  or a date, so `tests/test.c` runs them on fixed dates.
- **Edges.** Each local date gives at most two edges (`day_edges`): Custom = off at `to`, on at
  `from` (from == to: none); Sunset = off at sunrise - 30 min, on at sunset; a polar day gives
  one off edge at local midnight, a polar night one on edge (so polar day = neutral, polar night
  = warm). Sunset mode with no place runs the Custom window `from`-`to`. Off: no edges.
- **Shade.** From each edge a 30-min smoothstep (in mired) runs from the shade at that instant
  to neutral or `warmth`. So Sunset mode is warm 30 min after sunset and neutral by sunrise;
  Custom is warm by `from`+30 and starts going neutral at `to`. `shade_at` walks the edges of
  the dates around `now` (two days back, one ahead).
- **Wakes, no polling.** One CLOCK_REALTIME absolute timer with `TFD_TIMER_CANCEL_ON_SET`
  (clock steps and resume read ECANCELED, which is a recompute). Outside a ramp it fires at the
  next edge; inside, at the first second the 8-bit (wl_fixed 1/256) channel gains change
  (binary search, `next_gain_change`), so the screen moves as smoothly as the protocol allows
  with no wakes that change nothing. Steps under 12 mired go straight to the screen; larger
  jumps (toggles, preview, wake after the ramp) take the 700 ms fade. In Sunset mode with a
  place it also wakes at local midnight so the state's `sunset`/`sunrise` are today's.
- **DST.** Edge instants come from local date + wall time (`local_instant`): `mktime` with
  `tm_isdst` 0 and 1, keep each result that maps back to the same wall time and take the
  earlier (an ambiguous fall-back time = its first occurrence); if neither does (a
  spring-forward gap) take the later, which is the time shifted past the gap (02:30 -> 03:30).
  Never `tm_isdst = -1`: glibc's answer then depends on the previous call.
- **Holds.** `on`/`off` against the schedule hold until the schedule next agrees, plus its
  30-min ramp (so nothing jumps when the hold ends): on in the day ends at the evening ramp's
  end, off at night at the morning ramp's end. A hold that agrees with the schedule is no hold.
  `reload`, zone changes and start recompute the hold from now (kept as is inside its final
  ramp); a hold whose `until` has passed is dropped, so a stale one never returns at start.
  Day-on warmth is `warmth`.
- **Place.** `latitude`/`longitude` keys, else the zone from `/etc/localtime`'s link target
  (after the last `zoneinfo/`, `posix/`/`right/` stripped). A name listed in
  `/usr/share/zoneinfo/zone.tab` (then `zone1970.tab`) takes its own point: since tzdata 2022
  Europe/Oslo links to Berlin and Atlantic/Reykjavik to Abidjan, but zone.tab keeps their
  own points. Any other name is resolved through `tzdata.zi` `L` lines to its canonical zone
  (Asia/Calcutta -> Asia/Kolkata), whose point is used only when its zone1970.tab row names
  one country; a link into a zone shared by several countries (Iceland -> Africa/Abidjan) is
  no place. Wide zones are off by their longitude (Asia/Kolkata's point is Kolkata: Mumbai's
  sunset is ~60 min later); the state's times show it.
- **Time-zone changes.** inotify on `/etc` (create, moved-to, delete, close-write) filtered to
  `localtime` -> `tzset()` + reload. `tzset` re-reads `/etc/localtime` only while `TZ` is unset
  (it is, in the user manager); exporting `TZ` would freeze the zone until restart.
- **Sun.** NOAA low-precision formulas, altitude -0.833 deg, two refining passes; within ~1-2
  min of published tables at the tested points.

## Tests

`make -C src/mars-nightlight check` builds `tests/test.c` with sun.c, zone.c, schedule.c and
runs it on `tests/zoneinfo` (small zone.tab/zone1970.tab/tzdata.zi fixtures). It covers sun
times against published tables (0N 0E equinox, Kolkata and Oslo solstices, 78 N polar day and
night and the first sunset after it), DST nights in `TZ=Europe/Berlin` (02:30 in the gap and
in the repeated hour, 21:00-07:00 = 9 h / 11 h), ramps and their gain-step wakes, holds
(including an expired one loaded at start), `until_sun` on the edge's own day, the no-place
Sunset fallback, zone lookup order (own point, canonical zone, shared zone = no place) and
config parsing. DST and zone tests need the system tzdata for `TZ=`.
