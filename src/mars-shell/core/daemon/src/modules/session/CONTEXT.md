# session: the read side

Whether the screen is locked, whose desktop is in front, and sleep and resume. Nothing here
touches PAM or the locker.

## Where "locked" comes from

- The compositor: Hyprland's `hyprland_lock_notifier_v1` (the protocol hypridle follows), spoken
  over a Wayland connection of our own (`util/wayland/`). It follows any ext-session-lock locker. `compositor_locked` is this one alone: a ui that starts
  while it is on (a crash, a deploy while locked) takes the lock over.
- Or a locker connected to core shows its `lock` surface (`ui.shown`).

The conversation: bind the notifier (version 1) and ask for a notification object; then its
`locked` (0) and `unlocked` (1) events, `locked` at once if the session is already locked and
nothing if it isn't, so a `wl_display.sync` follows the asking: its answer with no `locked`
before it means unlocked. No
surface, no seat, no input. A protocol error or a hang-up ends it.

State `compositor`: `notifier` while following it; `none` with no Wayland display (not tried
again), a compositor without the notifier (asked again after 5 min), or between tries (5 s).

## Several people (docs/adr/0008)

- `behind`: the seat shows another person's desktop (`seat.rs`: seat0's `ActiveSession`, read again
  on each of the seat's `PropertiesChanged`). Only your own desktop in front ends it: a text
  console, anyone's, or no session at all leaves it as it was. A read that fails is tried again
  after 5 s. So with one person `behind` is
  always false and nothing below happens.
- Unlocked while behind (Ctrl+Alt+F-key left it so, or its locker died) locks at once, and
  again every 10 s until it is. The lock screen only leaves locked. What isn't known yet at the start (`None`) is told to nobody.
- logind's `LockedHint` follows `compositor_locked`, from the live core only, and is told again
  after 5 s when logind didn't take it. The root helper
  `desktops` reads it: it shows no desktop, and leaves none, that isn't locked.
- `used.rs`: an unlock tells the root helper (`used`) when someone else was the last to use the
  computer; the next start may show that person's desktop. Being picked isn't enough: a desktop
  nobody signs in to must not be the one every start shows. With one person nothing is asked.
- `paused_units.rs` stops the user services that act on the whole computer while behind (all of
  them, running or not, so one that is starting stops too) and starts those that ran again in
  front; a unit that fails to is tried again after 5 s. Which ones is in `paused-units` in the core's own folder, so
  a core restarted in between still starts them, and one the person had stopped stays stopped.
- Others read it with `util::behind::is_behind`: power's background half ends and starts anew,
  arrangement leaves the shut lid alone, once_locked neither darkens
  nor lights: behind, Hyprland can't set its screens (arrangement/CONTEXT.md, "The lid").

## Sleep and resume

logind's `PrepareForSleep` on the system bus (true: going to sleep, false: woke up), a signal
only; nothing is asked of logind. On resume: `resumed` (ms timestamp) and the event
`session.resumed {ts}` on channel `session.events` (one name space for topics and channels, so
not `session` as INTERFACE 2.5 had it).

## Acting

`session.lock|sleep|logout|poweroff|hibernate` run a program, detached (own session,
stdio on /dev/null, reaped by core) and answer `{}` once it started: `mars-screen-lock`, `mars-sleep`, `uwsm stop`,
`systemctl poweroff`, `systemctl hibernate` (no panel button). No
confirmation step: the menu is the confirmation, and the ui sends after its 160 ms fade.
`denied` in observe mode; `--allow session` lets them act.

The two restarts, `session.reboot` (`systemctl reboot`) and `session.reboot_firmware`
(`systemctl reboot --firmware-setup`, for Secure Boot's rows), wait for systemctl's answer, so
a firmware that can't be asked to open its settings, or an inhibitor, comes back as systemctl's
words instead of nothing happening. Secure Boot's row shows that answer, and one model for both
keeps its two restart buttons alike. With another session logged in, logind asks polkit for a
password first, so the wait is the time a person has to type it (`PASSWORD_TYPED_WITHIN`, 5
min; not the root sockets' wait, which follows their units' timeouts), and the two verbs have
no command timeout. Each wait is its own task (`ctx.spawn`), as the followers
are, so the command loop never waits on one.
