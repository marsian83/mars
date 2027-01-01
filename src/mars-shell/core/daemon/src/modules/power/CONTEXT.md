# power

`power` (INTERFACE 3.14): the battery, the power mode and the charge limit as the bar and the
battery panel show them, read from sysfs as described below. It also does
the background power work (watch.rs, daemon.rs, boost.rs, below).

Sysfs is read under `MARS_SYSROOT` ("/" when unset; tests point it at the recorded tree in
`tests/fixtures/sysroot`, INTERFACE 7). The power daemon's files are read from
`MARS_POWER_STATE_DIR`, else `$XDG_STATE_HOME/mars`. The dev core's
XDG_STATE_HOME is its scratch dir; MARS_POWER_STATE_DIR lets a dev core read the live
files. Only `save_state` and apply.rs write, and only a core that may act calls them.
Behind another person's desktop (session's `behind`) that background work is dropped, and started
anew when this desktop is in front again: the desktop in front is the one that decides.

## When it reads

- A power_supply uevent (netlink, group 1: the kernel's own broadcasts, open to any user), 0.2 s after the burst settles (a plug brings several, tens of ms
  apart), then once more 5 s later: the firmware's status and current lag the adapter, with no
  uevent of their own. Every other uevent (USB, input, backlight, network) is read off and
  dropped, so it costs no battery read. A failed netlink read (ENOBUFS: the kernel dropped
  some) counts as a hit, as one may have been ours. The socket code is `util::uevent`, shared
  with vpn (`SUBSYSTEM=net`) and sounds (USB devices).
- Every 30 s without one: the capacity creeps without uevents on this firmware. This wake and an uevent's are also a beat (`util/beat.rs`):
  what has to look now and then and has no reason of its own to wake core (storage) follows it.
- While the panel (`power`) shows: at once, 0.7 s later (the first CPU watts), then every 2 s,
  with the CPU line and, while its details are open, the details. Only the panel's reads move
  the CPU line's energy baseline; the bar's reads (uevents, 30 s) don't. A fresh showing starts a fresh baseline.
- The platform profile's POLLPRI (Fn+F11 is handled inside the driver, which notifies the
  attribute): the mode alone, no battery read. sysfs re-arms POLLPRI only after the attribute
  is read again from the start. epoll refuses regular files (EPERM), so on a recorded tree the
  file is watched with inotify instead.
- The details' history graph is re-read from the file at most every 60 s while they are open.

Each battery read is a trip to the embedded controller (~110 ms when it has to wake), so every
read runs on the blocking pool.

## Reading the machine

- `read()` is the file's text, stripped; "" for a missing, unreadable or non-UTF-8 file.
- Directory listings keep the kernel's order; glob's `*` skips hidden names.
- The batteries: `util::battery` (which supplies count, the one `uevent` read, the units:
  `util/CONTEXT.md`). Several show as one battery; the footer gives each one's health and
  cycles ("Health 88% and 83%").
- Amounts stay in the unit the battery counts in (`Info::unit`: µAh with a rate in µA, or µWh
  with a rate in µW). Time left is amount ÷ rate in either, so nothing is converted on a
  machine with one battery, and the health log and the sleep report keep that unit. The size
  line names it (Ah or Wh).
- The charge limit is written to every battery that has the file, and reads as in effect only
  when all of them hold the same level, so the keeper writes again when one differs.
- On AC: any supply of type Mains that is online; USB supplies don't count.
- Profile choices: the firmware's, in its order, only those with a mode here. Writable: there
  is a profile file and this user may connect to the root side's socket (below), or, where
  there is no socket, write the file.
