# mars-core

The shell's system daemon: every piece of system logic as a module, one Unix socket for the
ui, the locker and scripts. The design is `INTERFACE.md`.

```
proto/     mars-core-proto: messages, framing, merge patches, list diffs, a mirror, a client
kit/       mars-core-kit: what every module is built on (the hub, mailboxes, the module
           contract, options, shared system code); its sources still sit in daemon/src
modules/   one crate per module that has moved out of the daemon (CONTEXT.md)
daemon/    mars-core: the supervisor, the front door, the registry, the other modules
testkit/   mars-core-testkit: what the tests of several crates share
ctl/       mars-core-ctl: sub | snap | call | topics
bench/     M1, M2, M6 (bench/run.sh), the Qt decoder for M1, the launcher's hot path,
           idle.py (wake-ups and PSS with every module)
goldens/   *.jsonl recorded from the old Python shell, kept as fixed expected outputs (read by the
           Rust tests); make_unicode.py writes the Unicode data media uses; snap_sysroot.py
           records this machine's power sysfs files as daemon/tests/fixtures/sysroot;
           calendar/*.ics are made-up calendars; daemon/tests/fixtures/http holds the media
           lookups' recorded answers
```

Modules: `mars-core-ctl topics` lists every topic, and INTERFACE.md section 3 describes each
module. The test profile also has `test` and `test2`.

A dev or test core keeps its own XDG_STATE_HOME and XDG_CACHE_HOME (options.rs); the readers
that must see the user's real ones (cliphist's history, the calendars' cache) get them through
`options::user_dir`.

Topics with arguments (`hypr.bar/eDP-1`, `inbox.thread/WhatsApp/...`) exist while someone
follows them; `topics` lists their families as `hypr.bar/*`. A `snap` with `"ready": false` is a
placeholder: the topic's module hasn't published it yet (or is restarting).

## Build and test

The build tree lives outside the repo, in `~/.cache/mars/core-target`:

```sh
cd src/mars-shell/core
make                     # cargo build --release --locked, into ~/.cache/mars/core-target
make test                # cargo test
# or by hand:
export CARGO_TARGET_DIR=$HOME/.cache/mars/core-target
cargo build --release && cargo test
```

`release` is what gets installed: thin LTO, and incremental, so a one-file edit rebuilds in
about a quarter of the time. `dev` is for everything else (builds, tests, lints): our own crates
unoptimised so a one-file edit rebuilds in seconds, dependencies optimised so tests that lean on
them (image, ONNX, text shaping) still run fast. One profile for all of it means a check, a test
and a build share every compiled file.

The tests start their own cores (`--profile test`, each in a temp directory, killed with the
test) and touch nothing of the session; the notify tests run their own `dbus-daemon` with a
minimal config; `tests/spawn.rs`'s cores have a PATH of fake programs only, so no real app is
ever started. A test core that starts apps (spawn, handlers, launcher, calendar, gamemode) gets a
private session bus with `tests/common/user_manager.rs`'s fake systemd manager: on the real bus it
would make real scopes, and with `/usr/bin` on its PATH start real programs on the desktop.
Measurements: `bench/run.sh` (M1, M2, M6); the launcher's hot path: `launcher SOCKET SEQ.json`
(from the target dir) against a dev core. Idle cost: `python3 -I bench/idle.py` (starts and stops
its own dev core).

## Run a dev core beside the live shell

```sh
T=$HOME/.cache/mars/core-target/release
$T/mars-core --profile dev &                     # everything in $XDG_RUNTIME_DIR/mars-dev/
$T/mars-core-ctl --dev topics                    # the catalog
$T/mars-core-ctl --dev snap theme
$T/mars-core-ctl --dev sub hypr.workspaces       # snapshot, then list ops as they come
$T/mars-core-ctl --dev sub --values hypr.clients   # the whole list after each change
$T/mars-core-ctl --dev call core.ping
kill $(cat $XDG_RUNTIME_DIR/mars-dev/core.pid)   # stop it (never pkill)
```

The dev core claims nothing: no bus names, no front door at the live path, no writes to the
live shell's files, only `j/` queries and the event stream of Hyprland, and it starts no extensions. It is in observe mode: commands that would change the system answer
`err denied` (`--allow MOD,...` lifts that per module, with the user there).

Notifications to the dev core's server (it never touches the live shell's):

```sh
$T/mars-core-ctl --dev sub --values notify.toasts &
gdbus call --session --dest org.mars.DevNotifications --object-path /org/freedesktop/Notifications \
  --method org.freedesktop.Notifications.Notify Test 0 '' 'Hello' 'Your code is 123456' '[]' '{}' 3000
```

Logs go to stderr: `MARS_CORE_LOG=debug` shows every command (secrets redacted);
`MARS_CORE_LOG=mars_core::cmd=debug` only those.

## From the shell with nc

The protocol is one JSON object per line, so `nc -U` and typing is a test:

```
$ nc -U $XDG_RUNTIME_DIR/mars-dev/core.sock
{"t":"hello","proto":1,"role":"ctl"}
{"t":"sub","id":"s1","topics":["theme","hypr.workspaces"]}
{"t":"cmd","id":"1","do":"core.ping"}
```

Core answers `welcome` (with the catalog), a `snap` per topic, `ok` for `s1`, then `ok` for
`1`, and from then on `set` / `list` lines as things change (switch a workspace). Ctrl-C ends it.

The front door (the old datagram words) of the dev core is `$XDG_RUNTIME_DIR/mars-dev/front.sock`;
`mars-core-ctl --dev sub core.front` shows where each datagram went:

```sh
python3 -c 'import os, socket, sys; socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM).sendto("\0".join(sys.argv[1:]).encode(), os.environ["XDG_RUNTIME_DIR"] + "/mars-dev/front.sock")' toggle calendar
```

## Profiles

| | sockets, pidfile | modules | acts |
|---|---|---|---|
| `live` (default) | `$XDG_RUNTIME_DIR/mars/core.sock`, front door `$XDG_RUNTIME_DIR/mars-shell.sock`, `mars-core.pid` | all | yes; refuses to start while another process owns the front door |
| `dev` | `$XDG_RUNTIME_DIR/mars-dev/{core,front}.sock`, `core.pid` | all | observe mode |
| `test` | `--dir PATH` | `test,test2` (or `--modules`) | yes (`--observe` to try observe mode) |

`MARS_CORE_PROFILE` sets the profile; `MARS_CORE_DIR` moves the live socket. Modules read
`XDG_CONFIG_HOME` (theme), `HYPRLAND_INSTANCE_SIGNATURE` (hypr). Under systemd (`mars-core.service`): `Type=notify` (READY; core keeps
`WatchdogSec` itself); sockets passed with fd names `core` and `front` also work (INTERFACE 2.1).

Core keeps the environment it started with, and D-Bus can start it at any moment. So
`mars-core.service` and `xdg-desktop-portal.service` (a drop-in) have an `ExecCondition` that
refuses a start while `graphical-session.target` is down: one asked for during a logout would
otherwise stay into the next login with the dead Hyprland's signature. A refused start
still counts toward the portal's `StartLimitBurst`, so `mars-first-login.service`, which runs before
each session, clears the count (`mars-core.service` has no limit). `Requisite=` is no substitute: its check job replaces the
target's queued stop, so one D-Bus call would cancel the logout. `tests/session/run` checks all of this.
