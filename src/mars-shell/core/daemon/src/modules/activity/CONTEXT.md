# activity

What runs and what it costs, for Settings > Activity: topic `activity` and the `activity.*`
commands (INTERFACE 3.1m).

## Nothing runs once nobody has looked for a minute

The module samples while some client subscribes to `activity` and for a minute after the last
one goes (`KEPT_UNWATCHED`): the hub's `Hub::subscribed(topic)` watch says when the first
client comes and the last one goes (the hub tells modules about topics with arguments only,
through `topic.open`/`topic.close`). The page unsubscribes whenever it leaves the screen, a
workspace switch included, and what an app did meanwhile is what the user comes back to see;
the minute bounds what an unseen page costs at 60 ticks. Opening reads the machine's specs
(the GPU and NPU names through `util::pci`) once and opens the energy estimate; closing drops both, and from then on there is no timer
and no read. The last value stays in the topic, so the next subscriber sees it before the
first fresh tick replaces it.

## Where the numbers come from

- Cgroups of the user manager (`/sys/fs/cgroup/user.slice/user-UID.slice/user@UID.service`)
  and of the system manager (`/sys/fs/cgroup/system.slice`, for a feature's `system_units`).
  `cpu.stat`, `memory.stat` and `cgroup.procs` there are world-readable, so root units count
  without a helper. A unit that isn't running has no folder and counts as 0.
- CPU: `usage_usec` of `cpu.stat` (it includes child cgroups), as a share of all CPU threads.
  A share needs two readings of a cgroup, kept per cgroup: one that joins a row counts from its
  second reading, one that leaves takes nothing with it, and a row is capped at every thread
  busy. A row that leaves cgroups out (`counted_elsewhere`) shows no new value on the tick one
  of them is first read: that tick's work is in the parent's counter and can't be told apart.
- An app that stays busy (`busy.rs`, `kept_busy`): only rows that can quit, and not the one the
  open game runs in (`gamemode`'s `playing.pid`): a game is meant to. A tick counts as work
  when the row used 0.9 of a thread or more in it (the tick's own CPU time, not the smoothed
  share, which stays up for seconds after the work ends). Up to 3 s below that is a pause: the
  count stays but gets no time; a longer one starts it over. After 20 s of work the app is named
  if it is the busiest row of all, by the smoothed share the page shows; it stays named until it
  ends or some row uses twice as much, so two alike don't take turns. A row that works harder
  hides the name, not the time counted. Only ticks seen count: a process's CPU time over its age
  can't tell steady work from an old burst on many threads, so nothing is guessed from before
  the first look. When watching ends the topic's `kept_busy` goes null, or the next look would
  first show an old claim.
- Memory: `anon` + `kernel` of `memory.stat`, not `memory.current`: that includes file cache,
  which read 6.5 GB for dictation, most of it its model files in the page cache.
- GPU: DRM fdinfo (the kernel's `drm-usage-stats`) of every process in the cgroup tree
  (`cgroup.procs` is per folder, so the tree is walked). Only descriptors whose link points into
  `/dev/dri/` count: a browser has hundreds of processes with ~100 descriptors each, and
  looking at every link of every process took 20 ms. So the links are looked at once for a new
  process (every new process on the first GPU read after the page opens, so GPU is complete at
  once; later at most 12 new processes a tick, the rest on the next GPU read). A known process
  is looked at again a minute after its last look, or 10 s after it when its open descriptor
  count changed (a browser's changes on nearly every read, so a change alone is no trigger).
  The count is the size `stat` gives `/proc/PID/fd` (Linux 6.2+): one cheap call per process
  per GPU read, so a process that opens the GPU late shows up within about 10 s. A kernel that
  gives 0 there leaves the minute as the only trigger. At most 8 are looked at again per GPU
  read, those looked at longest ago first: browser processes open and close files all the time, and in row
  order they would use up the 8 every read and a later row would never get its turn.
  The scan reads each DRM descriptor's fdinfo once and keeps one descriptor per
  `drm-client-id` (several descriptors of a process are often one client), so a GPU read opens
  one fdinfo per client, and a client already read for another process that tick is not read
  again. fdinfo is dear: on xe, showing it reads a GPU timestamp (~0.2 ms each, and it can wake
  the GT), so GPU is read only on layout ticks (every 3 s) and shown as the mean over those 3 s,
  held between reads; it is not averaged again.
  Each `drm-client-id` (per device) counts once per row: a forked process
  shares its parent's client. An engine's share: xe gives
  `drm-cycles-E` / `drm-total-cycles-E` (GPU timestamp cycles), i915 and amdgpu give
  `drm-engine-E` in ns against wall time; both divided by `drm-engine-capacity-E` when an engine
  class has several instances. A set of clients (a row, an account, a heavy process, the
  machine) adds its shares per device and engine, each engine capped at fully busy, and shows
  the busiest engine of any device: the compositor at 30% of render beside a player at 40% of
  video is 40%, not 70%, and two GPUs are never added into one figure.
  GPU memory is every `drm-resident-REGION` summed (on an iGPU the GTT region is system RAM the
  GPU holds); rows show that. Resident includes buffers shared with another client
  (`drm-shared-REGION`), so a window buffer the compositor imported is held by both. The machine
  total counts it once: resident minus half the shared, assuming a shared buffer has two
  holders (its app and the compositor); it is an estimate (a third holder, or a holder that
  was not read, moves it by half a buffer). Shared also counts buffers that are not resident,
  so a client's shared is taken as no more than its resident. A root process's fdinfo is not
  readable: no GPU for system units, none of them use it.
- CPU (each row's and the machine's) shows an exponential mean with a 4 s time constant: a
  3-tick mean that dropped to 0 on any quiet tick made bursty rows flicker between 0 and a
  number. Below 0.05% it shows 0. Memory and GPU are shown as read.
- Levels (memory, GPU, and the heavy processes below) are read only on layout ticks (every 3 s):
  `memory.stat` is the dearest file here (the kernel flushes its counters on each read), and
  `/proc/PID/stat`+`statm` of every app process cost 2.5 ms a tick. A heavy process's CPU and
  GPU are its mean over those 3 s, not a mean of ticks. CPU per row comes from `cpu.stat` every
  tick.
- Every file read of a tick (rows, counters, `/proc/stat`, the energy meters, the battery) runs
  on the blocking pool: a battery read goes through firmware and can take milliseconds.

## Rows

The rows and their processes (`cgroup.procs`, the app scopes, the catalog and off list) are
laid out again every 3 s and after each command, not each tick; a tick reads only the
counters of what the last layout found.

- Features come from the catalog `$MARS_PREFIX/share/mars/features.toml`: the feature's slice, plus
  any of its `units` found elsewhere under `app.slice` (a unit not yet moved into its slice
  still counts as the feature, not as an app), plus any app scope whose program (identifier
  without its random suffix) is one its `start` commands run: helpers Hyprland started before
  the slices existed (`app-Hyprland-mars\x2dcaret-HASH.scope`, cliphist's `wl-paste`) stay
  there until the next login. A command's programs are its first word and the word after
  `-c`, `exec`, `;`, `&&`, `||` and `|`. `core` is mars-core.service; `shell` is
  mars-ui.service (both in session.slice since the oomd rules, still found in app.slice too).
  Settings is its own `mars-ui --app settings` process in its own app scope, so it is an app row
  like any other, gone when its window closes and the process quits.
- Apps: every other `app-*.scope`/`app-*.service` under `app.slice` (at any slice depth). The
  unit name gives an identifier (escapes decoded, `app-`, the launcher put first (the desktop
  name, or `flatpak`) and focus's `-work-N` parts removed); the app is the first that
  `installed_apps` knows among the identifier and its shorter dash-cut forms
  (`ghostty-transient-1089009` finds `ghostty`), then the classes of its windows, then the
  executable of its first process. The identifier goes first because an app started from a
  terminal lives in the terminal's scope: by windows first, the terminal's row took the name
  of whichever window Hyprland listed first. Windows still name scopes whose identifier is no
  installed app (`app-com.microsoft.VSCode-2498.scope` is `code`).
  `installed_apps` also knows an app by the program its `Exec` starts, so VS Code started from
  Hyprland (`app-Hyprland-code-HASH.scope`, no window of its own) joins the row of its windowed
  scope: rows are keyed by the app, so two scopes of one app are one row. focus's `<scope>-work-N.scope` take their
  parent scope's row. A unit that resolves to no installed app and has no window is a system
  row: a background program (hypridle), not an app. Identifiers starting `mars-` are never apps.
- System: session.slice (Hyprland's `wayland-wm@` unit is "Desktop", with mars-core's helpers that somebody waits for; pipewire, wireplumber and
  pipewire-pulse are one "Sound" row; every `xdg-desktop-portal*` unit, also the GTK one in
  app.slice, is "Portals"), background.slice as one row, and any other user unit by its name.
  Only Sound and Portals restart. Hyprland and mars-core never do. Two rows close the group so
  the groups add up to the machine: `services` ("System services") is the system manager's
  system.slice less the units a feature counts, its busy units as children; `other` ("Other")
  is the rest of the cgroup tree (the kernel's own work, TTY/SSH logins). Another person signed in
  is a row of their own (`person/UID`, "Bob, signed in"), their whole `user-UID.slice` as one figure: which
  apps they run is theirs. None of these lists processes or acts.
- An app's children are its windows (Hyprland clients whose pid is in its cgroups) and its
  processes over 1% CPU or 100 MB that own no window.
- The kernel keeps 15 bytes of a process's name (`comm`). A name that long is completed from
  the command line when the program's file name starts with it; a process that renamed itself
  (a browser's "Isolated Web Co") has nowhere to read the rest from, and shows with "…" so it
  doesn't read as the whole name. A name of exactly 15 bytes that a process set itself gets the
  mark too: the two can't be told apart.

## The last minute

- Each gauge (CPU, Memory, GPU) keeps one moment per tick, at most 60, as
  `summary.<gauge>.last_minute` (oldest first). It lives in the sampling, so it goes on
  through a look away of under a minute and starts empty after a longer one.
- The first tick after opening has no interval (no CPU or counter deltas yet) and records
  nothing for any gauge, so the three lists stay the same length and an index is seconds ago.
- A moment's top is the row with the largest CPU share, memory or GPU share that tick, in the
  unit its row shows (percent of the machine, bytes, percent); none when every row reads 0.
  A row's memory and GPU are read every 3 s, so those tops hold between layout ticks.

## Disk, network, temperature

- Disk: summed over `/sys/block` entries that have a `device` link. loop, zram, dm and md
  devices have none: a dm or md device repeats its disks' bytes, zram is memory.
- Network: `/sys/class/net` entries with a `device` link. lo, VPN tunnels and bridges have
  none, and counting a tunnel would count each packet twice (once in it, once on the card).
- The disk and interface lists, the CPU sensor's input file and the `scaling_cur_freq` files
  are found once when the page opens; a tick reads only those files. A disk or adapter plugged
  in while the page is open shows after reopening; a counter that goes backwards (one
  unplugged) counts as nothing moved for that tick.
- Clock speed is the mean of every thread's `scaling_cur_freq`.
- No disk use per app: the user session's cgroups have only the `cpu`, `memory` and `pids`
  controllers, so there is no `io.stat` to read.

## Detail

A feature row's `detail` comes from the topics core already holds (`Hub::get` each tick), never
from asking a service: devices from `link` (linked devices, the noun from `link.bar`'s glyph),
VPN from `vpn.kind`, camera from `camera.service` ("Not running" while core can't reach the service), `camera.off` and whether any of `camera.cameras` is `live`,
dictation from `dictate.pill.mode`, inbox from
the `inbox.services` rows, Depth effects from `depth.model` ("Connection needed" while
`offline`, nothing while it downloads: that ends on its own). A topic no module publishes (a dev
core running only `activity`) leaves it null. The page shows `detail` ahead of "Counted in Mars
core", so a feature without a slice (Depth effects) can still say it. A feature with neither a
slice nor `system_units` is counted in Mars core; one that is only a system service (the
camera's `mars-camera.service`, run as its own user) is measured from that unit's cgroup.

## Quitting

- Quit asks each of the row's windows to close. A row with no window (a tray app, or one that
  hid to the tray when its window closed) is asked to end instead: SIGTERM to every process of
  each of its units, so a second Quit ends an app that hid. The reply is `closed` (windows
  asked) and `asked_to_end`.
- Force quit is SIGKILL to the whole unit tree (`KillUnit` with `all`).
- Every window and unit is tried; one already gone doesn't stop the rest, and the first failure
  is what the command reports.

## Switching features

- The off list (`[features] off` in settings.toml) is written by core only, read by setup.sh
  and autostart.lua. The one exception: setup.sh's first run on a machine new to Mars writes
  `off = ["dictation"]` when settings.toml has no `[features]` yet (dictation is opt-in).
- Off: `DisableUnitFiles` + `StopUnit` over the user manager's D-Bus for the feature's units;
  a templated unit (`mars-inbox@*.service`) means every loaded instance
  (`ListUnitsByPatterns`), and each of those is put on the off list as `inbox/<name>` too, so
  turning the feature on again knows which accounts to bring back (on enables every instance
  on the off list and clears them). A feature with `start` commands has its slice stopped. Each
  of its `core_modules` gets `$XDG_RUNTIME_DIR/mars/<module>-off`, the file focus already
  follows; core puts those back from the off list before any module starts (the runtime dir is
  gone after a reboot, and a module reading its file first would see the feature on).
- systemd counts a unit file that is itself a symlink in `$XDG_CONFIG_HOME/systemd/user` as
  linked, and `DisableUnitFiles` removes a linked unit's file along with its `.wants` links.
  Every Mars unit file is such a link (stow), so a plain disable left "no such unit" for the
  next "on". The links read before the call that its reply lists as unlinked are put back with
  the same target text, so stow still owns them; a link whose name differs from its target's
  is an alias that enabling made, and stays removed. No reload is needed: the manager finds the
  file again on the next start.
- A plan runs step by step. A step that fails leaves the off list as it was before that step
  and the earlier steps written, and the row's "stopping"/"starting" ends with the refusal.
- On: `EnableUnitFiles` + `StartUnit`, `start` commands run as apps in `<slice>` (spawn's scope),
  module files removed. Features it `requires` that are off come on first. An account of a
  feature that is off is refused, as its switch on the page is: turning the feature on for it
  would bring every other account back too.
- Either way each of the feature's `core_modules` whose file really appeared or went is then
  told `<module>.switched {}`, so one that must act at once (depth's model download, focus
  putting boosts back) doesn't wait for its next look at the file. Switching a feature to the
  state it is already in tells no one: a repeated "on" must not restart depth's download.
- Off for a feature others `require` answers `required` with `detail.dependents` unless the
  request says `with_dependents` (the page asks the user first); then they go off first.
- Installed extensions are feature rows too (`extensions.rs`), made from the `ext` topic's rows
  (their `surface` is the row id, `unit` and `slice` are taken as published), not the catalog:
  their on/off is the ext module's (`[extensions] off`), so `activity.feature` for one of those
  ids asks `ext.switch` and none of the above applies. Their slice sits below
  `app-mars\x2dextensions.slice` (a dash in a slice name is a level to systemd), so a slice's
  folder is found level by level.

## Memory kills (memory_kill.rs)

systemd-oomd may kill from app.slice and background.slice only (their slice.d drop-ins in
mars/.config/systemd/user; limits in root/etc/systemd/oomd.conf.d). The one exception to
"nothing runs while nobody looks": an acting core keeps one `journalctl --user --follow` open on
two message ids, so a kill becomes a notification without polling. The user manager logs
`d989611b…` (systemd-oomd killed N processes, `USER_UNIT`) and, when the unit stops, `ae8f7b86…`
(its resources, `MEMORY_PEAK` and `MEMORY_SWAP_PEAK`, summed for "it was using"). oomd's own log
says nothing the user journal doesn't, and a unit's properties are gone by the time D-Bus would
tell us. A unit that doesn't stop within 5 s is told without a size. Names: an app scope by
the same lookup as its row (a `-work-` scope is "a task in" its app, which stays open);
anything else by the program in its "Started [systemd-run] …" message (the build shims'
scopes), else its unit name.

## Energy (energy.rs, energy/)

No meter per process exists; row watts are always estimates and the summary keeps measured and
estimated apart.

### Meters, picked at open
1. The package, from root's `mars-energy.socket` through `util::package_energy::read_once`
   (protocol, zones and rate limit: `util/CONTEXT.md`), read first inside the tick (it runs on
   a blocking thread) and tagged with it. The tick's CPU mark is taken right after the reply and
   its time moved on by how long the reply took, so a slow or throttled reply stretches the
   CPU interval and the energy interval alike, and the split divides this tick's watts among
   this tick's rows. A failed read drops the last reading, so the next pairs with nothing.
   The tests' made-up seconds take no time to read (`tick_with`), or the machine's load would show
   in the watts.
2. The machine's batteries (`util::battery`) while `Discharging`: their rate in watts. Whole
   machine, but the EC updates it every few seconds.
3. None: watts are null, levels come from the model's prior rates alone.

The core/uncore/dram subzones and perf's `power/energy-{cores,gpu,ram}` read the same MSRs;
on Lunar Lake they stay at 0, so nothing splits processor from graphics. The socket publishes
the subzones anyway for machines where they count.

### Attribution
- `total = package + rest`, `rest = battery draw − package` only while discharging (the
  screen, Wi-Fi, disk: nothing a row causes that we can see). Without a package meter the
  battery draw is the base instead.
- Idle floor: the 5th percentile of the quiet samples (under half a busy core, a tenth of a busy
  GPU) among the last 1800 package samples (30 min of open page). A page opened during a long
  build must not learn the build as idle, so busy samples never make that percentile.
- Until ten quiet samples exist (a machine that builds all day may never have them), the floor
  is the intercept of the fit below, held under the lowest watts among those samples. It moves
  as slowly as the fit forgets. A per-tick guess (the measured watts less the
  rates times the busy cores) made the fit learn from its own guess, so the floor comes from
  quiet samples. Before ten samples of any kind, the per-tick guess with the prior rates stands in.
  Samples are saved per machine with the fit in `~/.local/state/mars/energy-model.json`, apart
  for each meter kind (package, battery): their floors differ. A file from before the
  intercept fit loads with an empty fit.
- Model `W = idle + a·busy_cores + b·busy_gpus`, fitted against the meter with exponentially
  forgotten least squares (0.998 per sample; with the intercept while the floor is unknown,
  against `W − floor` once it is known) and a ridge pull towards priors (a = 4 W per busy
  core, b = 8 W per busy GPU, weight of 5 samples), so a fresh machine starts sane and an idle
  stretch cannot blow the fit up. a, b ≥ 0. Machine-wide CPU comes from `/proc/stat`, GPU
  from the rows.
- Each tick the base minus the floor is split over rows by `a·cpu_s + b·gpu_s` and scaled so
  rows + idle == base exactly; a tick with no row activity gives it all to idle. Rows show the
  10 s mean; a tick where a row spent no CPU and no GPU shows exactly 0. The summary's numbers
  are 10 s means too, so idle + rows == package holds for the shown values (a row that ended
  inside the window takes its share with it).
- `fit_error_w`: |mean predicted − mean measured| package watts over the window.
- Levels: none = 0, low < 0.5 W, medium < 2 W, high ≥ 2 W (10 s mean). 0.5 W is a light
  background task (a tenth of a core); 2 W shortens a typical laptop's battery life by a
  quarter or more. Absolute watts, so a desktop reads the same scale.
- `since_open_percent`: measured row joules since open over `energy_full` (or
  `charge_full × voltage_min_design`).
- `hours_left` (discharging) and `hours_to_full` (charging, up to
  `charge_control_end_threshold` when the battery has one) divide by the 10 s mean of the
  battery's own rate.

### Accuracy (`energy/accuracy.rs`, an ignored test)
`known_loads_match_the_package_meter` (`cargo test -- --ignored`, 80 s) runs idle, one busy
core, idle, a Vulkan blur in ffmpeg and idle against the package meter on a fresh model.
- One busy core: package +4.8 W, its row claimed 2.1 W (-56%). Fitted a = 1.7 W per busy
  core: background threads at low clocks cost far less per CPU second than one thread at
  turbo, and a linear model in CPU seconds cannot tell them apart.
- GPU blur: package +12.7 W, its row claimed 10.4 W (-18%); b = 11.5 W per busy GPU.
- Verdict: per-row watts were 18-56% off, so rows show Low / Medium / High; the watts stay for
  the info view.
