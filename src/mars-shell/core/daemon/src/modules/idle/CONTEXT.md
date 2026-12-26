# idle (idle.rs, INTERFACE 3.14a)

Settings > Lock & Sleep: how long the desktop waits before it dims, locks, turns the screen off
and sleeps, what a shut lid does with no other screen, the power button, when a sleep
hibernates, and what the lock screen shows.

- hypridle does the waiting. The tracked hypr/.config/hypr/hypridle.conf keeps `general {}` and
  `source = ~/.config/hypr/idle-steps.conf`; core writes that file's listeners from the steps.
  hypridle 0.1.8 registers its own `source` handler (src/config/ConfigManager.cpp: glob with
  `~`, relative to the including file, nested parsing); hyprlang alone has none. A sourced file
  that is missing is a config error, and a file with no listener never locks (a dev or observing
  core never writes it), so setup.sh writes a new one from `mars-core --print-idle-steps` (the
  default steps, handled in main.rs before the options); before the first build installs
  mars-core it writes a stand-in line and swaps it for the steps once the build is done. Core
  still rewrites the file from the settings at its start. The default steps live only in
  `Step::default_after` (the test `a_desktop_has_only_the_charger_steps` pins the file they
  give on a desktop).
- In a virtual machine the default of sleep is never (`Machine`, machine.rs): a suspended
  guest is a frozen window that most hypervisors don't wake on a key or a click, and the host
  does its own power saving. It is the default only: a saved time is kept, and the page offers
  the times as elsewhere. `systemd-detect-virt --vm` (the hypervisor's CPUID mark and the
  firmware's vendor, what systemd's own `ConditionVirtualization=` reads) is asked once, at
  core's start and by `--print-idle-steps`; a machine where it can't run counts as physical.
  The lid and Sleep in the session panel sleep in a virtual machine too; the power key opens
  the power menu by default on a machine with no battery of its own, a VM included.
- The file is per machine like monitors.lua: gitignored in the repo, linked into ~/.config/hypr by
  stow, written through the link (`util::atomic_file::written_if_changed`, which says whether it
  wrote: only a write restarts hypridle).
- Two sets of steps, On battery and On charger (settings.toml `[idle.on_battery]`,
  `[idle.on_charger]`; protocol keys `on_battery`, `on_charger`, since `battery` already names
  the levels). A machine with no battery (`charge::has_battery`) has only the charger set: its
  file is one listener per step, as before the sets. `[idle]`'s own `dim`, `lock`,
  `screen_off`, `sleep` are what a core before the sets saved: they count for both sets
  (`IdleSetting::both`) until a set has its own, so a time someone picked stays on either
  source; core never writes them again. `lid` is the same: each
  set has its own, and an old `[idle] lid` counts for both.