- A machine whose firmware has no profile file (most laptops without a maker's driver, every
  desktop) still has modes when its CPU driver takes an energy preference (intel_pstate with
  HWP, amd_pstate in active mode): the choices are the modes that need no firmware (Quiet does:
  it is the firmware's fan curve, and a CPU's preference can't make a fan quiet) and whose
  preferences are all in the first CPU's
  `energy_performance_available_preferences`, and the mode itself is kept in
  `power-mode` in the core's own folder (`opts.dir`: the runtime dir when live, so the record
  lasts one boot, as the CPUs' setting does; a record that outlived a reboot would name a mode
  the CPUs aren't in, and the daemon's half would see nothing to set). The preference can't
  be the record: the input boost moves it. Which of the two a machine has is decided once,
  when the core starts (`ModeSource`, which carries the CPU's choices), and everything that
  reads, writes or watches the mode asks that; a maker's driver that loads later counts from
  the next start, so a driver re-binding (after hibernate here) can't flip the source under a
  running core. The cost: a core started in the moment the driver is unbound runs on the
  CPU's modes until it is restarted. Picking a mode there sets every CPU first and records it
  only when all took it (one that refuses is the missing-permission case, and the pick fails
  with it; with the `performance` governor intel_pstate and amd_pstate answer "busy" to any
  other preference, and the pick fails saying the governor is "performance": we never set
  it, a game tool such as Feral's gamemode or a boot setting does, and nothing short of root
  takes it back), so the record never names a mode the machine isn't in. The record is replaced
  by rename and watched with `StateFileWatch`, so no file has to exist before the first pick
  (until then the mode reads as none; the daemon's half sets one at start). The record is
  ours and is written directly, never through the root side. Writable there: the first CPU's
  preference file is. No preference file at all (a VM, acpi-cpufreq, amd_pstate passive): no
  modes, nothing is kept, and the section stays away.
- The charger: the lowest-numbered typec port in `[sink]` role with a partner. UCSI here
  reports the PD contract and the current, not the voltage, so the label carries amps
  (`ucsi-source-psy-*:00N`, N = port + 1) and no wattage. On AC without such a port, it's the
  barrel adapter ("Adapter", counted as PD).
- CPU temperature (`util/cpu_sensor.rs`, shared with the shut-lid heat guard of holds,
  `watcher/holding.rs`): the first hwmon named `coretemp` (Intel), `k10temp` or `zenpower` (AMD),
  `cpu_thermal` (ARM) or `via_cputemp`. It reads the channel labelled `Tdie` when there is
  one, else `temp1_input` (the package on Intel; Tctl on AMD, which some first Ryzens report
  10 to 27 °C above the die). `fam15h_power` sits beside k10temp on old AMD and is a power
  meter, not a sensor. A 0 reading is None, and so is a machine with none of them.
- RAPL package energy comes from `util::package_energy::read_once` (the same socket and zones
  as Activity's, see `util/CONTEXT.md`), waited for first inside the blocking read, so its time
  is the read's `mono`: the socket's steady delay is the same at both ends of an interval, and
  the battery and EC reads, slow and uneven, come after it. No reading means no watts. Watts
  come from the counters' growth since the panel's last reading, only once readings are over
  0.3 s apart; a smaller counter means it wrapped at `max_energy_range_uj`.
- The 1-minute load is the first number of `/proc/loadavg`.
- The deep-sleep counter is µs in the platform's deepest idle state since power-on, the sleep
  report's "deep" share; going backwards across a sleep means a hibernate. It is Intel's
  `low_power_idle_system_residency_us` (LPIT) where that file exists, else the kernel's
  `suspend_stats/total_hw_sleep`, and that one only while a device is bound to `amd_pmc`
  (AMD has no LPIT; amd_pmc fills the kernel's counter, right to the second on a Ryzen
  5800U). The kernel shows `total_hw_sleep` on any machine with low-power S0, fed or not, so
  without the driver it stays 0; and on Intel it is intel_pmc_core's, wrong on Lunar Lake
  (541 s for an 80 min sleep), so an Intel machine without LPIT gets no share, not a wrong
  one. No counter while `mem_sleep` has `[deep]` chosen: in an S3 sleep neither counter
  moves, and 0 % would read as "not deep". `total_hw_sleep` is kernel memory, so a resume
  from hibernation brings it back as it was (LPIT restarts): a hibernation is also known
  from the sleep hook's log saying so (below), not only from the counter going backwards.
  The hook picks the counter it logs for `mars-sleep-log` by this same rule
  (`deep_sleep_counter` there): change both together.
- power.json: a missing, broken or non-object file is {}; a file with NaN or Infinity reads as {}. It is
  written with 2-space indent (non-ASCII escaped), under `power.lock`, through a temp file.
- JSON-lines files keep the lines that parse (`load_jsonl`). History is the samples of the
  last span (`t >= now - span`); a line that isn't an object is
  skipped.
- The saved limit: state `charge_limit` if truthy, else the firmware's, else 100. A float in
  the state file stays a float and shows as one ("80.0%"); `full * limit / 100` is an int
  product then one division.

## The battery in words (info.rs, battery_info())

- Above the limit on AC the firmware runs off the battery down to it, still saying
  "Charging": that is "draining to N%", not charging.
- Status "Charging", "Not charging" and "Full" lag the adapter: off AC they read as
  "Discharging".
- Time left (or to the limit) comes from an averaged current, not one reading: time-weighted
  over 300 s, started over when the flow changes (unplugged it starts from the usual drain),
  and the shown time counts down with the clock, jumping to a fresh estimate only once that
  drifts 5 % under or 10 % over. The clock is monotonic, which stops in suspend, so a sleep
  isn't averaged in. One estimate serves the bar and the panel.
- The usual drain: pairs of history samples both on battery and no further apart than 2.5
  sampling intervals (120 s each); None under half an hour of it. A sample whose fields aren't
  numbers counts as 0.
- The published `seconds` is an estimate, so no false precision: rounded to 5 min steps under an hour, 10 min above. The UI words it (Format.laptopCharge, Format.duration); `held` is "not charging within 2 % of the limit". `low`/`critical` come from `charge::shown` off AC only; `charging` is the real charging flag, not AC.
- Battery glyphs are `GLYPHS[min(capacity // 10, 9)]`; a negative index counts from the end.
- Sleep rate: %/h lost asleep, None when the loss is under three gauge steps (1 % each).
  "Drained" only if even the lowest rate the gauge allows is over 1.5 %/h.

## The topics (view.rs)

- The bar's glyph: the charging set while charging, the plug while held or draining on AC.
  The panel's big glyph goes by AC, not by charging. The panel's capacity bar is
  red by status alone, AC or not.
- The CPU line belongs to the modes section, which exists only with profiles.
- Open details without a battery: the rows stay as they were (the details aren't refreshed).
- On a profile notification the panel shows whatever is set, even a profile with no mode
  (the daemon ignores those).
- "Last sleep": "−2.5% over 7h 40m · 0.3%/h · 99% deep, yesterday"; none without a record
  with hours. A record missing `t` or `lost` gives no row.
- The health trend compares against the newest entry at least 30 days old (else the oldest),
  and says nothing with under two entries or when that entry is under a week old.

## The maker's own charge limit

Some laptops can't hold the battery at a chosen level, only at one their maker fixed
(IdeaPad's conservation mode, older Samsungs' life extender). The kernel shows all of them the
same way, the battery's `charge_types` ("Fast [Standard] Long_Life", the active one in
brackets): `Long_Life` is the limit, `Standard` is none. The level isn't told, so there is no
slider for it: it is one more of the panel's switches ("Limit charging", `SwitchFile::
BatteryChargeTypes`), listed only when the battery has no `charge_control_end_threshold` and
its `charge_types` lists both (`/usr/lib/mars/root/power` applies the same rule). A switch already
where it is asked to be is not written, so turning the limit off never replaces another
active type (`Fast`) with `Standard`; turning it on does replace `Fast`, which the firmware
can't combine with the limit, and off afterwards leaves `Standard`. A switch whose file
can't be read is not listed. Nothing keeps or restores it (the firmware remembers), and
"100% once" doesn't exist there.

## What a picked limit needs besides its file (`Sys::write_limit`)

Every write of the limit (the panel's, "100% once", the daemon half's restores) is
`write_limit`, because on some laptops `charge_control_end_threshold` alone doesn't do it.
Read from the kernel's drivers (7.3), not tried on these machines:

- **A start level** (`charge_control_start_threshold`: ThinkPad, Dell, Huawei, MSI, System76):
  charging only starts under it, so one left at 75 by Windows tools holds the battery under a
  limit of 90, and a limit under it is refused (ThinkPad, Huawei) or pushed up (Dell). Where
  the laptop has one set (above 0, which is "none" on ThinkPad), it follows the limit 10
  below, and at 100 it is 99, so "100% once" charges from wherever the battery is. Lowering
  writes it before the limit and raising after, as ThinkPad wants start <= limit at every
  step. 10 and not 5 because on MSI the two files are one firmware byte, the start always
  limit - 10: any other gap written after the limit would move the limit (MSI refuses the
  99, with its byte already right). A start level that won't move is only logged; the
  limit's own write is the answer.
- **Dell** applies the level only while the battery's `charge_types` is `Custom`, and the
  driver doesn't switch to it. So a limit under 100 makes `Custom` active where the file
  lists it, and 100 leaves `Custom` for `Standard` (under `Custom` the battery would wait for
  the start level before charging at all). A type other than `Custom` is never replaced at
  100. `Sys::limit_in_effect` reads 100 while `Custom` is listed and not active, so a level
  Dell stores but isn't using doesn't show as a limit, and the daemon half restores the saved
  one. After a limit was picked and cleared, the type is `Standard`, not the `Adaptive` Dell
  may have shipped with: nothing remembers it. Dell's lowest level is 55, so a saved 50
  never reads back and the daemon half writes it again at each start and wake.
- LG and Toshiba take only 80 or 100: another level is the kernel's refusal, shown as it is.

## The panel's writes (apply.rs)

The mode, the charge limit and the firmware switches are root-only files, and the kernel gives
no event a permission rule could hang on: each laptop maker's driver adds its own, a battery's
limit with no uevent at all, and the legacy profile file is made again (root-only) whenever a
driver registers. So core asks root: one line "FILE VALUE" to `/run/mars/power.sock`
(`util/root_socket.rs`), which systemd answers by running `/usr/lib/mars/root/power` once per connection
(`mars-power.socket`, wheel may connect, about 40 ms). That script writes only the files
its docstring lists and only a value the machine offers (a mode from
`platform_profile_choices`, a limit of 50 to 100, a start level 10 under that range, a
switch 0 or 1, a charge type the battery lists), and answers "ok" or the reason, which is
the kernel's own error text when the write fails. The daemon's half writes the same way. Where the socket
isn't there (a recorded tree under `MARS_SYSROOT`, a machine whose root half isn't set up yet)
the file is written directly, and the kernel's refusal is the no-access answer. The 50 is
`LIMIT_MIN` here and `LOWEST_LIMIT` there, the 10 `START_BELOW_LIMIT` in both. Rejected: pkexec (core is a user service outside
any login session, so a polkit rule asking for an active local session never matches it), and
power-profiles-daemon (three modes, and it writes the CPU's preference itself).

A refused connect or write (EACCES/EPERM) answers `failed` "This account can't change power
settings." (someone not in wheel, or no socket), any other error "Couldn't apply: REASON". A mode also sets every
`cpuN/cpufreq/energy_performance_preference` that differs (errors there are ignored) and is
remembered in power.json for the power source it was picked on (`profile` on battery,
`charger_profile` on the charger). The preference a mode rests at is the table's
(`info::resting_preference`), by what the laptop is powered by: Balanced rests at
"balance_power" on battery and "balance_performance" on the charger, as power-profiles-daemon
does by default, the others at one preference; the input boost is what keeps Balanced quick on
battery. That file is written directly, as the user: the input
boost writes it on every burst of typing, and its udev rule
(`root/etc/udev/rules.d/70-mars-power.rules`) matches any CPU.
A new limit clears `full_once`; "100% once" writes 100 (or the saved limit back) and keeps
`charge_limit`. The daemon's half reads those keys after sleep and on unplug: a dev core
writes its own scratch power.json unless MARS_POWER_STATE_DIR says otherwise (options.rs
refuses one outside the scratch dir with `--allow power`). Each write re-reads and publishes
before the reply. `power.details_open` publishes before its reply, and only a core that may
act saves it.

## The daemon's half (watch.rs)

A state machine over a `World` (what it reads and does), so the decisions and the effects are
apart. The goldens run it over a fake tree that applies them (`goldens/power_daemon.jsonl`).
The trees in both power goldens were recorded when a battery was known by its name, so their
`BAT*` folders have no `type` file: the replays write the one the kernel always gives
(`type_the_recorded_batteries`). Three steps of `power.jsonl` put a second battery in the
tree to pin "the first one wins"; several batteries now add up, so those steps are skipped
and `sys.rs` and `power-state/src/battery.rs` test two batteries instead.
daemon.rs is the real `World` and runs each turn on the
blocking pool, in the module's own loop: a power_supply uevent, the profile's POLLPRI and the
daemon's own due time each turn it. Its effects act in a core
that may act for power, and are only logged in one that observes (no writes, no
notifications, no OSD, no boost). Notifications go to `notify.post` with the tags as
keys ("mars-power", "mars-power-sleep", "mars-power-sleep-culprit"), and plugging in after a low-battery warning takes
the "mars-power" note back with `notify.withdraw` (the goldens' world
ignores it); the mode's OSD goes to `osd.show` unless `ui.shown`
has `power` . The daemon reads `ui.shown`'s
watch at the moment it would show the OSD, not a copy taken when its turn started: a turn
already running on the pool when the panel opened must not show the OSD over it. Its battery reads keep their own
ETA average, apart from the bar's.

A mode the daemon writes is marked as its own (`forced`) until the next time it reads the mode
(`read_profile`, the one place a mark is taken), and counts only if that read shows the marked
mode. So a mode set from outside always gets its OSD and is remembered, also when it comes right
after a start, after a game hold that changed nothing, or ahead of the daemon's own write.
The recorded cases differ from the old shell's recording in this one thing, changed by hand:
the old start left its mark standing, and the first mode change from outside took that mark's
"no OSD". 97 recorded states have `forced` null where the recording had the start's mode, and 4
steps gained their OSD.
A second hand change: a remembered battery mode this machine doesn't offer counts as none
remembered, so Balanced is set (a laptop on its CPU's modes that remembers Quiet, a state file
from another laptop). The old shell set nothing then and left whatever mode it found. The three
recorded scenarios that remember "cool" (20, 33, 36) changed in 23 steps: 7 in their effects,
the rest only in the mode last seen.
A third: the old shell never kept a mode set on the charger and went to performance on every
plug. 22 steps differ: 17 save `charger_profile`, 5 have the kept mode after a replug.

It handles: the start (full-once cleared if unplugged, the limit kept, the mode for the power
source, the history trimmed to two spans), the power source changing (the mode
remembered for the new source, by default performance on the charger and balanced on battery;
the limit restored on unplug after "100% once"), the profile changing (remembered for the power source unless forced by
us, or seen before the plug or unplug itself was handled: some firmware changes the mode as the
charger goes in or out, and that is nobody's pick; the OSD unless the panel shows), samples
every 120 s and a health line once a day, the low warning at `[battery] warn_at`, the saver at `saver_below` (low-power mode, keyboard light off,
screen down to 40 %; 0 = never) and the critical warning at 10 %, all re-armed 5 % above the
higher of the two levels (25 % by default), the slow-charger check 5 s after plugging, the keep-up warning
after 60 s of really discharging on AC (not the firmware's drain to the limit), the sleep
report 10 s after waking from a sleep over 15 min, the sleep culprit (below), and when the
next read is due (+0.1 s).
Sounds: `power-plug` / `power-unplug` on each change of the power source
after the start, and `battery-low` with the low, saver and critical warnings, whose notes are then
posted with `suppress_sound`. When the saver turns on at or under the warning level, its note is
the warning (the defaults, 20 and 20, give one note, as before the levels were settings).
The levels come from `idle::ChosenLevel` (settings.toml at start until the `idle` topic is up,
then the topic; `changed()` yields only a real change): the module hands a change to
the watch (`Background::follow_levels`) and the next bar read, no restart. The saver's `saver`
flag and the low note's own `low_warned` in the state file outlive a core restart; the low
warning also counts as given with `saver` when the saver's level is at or under the warning's.
Plugging in clears both; a level back above the re-arm clears `low_warned`.

How long it slept comes from two clocks: boot time (counts suspend) minus monotonic (doesn't);
over 1 s means it just resumed, so it reads now and re-checks the limit, notifying when the
firmware doesn't answer after the sleep. A profile that isn't a string in power.json is never
one of the choices.

## The sleep culprit (sleep_culprit.rs)

What kept a sleep from happening or made the wake slow, named from the kernel's own log of
that sleep. `/usr/lib/mars/root/sleep-hook` (root, run by systemd-sleep) turns on `pm_print_times`
and writes a mark into the kernel's log before each sleep, and afterwards replaces
`/run/mars/sleep-kernel-log` (root:wheel 0640, by rename) with one line of its own,
`mars-sleep: ACTION` (systemd's `SYSTEMD_SLEEP_ACTION`: `suspend`, `hibernate`, ...), then
every `dmesg` line since its mark (or since the kernel's own "entry" line, where
`printk.devkmsg=off` keeps the mark out). systemd-sleep runs its post hooks after a failed attempt
too, so the file's arrival is the one event for both a wake and a sleep that never happened
(which leaves no gap between the two clocks). An attempt the kernel turned down before
logging anything leaves only the mark, never the sleep before it. The watch needs `/run` to
exist when core starts; `/run/mars` may come later. A machine without the hook has no file
and no notice.

The lines read, as the kernel prints them (`drivers/base/power/main.c`,
`kernel/power/process.c`):

- `DRIVER DEVICE: PM: failed to VERB[ async| late| noirq]: error N`. `suspend`, `freeze` and
  `hibernate` are a device that stopped the sleep (also with -16, "busy": a pending wake
  event on that device, which is still why the laptop stayed on); `resume` and `restore` a
  device that didn't come back. `recover` and `thaw` are the kernel undoing a sleep that
  already failed, never the cause.
- `Freezing user space processes failed after N seconds (M tasks refusing to freeze, ...)`,
  then one `task:NAME state:... tgid:PID ...` line per thread, up to "Restarting tasks". The
  name is the thread's (a browser's "IPC I/O Child"), so each is shown by its process's name
  (`util::process_name`, as Activity shows it) while that process lives. The same message with "remaining
  freezable tasks" lists kernel threads; they are named too (`nfsd`, `cifsd`: what to search
  for). "aborted" in place of "failed" is a wake event cutting the freeze short, with every
  task not yet frozen listed: not a culprit. Hung-task reports print the same `task:` lines
  elsewhere in the log.
- `DRIVER DEVICE: PM: CALLBACK returned N after M usecs` (only with `pm_print_times`). Only
  callbacks with "resume" in their name count, added up per device: a device's noirq, early
  and resume phases run one after another, while different devices resume in parallel, so
  the slowest device is the wake's length and a sum across devices would be wrong. Only a
  log the hook marked `suspend` names a slow device: a hibernation thaws and restores
  through the same callbacks, and that isn't a wake someone waits on.

One culprit per sleep, the worst first: a device that stopped the sleep, tasks that wouldn't
freeze, a device that didn't come back, then the slowest device if it took 2 s or more. A
slow device is told once, until a sleep with no culprit or a restart of core (the same one
would be told at every wake); failures are told each time. The notice has its own key,
apart from the battery's sleep report: that one waits 10 s for the gauge and only follows a
sleep over 15 min on battery, this one follows any sleep attempt at once.

The kernel's log buffer (128 KiB by default) holds about one sleep with the timing lines
on. A longer one loses its oldest lines, the mark and the start of going to sleep; then the
hook keeps the whole buffer, all of it this sleep's, and the wake's lines, the newest, are
there.

A sleep that logind refuses because an app holds a sleep lock never reaches the kernel:
`mars-sleep` names the holders itself (logind's `ListInhibitors`, mode `block` or
`block-weak` on `sleep`), under the culprit notice's key, so the two replace each other.

## Game mode's hold

`gamemode.performance` (`gamemode`'s `performance`, INTERFACE.md 3.1e; no topic means down) is one more input to the mode the
situation asks for: the charger's remembered mode on AC, else performance while a game holds it,
else the remembered battery mode. The flag is read at start, as the power source is, then followed; a
change re-applies the mode only when it changes that answer, so on AC it does nothing, and an
unplug mid-game lands on performance through the plug path. The hold's writes are the daemon's
own (`forced`): never saved as `profile`, and without the OSD: a pill over the game each time
it takes or loses the focus is what game mode is there to spare. Not remembered because `profile` is the user's battery choice, read on every
unplug and start: holding it there would leave performance as the battery mode after the game,
and after a crash mid-game.

Whatever replaces performance on battery while the hold is on ends it until the flag drops: a
pick in the panel, Fn+F11, and also the saver's low-power. Then the flag's drop and a replug
leave that mode be (the pick is remembered as usual, so the drop has nothing to restore
anyway); the next flag rise, also on coming back to the game, holds again. Rejected: undoing the
pick when the flag drops, as a restore-on-exit would. The state is in memory only: a restart
mid-game holds again and forgets an earlier pick until the flag drops. A whole-core restart can
start power before gamemode publishes; it then applies the battery mode, and performance after.

## The input boost (boost.rs, util/wayland/input_use.rs)

In every mode the first key, click or touch puts every CPU's EPP at "performance", and 1.5 s
after the last one it goes back to the mode's own for the power source (daemon.rs gives it
the mode and the source after every turn, and it rests again when either changed, so pulling
the charger with the mode unchanged still moves it; a terminal opened in 107 ms at
"performance", 307 ms at Low power's hint, 2026-11-12). A wake from the boost also counts as a
wake for the daemon's sleep clock.

Two sources hold it, and it rests once neither does:
- Hyprland's `ext_idle_notifier_v1` version 2, input only (an idle inhibitor doesn't count as
  input), with a 1.5 s timeout: "resumed" at the first input, "idled" 1.5 s after the last, so
  steady typing never wakes core. No input device is opened, and so the `input` group isn't
  needed. The first input after a rest came 0.5 ms after the same event read from its device
  (3 keys, 2026-12-16). Input counts as in use when the signal is first asked for, as the
  protocol says nothing until the first rest. A compositor that hangs up leaves it resting and is
  asked again after 5 s, one without the protocol after 5 minutes.
- The touchpad's first contact, `hypr.touchpad` from the `mars-swipe` plugin: it counts up at the
  first contact and once a second while the touchpad stays in use, and each count holds the boost
  for another 1.5 s. Hyprland's own signal is 40 ms late for it (123 ms at p95, 17 touches,
  2026-12-16): Hyprland reacts to a finger only once it moves, taps or clicks. Without the plugin
  the boost starts there instead.

## Stay Awake (awake.rs)

The panel's Stay Awake holds the same logind idle inhibitor game mode takes
(`util/idle_inhibitor.rs`; why it stops every hypridle listener is in gamemode's CONTEXT), let
go while another person's desktop is in front: theirs decides when the computer rests. A
closed lid still sleeps: only `idle` is blocked. The end is wall-clock, rechecked at least once
a minute, so a suspend can't stretch a timed one (the same rule as notify's timed DND). It is
kept in `power-awake.json` in core's runtime dir, so a core restart or redeploy takes it back,
and a reboot forgets it: an "until turned off" left on must not keep the next boot from
sleeping. Only a core that may act takes it or restores it.

Holds on sleep (`power.inhibit`, `power.inhibitors`): holds/CONTEXT.md.
