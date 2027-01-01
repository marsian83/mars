# mars-core

The shell's system daemon (INTERFACE.md). One tokio thread runs the hub and every module; a
module's panic ends only that module's task and the supervisor restarts it. Module code lives
in `modules/`; this folder is the host around it. The hub has its own `hub/CONTEXT.md`.

## Start-up order (main.rs)

- Two first arguments run something else and exit before the options: `helper` (the helper
  child) and `--print-idle-steps` (hypridle's default steps, for setup.sh; idle/CONTEXT.md).
- systemd's variables are read and removed, and the dev/test scratch dirs exported, before any
  thread exists: changing the environment is only sound then.
- The blocking pool's threads go after 10 s idle, so an idle core has none (INTERFACE 5.1).
- Each socket file is removed on exit only if core made it; one systemd passed in stays.
- The last thing before exit is `hang_up::on_all_but_files_and_folders`: every fd above the
  standard streams that isn't a regular file or a directory (sockets, pipes, FIFOs, devices,
  event fds) is pointed at an `O_PATH` handle, which lets go of what it named exactly as the
  exit would. A thread parked on a hung mount (a FUSE server that took the request and never
  answers, or a lookup waiting behind one) cannot be killed, so the process stays a zombie
  whose fd table stays open: the session bus would go on holding its names and its polkit
  agent registration (the next core is refused both), logind an inhibitor, helpers their
  stdin. The numbers stay taken and the stand-in refuses every read and write, so a thread
  still working in that last moment gets an error and never reaches a file another thread
  just opened. Files and folders are left alone so a write, a rename or a file lock in flight
  behaves as it always did at exit. A panic in `run` is caught and takes the same way out
  (exit code 101): unwinding would drop the runtime, which waits for the parked thread
  forever. A poisoned hub, outbox or mailbox lock takes it too (`util::held_or_restart`):
  what it guards may be half-changed, and every later lock would panic again. A core that is
  killed outright, or aborted by the watchdog, runs none of this.
- The state directory is 0700 and each socket in it 0600; the peer's uid is checked per
  connection as well.

## Profiles (options.rs, INTERFACE 8.1)

- live: `$XDG_RUNTIME_DIR/mars/core.sock` (or `MARS_CORE_DIR`), the front door at
  `$XDG_RUNTIME_DIR/mars-shell.sock`, the pidfile `$XDG_RUNTIME_DIR/mars-core.pid`.
- dev: everything under `$XDG_RUNTIME_DIR/mars-dev/` (or `--dir`), beside the live shell, in
  observe mode: commands that would change the system answer `denied`, except for modules
  named by `--allow`.
- test: everything under `--dir`; the test modules unless `--modules`; it dies with the process
  that started it (the parent-death signal) and its stall check runs every 200 ms.
- Dev and test move `XDG_STATE_HOME` and `XDG_CACHE_HOME` to a scratch place under their dir, so
  modules and their children never write the live shell's files. The user's own value stays in
  `MARS_CORE_USER_<VAR>` for a reader that must see the real thing (cliphist's history lives in
  `XDG_CACHE_HOME`): `options::user_dir`.
- A dev core allowed to act for power refuses a `MARS_POWER_STATE_DIR` outside its own dir:
  the side-by-side runs point it at the live `~/.local/state/mars`, which is fine only while
  power observes.

## Connections (conn.rs, listen.rs)

- The first line must be `hello`: a wrong `proto` gets `bye why=proto` with core's number, an
  unknown role `bye why=role`, anything else `bye why=hello`. A client built differently from
  core is only logged.
- A role is a claim any process of the user can make, so a live core checks the shell's
  (`role_check.rs`): `ui` and `locker` only for the peer whose pid (SO_PEERCRED, taken at
  connect) is `mars-ui.service`'s MainPID. Otherwise a program could replace the shell, answer
  its prompts, or open Lens and read the screen through core's own capture, which the privacy
  indicator doesn't show. The pid can't be another process's while mars-ui lives, and a mars-ui
  started by hand outside the unit is refused. Dev and test cores keep the claim: their shells
  and test clients are no unit's.
