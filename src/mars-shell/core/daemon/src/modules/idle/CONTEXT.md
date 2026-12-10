# idle (idle.rs, INTERFACE 3.14a)

Settings > Lock & Sleep: how long the desktop waits before it dims, locks, turns the screen off
and sleeps, and what a shut lid does with no other screen.

- hypridle does the waiting. The tracked hypr/.config/hypr/hypridle.conf keeps `general {}` and
  `source = ~/.config/hypr/idle-steps.conf`; core writes that file's listeners from `[idle]`.
  hypridle 0.1.8 registers its own `source` handler (src/config/ConfigManager.cpp: glob with
  `~`, relative to the including file, nested parsing); hyprlang alone has none. A sourced file
  that is missing is a config error, and a file with no listener never locks (a dev or observing
  core never writes it), so setup.sh writes a new one from `mars-core --print-idle-steps` (the
  default steps, handled in main.rs before the options); before the first build installs
  mars-core it writes a stand-in line and swaps it for the steps once the build is done. Core
  still rewrites the file from the settings at its start. The default steps live only in
  `Step::default_after` (the test `nothing_saved_gives_todays_steps` pins the file they give
  on a physical machine).
- In a virtual machine the default of sleep is never (`Machine`, machine.rs): a suspended
  guest is a frozen window that most hypervisors don't wake on a key or a click, and the host
  does its own power saving. It is the default only: a saved time is kept, and the page offers
  the times as elsewhere. `systemd-detect-virt --vm` (the hypervisor's CPUID mark and the
  firmware's vendor, what systemd's own `ConditionVirtualization=` reads) is asked once, at
  core's start and by `--print-idle-steps`; a machine where it can't run counts as physical.
  The lid, the power key and Sleep in the session panel sleep in a virtual machine too.
- The file is per machine like monitors.lua: gitignored in the repo, linked into ~/.config/hypr by
  stow, written through the link (`util::atomic_file::written_if_changed`, which says whether it
  wrote: only a write restarts hypridle).
- `idle.set` writes only the steps whose time changes (the page sends the later steps it
  raised), so a step left on its default keeps following the default.
- hypridle reads its config only at start, so a change try-restarts `hypridle.service`, which
  also starts its idle timers over. setup.sh's own restart watches only hypridle.conf: the
  steps file changes only through core, which has restarted it already.
- The listeners keep the commands the hand-written file had: the keyboard dims 3 s after the
  screen; lock and screen off skip while a player plays; sleep is `mars-idle-sleep`, which waits
  for the music and for a Claude session at work.
- The lid is `mars-clamshell`'s (arrangement/CONTEXT.md, "The lid boundary"; autostart.lua holds
  logind's handle-lid-switch inhibitor). Core only keeps `lid`; the script reads settings.toml at
  each lid event. With another screen connected, Settings > Arrangement's own lid choice decides.
- Battery levels live in `[battery]`, not `[idle]`, and publish only where `charge::has_battery`
  (read once at start), with `choices` (`charge::WARN_AT_CHOICES`, `SAVER_BELOW_CHOICES`), the
  lists Settings offers. `starting_battery_levels` reads the topic, else settings.toml by the
  same rule, off the runtime (claude's sleep rule asks it at each check). `ChosenLevel` follows
  them for power (all levels: watch, bar `low`) and for the `low` of Bluetooth and link device
  rows (`warn_at` only): a start read, then `changed()` yields a level only when it differs, so
  a change needs no restart and the first minutes never use the wrong level. Bluetooth and link
  re-publish on a `warn_at` change only when a device with a battery is held. "Save power below" is 0 (off), 20 or 30: 10 is
  critical's level. mars-idle-sleep's "low
  battery sleeps anyway" is the same rule as claude's, so it reads `warn_at` from settings.toml
  itself; it keeps no list (core writes only listed levels), taking any whole 1-100, else 20. Critical stays `charge::CRITICAL_AT`; the warning's list starts
  above it. Devices use only `warn_at`, never the saver: one level, no setting of their own.