- How the set in effect reaches hypridle: the file holds both, and the source is asked at each
  timeout, not followed. For each step, a listener at each set's time; one at a time when the
  step is due by then on only one source runs its command behind `mars-powered-by battery|
  charger &&` (an internal script, named by its full path `mars_prefix::libexec()`, so the
  file depends on no PATH; sysfs Mains `online`, the power module's rule), one due on both
  runs it plainly. The enum is idle's own `PoweredBy`, not the power module's: the power crate
  depends on this one (`ChosenLevel`), so idle can't name power's type without a cycle. So the sooner time acts only on its own source and the later on
  either: plugging in while dimmed leaves the dim (input undoes it, as always) and locks at
  the charger's time; unplugging after the battery's lock time locks at the charger's time at
  the latest. A step may run twice (the battery's then the later one); every command is
  idempotent (dim keeps its first level, the locker returns when locked). Beat: rewriting
  the file and restarting hypridle on each change of source (a restart forgets the steps
  already taken, so a dimmed or dark screen gets no on-resume, and turning screens back on
  from core would light a shut lid's), core following the source (a wake on every
  `power.battery` publish for nothing hypridle can't ask itself), and core driving
  ext-idle-notify (its timeouts are fixed per notification too, and it would have to take over
  hypridle's inhibitors and sleep lock).
- `idle.set` writes only the steps whose time changes (the page sends the other steps it
  moved), so a step left on its default keeps following the default.
- hypridle reads its config only at start, so a change try-restarts `hypridle.service`, which
  also starts its idle timers over. setup.sh's own restart watches only hypridle.conf: the
  steps file changes only through core, which has restarted it already.
- The listeners keep the commands the hand-written file had: the keyboard dims 3 s after the
  screen; the screen turns off 5 s after its time (`LOCK_DRAWN_WITHIN`), so at one shared time the
  lock is drawn before the screen goes dark; sleep is `mars-idle-sleep`, which tells
  power sleep is due (`send power idle-sleep`; power/holds/CONTEXT.md says what it waits for);
  coming back tells it `back`.
- The lid is the arrangement module's (arrangement/CONTEXT.md, "The lid"; autostart.lua holds
  logind's handle-lid-switch inhibitor). This module only keeps `lid`; arrangement asks
  `shut_lids` at each lid event. With another screen connected, Settings > Arrangement's own
  lid choice decides.
- Battery levels live in `[battery]`, not `[idle]`, and publish only where `charge::has_battery`
  (read once at start), with `choices` (`charge::WARN_AT_CHOICES`, `SAVER_BELOW_CHOICES`), the
  lists Settings offers. `starting_battery_levels` reads the topic, else settings.toml by the
  same rule, off the runtime. `ChosenLevel` follows
  them for power (all levels: watch, bar `low`) and for the `low` of Bluetooth and link device
  rows (`warn_at` only): a start read, then `changed()` yields a level only when it differs, so
  a change needs no restart and the first minutes never use the wrong level. Bluetooth and link
  re-publish on a `warn_at` change only when a device with a battery is held. "Low power mode at" is 0 (off), 20 or 30: 10 is
  critical's level. Critical stays `charge::CRITICAL_AT`; the warning's list starts
  above it. Devices use only `warn_at`, never the saver: one level, no setting of their own.
- Music never stops the lock (`playerctl` guards did until 2026-12-24: a laptop left playing
  stayed open for hours). It holds off only the sleep. Video still keeps the screen on: the
  player or browser holds an idle inhibitor, which hypridle heeds for every step.
- Once locked (`once_locked.rs`), core darkens the screens itself, not hypridle: its listeners
  count from the last input whether or not the session is locked, so a second time for "locked"
  has nowhere to go, and rewriting the file at each lock would restart its timers. The signal is
  `ext_idle_notifier_v1` heeding inhibitors, so a video or a call on the lock keeps the light.
  Stay Awake's inhibitor is logind's, which that protocol doesn't see, so its topic is followed.
  Every unlock lights the screens, dark by this or not: a fingerprint is no input to Hyprland,
  and hypridle's own screen-off step may have been the one that darkened them. A resume is
  arrangement's to light (arrangement/CONTEXT.md, "The lid"), which knows the lid and the other
  screens; here it only forgets that this darkened them, or the new watch's first "in use",
  which comes at once, would light the panel under a shut lid. The same holds for a return from
  behind another person's desktop; behind it, nothing here lights or darkens. There Hyprland can't
  set its screens: "on" fails, yet it counts them as on, and every later "on" does nothing, so the
  desktop comes back black for good (2026-12-25).
- Whether the page offers hibernation is read from the kernel and `/proc/swaps`, not asked of
  logind: `CanHibernate` also counts the swap free at that moment, so the row came and went with
  how full memory was at core's start.
- `hibernate_after` lives in root's drop-in because systemd-sleep reads it, not core. "Never" is
  `AllowSuspendThenHibernate=no`: `mars-sleep` then suspends, while Hibernate in the session
  sheet keeps working. The name `zz-mars-hibernate.conf` sorts after Mars's own `mars.conf`.