- Each connection also keeps the peer's pidfd (`SO_PEERPIDFD`, Linux 6.5; `util/peer_pidfd.rs`,
  as rustix has no call for it), taken from the socket itself, so it is the process that
  connected even if that one has since ended and its pid is someone else's: a pidfd whose
  process is gone reads as no pid (`util::pidfd_pid`, `/proc/self/fdinfo`'s `Pid:` is -1).
  `Hub::peer_pidfd(client)` hands it to a module that must know who sent a command (the
  Store's firmware rule); a kernel without the option gives no pidfd, and those modules refuse
  (`peer_pidfd::kernel_support` tells that case apart, so the refusal can say why).
- The reader never waits for a command to finish (modules answer through the client's outbox),
  so one slow command doesn't hold up the next.
- The pidfile allows one core per directory: a pidfile naming a live `mars-core` other than
  this one refuses the start. A socket that still answers is never taken over; a stale file is.
- Accept and receive errors (EMFILE and the like) wait 100 ms so the loop doesn't spin.

## The front door (front.rs, INTERFACE 2.10)

A datagram socket (words joined by NUL, at most 4096 bytes) that `mars-shell-send`, the key
bindings, setup.sh and mars-dictate write to. Datagrams are
handled in arrival order; each is also told on `core.front` (`{words, to}`), so
`mars-core-ctl sub core.front` shows where each went. A front door that something still
receives on (another core) is never taken. `open setup` first tells setup
to clear its dismissed flag, then the ui opens it. Words for a module go as
`MODULE.front {words}`: in order, no reply, never coalesced (held keys must all arrive).

## Mailboxes (mailbox.rs, INTERFACE 2.4, 2.7)

- Commands to one module run in the order sent. Fire-and-forget commands (no id) are
  latest-wins: one that finds an earlier unprocessed one with the same key (`Module::latest_key`:
  the verb, or the verb and its target) takes its place. A module may give no key for a verb whose every command counts (the OSD's key
  presses and wheel steps), and those queue in order. 64 waiting means `err busy`.
- A mailbox is open from its module's declaration on: what is sent before the module's first run
  waits for it. While the module restarts, and once it has finished, commands are refused
  (`unavailable`). `Hub::tell` is true only if the mailbox took the command, so a module that
  remembers having told something (a network asked about, a note counted) remembers it only then.
- Exactly one reply for every command with an id: a `Reply` dropped unsent (the module panicked
  or forgot) answers `err internal`; the timer per command (`Module::timeout`, 30 s unless the
  module says otherwise, none for one waiting on the user) answers `err timeout`. Whichever
  comes first wins; a late answer is dropped. A forwarded command keeps its first timer.
- The hub's own notes (`topic.open`, `topic.close`) are never refused or merged.

## Modules (module.rs, supervisor.rs, INTERFACE 5.2)

- A module keeps its state inside its task, so a restart starts clean. It never calls another
  module: it reads their topics from the hub and sends them commands.
- Days and times are in `util::machine_zone(hub)`: the `region` topic's zone, the system's until it
  says one. It is read where it is used; a module whose published rows hold a day or a time also
  follows `region` and publishes them again (calendar, display, inbox).
- A topic name ending in `/*` declares a family with arguments (`hypr.bar/*` →
  `hypr.bar/eDP-1`): one exists while someone follows it, and the module hears
  `topic.open {topic, args}` and `topic.close {topic}`. After a restart it hears `topic.open`
  again for every one still followed.
- A failed or panicked module is logged, marked `restarting` in `core.modules`, its waiting
  commands are answered `unavailable`, its state and list topics turn `ready: false`, and it
  starts again after 1 s, doubling to 60 s; a run longer than a minute resets the backoff.

## Stall detector (stall.rs, INTERFACE 5.2)

Every task core runs is wrapped so each poll records which task holds the loop thread and since
when; a small thread looks every 7.5 s and logs a poll longer than a second, once per poll. The
watchdog (below) gets core restarted on a real hang; this says which module it was. The
record is restored on drop so a module's panic unwinding through a poll doesn't leave it
looking stuck.

The record is process-global (statics in stall.rs), the one global state core keeps on purpose:
it is a hook on every poll of every task, spawned from places that share no handle (hub,
mailboxes, connections, modules), and it is read from a plain thread that has no other way in.

## Blocking work

Module tasks share the one loop thread. Reading or writing a file's contents per event or per
command goes through `tokio::fs` or `spawn_blocking`; start-up before serving, a lone stat or
mkdir, and files on the runtime tmpfs stay inline. The touchpad reader, the stall checker
and the loop's watch are plain threads of their own, so their sleeps block nothing.

## systemd (systemd.rs, INTERFACE 5.5)

`Type=notify` without a crate: `READY=1` once serving, and socket activation (`LISTEN_FDS`
from fd 3, named `core` and `front` by the socket unit). Passed fds come inheritable and are made
close-on-exec. The variables are removed so programs core starts don't see them.

## Watchdog (loop_watch.rs, INTERFACE 5.5)

core watches its own loop. The unit's `WatchdogSec=` is the limit, but with `READY=1` core tells
systemd to stop its clock (`WATCHDOG_USEC=0`). A thread asks the loop for a sign of life, and when it
stays out sends `WATCHDOG=trigger`, which systemd treats as its own timeout: abort, then kill.

systemd's clock can't be used, because a sleep looks like a hang to it. For a sleep the whole user
slice is frozen, the user's systemd with it, while the monotonic clock runs on until the machine is
really suspended and again before the thaw: seconds on a slow disk, 100 s when a suspend is given up
twice. systemd knows about units it froze itself, not about being frozen. Awake again, it could look
at its clock before core had sent a sign of life, and killed it.

The watching thread is frozen with core, so it counts its own waits and not the time: one freeze
can only use up one of them, and the rest are time the loop had to answer. Don't replace them with
one long wait or a comparison of `Instant`s. A wider limit from `PrepareForSleep` until the wake was
the alternative: it needs a guess at how long a sleep may take, and a way back when no wake is told.

What this gives up: a core whose every thread stands still (`SIGSTOP`, a debugger) stays so, as from
inside that is a sleep. And systemd acts on a hang while core is stopping too, which its own clock
didn't.

A hang is reported after 5/6 to 7/6 of the limit. `tests/sleep-watchdog/run` freezes the real unit.

## Command log (cmdlog.rs, INTERFACE 5.3, 5.4)

Every command is logged at debug level (`MARS_CORE_LOG=debug`, or `mars_core::cmd=debug` for
these alone), with secrets replaced before the line is made: passwords, passphrases and PINs
never reach a log line. Any top-level argument named `secret`, `password`, `old` or `new` is
hidden for every verb, so a new verb can't leak. A few verbs carry a secret under another name:
the `text` of `prompt.answer`, of `hotspot.qr` (a join code holds the passphrase) and of a
sensitive `clipboard.copy`; and `inbox.call_method`, which passes D-Bus arguments through, so
any method about a password hides all of them.

## Command arguments (args.rs)

Four readers for a text argument, each with one rule: `text` is required and a string,
`filled_text` is also not blank (and comes back trimmed), `optional_text` is absent or null
for none and an error for any other type, `lenient_text` reads a wrong type as absent. All
errors are `bad_request` with "KEY: a string" or "KEY: not empty".
