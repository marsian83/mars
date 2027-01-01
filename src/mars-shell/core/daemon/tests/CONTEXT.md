# Integration tests

Each file here is its own test crate, run against a real `mars-core` binary started with
`--profile test` in a temp directory of its own (`common::Core`). The test profile sets the
parent-death signal, so a core never outlives the test that started it. Its `MARS_PREFIX` is an
empty folder unless the test passes its own: a test core never reads the machine's installed
data (`/usr/share/mars`), and a test that needs some builds a prefix holding just that. Its `HOME`
is an empty folder too, with the session's `XDG_*_HOME`
removed (they would win over `HOME`), unless the test passes its own: a test core acts, so on the user's folders it
would change their files. It reaches no web address through `http::from_env` unless the test passes its own
`MARS_CORE_HTTP_REPLAY`. `XDG_RUNTIME_DIR` is still the session's unless the test passes one.
`common::scratch()` is where that folder goes: `/dev/shm`, or the temp directory without one. Core waits for
the disk at every save, seconds on a busy one, and a test that waits 2 or 5 s would fail for it. A test that
waits for a save makes its own home there too. One about files, trash or drives keeps it on the disk:
`/dev/shm` is another drive.

## Conventions every test file follows

The top of each file, before anything else:

```rust
#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;
```

- `unwrap_used`: clippy's `allow-unwrap-in-tests` covers only `#[test]` functions, not the
  helpers beside them or in `common`. The crate-level `expect` covers both. It is always
  fulfilled because `common`'s helpers unwrap; keep at least one unwrap there, or every test
  crate's `expect` turns into an unfulfilled-expectation warning.
- `pub mod common`, not `mod common`: each test crate uses a different part of `common`, and
  `pub` keeps the parts it doesn't use from being reported as dead code (an `allow(dead_code)`
  would trip `allow_attributes`, and an `expect` would fail in a crate that uses it all).
- A file names what it tests in its own name and test names; it carries no header comment.
  Facts about the fakes it stands up (what a fake bus logs, which commands are refused) go in
  this file under the test's name, when the code can't show them.

## Fake programs

`common::logging_script(dir, NAME, body)` writes a shell script that appends `NAME ARGS...` to
`dir/calls` and then runs `body`; `common::calls(dir)` reads the lines back. Core feeds `wl-copy` on
stdin, so its script must read it (`wl_copy_logging_its_text`), or the copy fails when it ends first. A test that lets core
act puts such a folder first on PATH (or alone, when the scripts use only builtins), so wpctl,
brightnessctl, wtype, wl-copy, xdg-open and the like are never run for real. A test whose core
starts apps (spawn, handlers, launcher, calendar, gamemode) also gives it a private session bus
with `common::user_manager::FakeUserManager`, a fake systemd StartTransientUnit that records each
scope (and the held child's `/proc/PID/exe`, still mars-core's) and sends `JobRemoved`: on the
real bus core would make real scopes, and a test PATH with `/usr/bin` on it would start real
programs on the desktop. Units named with `refused` are refused.

## Timeouts

`common::next`, `until` and `eventually` take whole seconds (`secs: u64`): every call site passes
a small literal, and a `Duration` there would only add `Duration::from_secs` to each one. The
seconds are a limit for a slow machine, not a timing the test checks. Tests run at the builds' low
priority, where one program start can take a second: a wait for something that needs several of them
gets `GIVES_UP_AFTER`. A fake that a test writes behind (`brightnessctl`) logs its call last
(`script_logging_when_done`), or its own write can still come after the test's.

## audio.rs

Runs a private `pipewire` of the test's own (null sinks "Desk Speakers" twice, an "Effects" sink
with `node.link-group`, a "Desk Mic" source, a dummy driver, the "default" metadata; no
devices, nothing of the session's) and changes it with pw-cli and pw-metadata. The core reaches
it through a socket proxy that logs every request the core sends as (interface, opcode); it
learns bound objects' interfaces from the registry binds it sees go by. The test ends by
checking the core sent only reads: core hello (1), sync (2), pong (3), get_registry (5),
client update_properties (2), registry bind (1), Node/Device enum_params (2). Skipped, with a
line on stderr, where pipewire, pw-cli or pw-metadata isn't installed.

## calendar.rs

A config file and a cache of the test's own (`XDG_CONFIG_HOME`, `XDG_CACHE_HOME`), holding
made-up calendars dated from today, and the launcher's timers file in the core's state folder.
The test writes the second calendar's cache file itself, standing in for the calendar download
(the cache name is the SHA-256 of the `https://` form of a `webcal://` link). The events use
floating times, which core reads as local time. A topic with arguments
(`calendar.events/FROM/TO`) exists only while some client follows it, so a second client
follows it for the whole test while the first one subscribes and unsubscribes to read it. The
links hold the `secret` word, which must never appear in a topic. The core runs `--observe`, so
every acting verb answers `denied`.

## clipboard.rs

`cliphist` and `ffmpeg` are shell scripts put first on PATH; each appends its arguments to
`calls` in their folder, which is how the test tells a fresh read of the history from a
thumbnail served from the cache (two list reads, one decode, one ffmpeg over two openings).

## loop_watch.rs

The test is systemd: it holds `NOTIFY_SOCKET` and reads what core sends. Freezing is `SIGSTOP`, which
stops every thread of core as a sleep does. It says that a frozen core isn't reported, not
that the watch leaves the loop time to answer afterwards: that is timing here, and proven without a
clock in `src/loop_watch.rs`. That systemd acts on the messages, and that its own clock
stays out of it, only `tests/sleep-watchdog/run` shows, with a real manager frozen together with core.

## conformance.rs

Protocol conformance against a test-profile core and its `test` modules.

## display.rs

The acting test's `brightnessctl` writes 100 into the fake backlight, standing in for the
change; the test puts 12 back before the OSD's step so the pop-up's before and after differ.
The boost test's `brightnessctl` writes a plain number given for intel_backlight into the
fake file (as the real one would), so each eased step is read back; the ui that goes away sends
`ui.shown` first, because the hub's `ui` flag only changes with a ui's surfaces.


A fake sysfs tree (`MARS_SYSROOT`) with two backlights (the first by name counts) and the
keyboard LED, a runtime dir of its own for the night light's state file (and XDG state and
config dirs beside it: no real nightlight.conf is written). Brightness changes
are file writes, followed by inotify (regular files give no POLLPRI). The OSD is driven through
the front door's `send osd ...` datagrams, as mars-osd sends them. The core runs in observe
mode: what acts answers `denied`, and the tree after the test differs from before only by the
test's own write.

## emoji.rs

- Each `Machine` (fake Hyprland, stickers folder) has scratch dirs of its own name, because the
  tests run in parallel and the Hyprland socket can be bound once.
- The core gets a HOME of its own with the repo's `emoji.tsv` and `kaomoji.tsv` copied in;
  a test core keeps its state and cache under its own dir (`state/mars`, `cache/mars`), so the
  test writes `emoji.json` and the Kitchen list there the way the picker does.
- Every core has a fake `fc-match` first on PATH answering only `--format %{lang}\n%{file}\n%{index}
  emoji` like a text font (no emoji font: the whole list), so the table doesn't hang on the
  machine's fonts. The trimming test names `fixtures/emoji/few-emoji.ttf` (made by
  `few_emoji_font.py` beside it); the unknown cases a missing file, a text file, then no `fc-match`.
- A fake Hyprland listens on `$XDG_RUNTIME_DIR/hypr/SIG/.socket.sock`, answers `j/WHAT` from a
  table the test can change between calls, and records the questions in order (so the test
  sees that the pointer isn't asked once a caret is known). An answer that isn't JSON stands
  for the mars-caret plugin being absent.
- Stickers come from a `file://` folder through `MARS_CORE_KITCHEN_IMG` (read by a test core
  only). The fire sticker has no file there, which is how a failed download is made.

## gamemode.rs (common/game.rs)

`Desk` is a fake Hyprland with one window in focus, which a test moves: the request socket
answers `j/activewindow` with it (and `[]` to everything else), the event socket says
`activewindow>>` when it changes. `focus` waits until a running core listens for events, a
restarted one too, or the event would be lost. A core from `desk.core` has its own config folder, and a system bus address
where nothing listens, so no test takes an idle inhibitor from the real logind. The game
window is known by its class (`steam_app_70`); the other way a game is known, its process's
ancestry, is unit-tested over a made-up `/proc` (`MARS_SYSROOT`).

## arrangement.rs, arrangement_failures.rs, arrangement_notify.rs, arrangement_waking.rs (common/screens.rs)

`Screens` is a fake Hyprland on a scratch dir of its own: the request socket answers
`j/monitors all` from a fixture the test swaps (`tests/fixtures/arrangement`: `laptop.json` is
a recorded answer, `desk.json` adds a made-up 27-inch 4K on DP-1), any other `j/` with
`[]`, and records every request. An `eval` is applied to that answer line by line, as far as
`hl.monitor` fields go (mode, position, scale, transform, disabled, mirror by name, bit depth
as `currentFormat`, `cm` as `colorManagementPreset`), so a restarted core can find nothing to
send; `refuse_lines_with` makes it answer an error at the first line holding those words,
after applying the lines before it, as a batch that fails late does; `.socket2.sock` sends
`monitoraddedv2` when the test connects other screens. `MARS_SYSROOT` has DRM nodes for eDP-1,
DP-1 and HDMI-A-1 and a lid state file; `XDG_CONFIG_HOME` holds `mars/arrangement.toml` and
`hypr/monitors.lua`. The trial test waits out the 10 s countdown. The notify test is on a
private session bus, as gamemode_notify.rs. The waking tests run the session module too, on a
private system bus where the test is logind and sends `PrepareForSleep`; the fake counts the
wake batch and can refuse it.

## gamemode_steam.rs, gamemode_open_game.rs

Both use `common/gamer.rs`: a `Desk` with a made-up Steam under `XDG_DATA_HOME/Steam` (two games, a
Proton, two accounts' localconfig files) and a made-up `/proc` (`MARS_SYSROOT`) where a test puts a
process named `steam` or one under a `SteamLaunch`. PATH holds only logging fakes: `steam -shutdown`
turns the fake Steam process's `comm` into another name (as Steam's exit would take it away), and
the restart's `steam -silent` runs in a scope of the fake user manager. `mars-game` is a logging
fake too; the real one has `tests/mars-game/run`. `GamesPage` follows `gamemode.games` for as long
as it is held. The open game is a real `sh` with a `sleep` below it, so that ending it is real,
under made-up entries in `/proc`. Not tested: Steam not closing within 2 min (`steam_busy`), which
would make a test wait that long.

## gamemode_notify.rs, gamemode_clicks.rs

Core runs `hypr,gamemode` plus the follower on a `Desk`; focus moves onto a Steam game and off
it. The notify core is on a private session bus (its own name, never the real server), with
`XDG_STATE_HOME` in the desk, so the test can see that no DND file is written, and a fake
`pw-play` first on PATH, which is how a note's sound is seen (`sounds` plays through it, from
the repo's freedesktop catalog copied into the core's `MARS_PREFIX`). Notes
are posted with `notify.post`. The clicks core is given a generated WAV; the sound thread
(named `clicks`) is there once chosen, gone during a game, and back after it with no second
`clicks.set`. That thread waits in the desk's Hyprland folder for the mars-clicks plugin, which
never comes: no press is played.

## gamemode_power.rs

`hypr,gamemode,power` on a `Desk`, over a copy of the recorded tree and a power state dir, both
inside the desk (as power.rs, with `"profile": "quiet"` remembered). The switch
`performance_on_battery` is turned on first, or the flag never rises. A test gets no uevents,
so the daemon notices `ADP1/online` only at its next due time: 5 s after it last saw the
charger come (the slow-charger check), else every 30 s; the last line of power-history.jsonl
(`ac`), sampled on every change of the power source, is how a test knows it has. So the replug
test takes about 35 s. `power.cpu_now` is the barrier: power's loop takes a gamemode change
before a command, so its reply comes after the mode was written. `core.restart()` restarts the
whole core, where power may start before gamemode publishes; nothing restarts power alone, so
reading the flag at start is proven only when gamemode wins that race.

## hypr.rs

A fake Hyprland on `$XDG_RUNTIME_DIR/hypr/SIG/.socket.sock` answers `j/WHAT` from a table and
anything else `ok`, except a request naming the window `0xbad` (an error line), and records
every request. No `.socket2.sock`: the module retries the events every 2 s and answers commands
meanwhile. The launcher part gives it two windows (firefox, a VS Code window on a project in
the test's own workspaceStorage) and one binding; `HOME` is the test dir so the project is
local. Bindings come back lowercased ("SUPER+q").

## front_modules.rs

record, setup and dictate driven through the front door the way mars-toggle-screen-record,
setup.sh and mars-dictate drive them (datagrams of words). The capture tools run with PATH an
empty directory, so `capture.record` can't find the real script (it would record).

## github_account.rs

PATH holds only a fake `gh`: `config get` answers "alice" while its folder has `signed-in`;
`auth login` writes its pid to `login-pid`, says gh's two lines on stderr, then waits for
`approved` (writes `signed-in`, and stays while `lingers` is there), or with `runs-out` says
the timeout and fails; `auth setup-git` waits while `slow-setup` is there, holding `finishing`. A stopped login is gone once `/proc/PID` is (core kills and reaps it).
Only `github` runs, so nothing takes `spawn.open` and no browser opens. A sign-in test keeps a
follower: core ends a sign-in when its last follower leaves.

## launcher.rs

- Each core gets a world of its own in the temp dir: two desktop entries, `XDG_DATA_DIRS` at
  an empty folder, and `HYPRLAND_INSTANCE_SIGNATURE=none`, so the Hyprland queries fail and
  there are no windows or bindings.
- A fake `qalc` first on PATH sleeps the given delay, then prints `= 3.107 mi (QUERY)`: the row
  shows what core asked qalc, and the delay lets a test type on while it runs.
- The Steam test puts a library with one game under `XDG_DATA_HOME/Steam`, the shortcut Steam would
  write for it among the desktop entries, and a `steam` on PATH (an entry whose program isn't
  installed is never read). It has no `appinfo.vdf`, so the game is known from its manifest alone.
- The Things test adds the display module over a made-up backlight (`MARS_SYSROOT`, 200 of
  400) and a runtime dir of its own holding the night light daemon's `mars-nightlight.state`.

`copy_web_shell_and_timer_rows_act` runs launcher, clipboard and spawn acting with every
program they start (xdg-open, wl-copy, systemd-run, systemctl, pw-play, notify-send) a logging
script; `SHELL=/bin/sh`. notify-send prints nothing, which is Dismiss, so the ring's shell ends
without starting mars-core-ctl. A timer systemd forgot is put in the core's own state dir and
the core restarted, which is when it sets them again.

## modules.rs

The read-only modules against fakes: a colours file (written beside and renamed over, as
mars-theme does), a fake Hyprland (`.socket.sock` answers `j/` queries from a table and counts
the workspace queries; `.socket2.sock` sends what the test pushes, `CLOSE` drops it).

## net.rs

wifi and bluetooth over a private system bus: a `dbus-daemon` of the test's own (config in a
temp dir), given to core as `DBUS_SYSTEM_BUS_ADDRESS`, with fake iwd and BlueZ served by the test
over zbus. Every fake method logs its call. The hotspot's state file comes through
`MARS_HOTSPOT_STATE`. Connected shows 4 bars until the signal-level agent hears otherwise; the
fake station logs who registered the agent so the test can call `Changed` on that name. Acting
cores get a private session bus too, so the hotspot's doorbell never reaches the desktop's
notifications. The bus config has no DOCTYPE line; dbus-daemon doesn't need it.

- The observing core must call only GetOrderedNetworks and GetDiagnostics, and both; its acting
  verbs answer `denied`.
- The acting core is answered by fakes that call back into core the way the real daemons do: the
  psk network's Connect asks core's agent (`RequestPassphrase`) on the caller's name and fails
  `Failed` for any password but "right" (Loft first fails once with its saved password, without
  asking, as iwd does with an old one); the open one fails `NotFound`; a BlueZ device's Pair asks
  `RequestConfirmation` and fails `AuthenticationCanceled` when refused. Joins and pairs are sent
  from a second client so the ui client is free to answer the prompt.

## power.rs

The core runs over a copy of the recorded tree (`tests/fixtures/sysroot`: BAT1 at 79 %, AC,
charging at 0 A under an 80 % limit so "Charging" with no estimate yet, four profiles, two
firmware switches, a USB-C PD charger at 3 A, no RAPL counter so the CPU line is the temperature
alone) and a state dir of the test's own (`MARS_POWER_STATE_DIR`); `common::power` lays both
out, for gamemode_power.rs too. The module reads once, then starts its daemon half, which sets
the mode the power source asks for (over one written meanwhile), and only then takes commands.
So a test calls `after_power_caught_up` (a `power.cpu_now` call) before it reads a topic or
writes the tree: the reply means the first read and that start are both behind it. The tree's
folder is a `TempFolder` that removes itself when dropped; a test binds it before it starts its
core, so the core, which keeps writing its state dir, has stopped by then. Fn+F11 is played by
writing the profile file, which a recorded tree has watched by inotify; write access is taken
away with mode 0444 on that file. The writes test adds `cpu0`, `cpu1` and a `cpufreq` folder
with energy preferences (only `cpuN` count) and plays unplugging with `ADP1/online`. The guard test starts a dev core that may act
(`--allow power`) with a state dir outside its scratch dir and expects exit code 2; an
observing core, or the core's own scratch dir, starts. Whether the details are open is saved to
power.json only by a core that may act; in observe mode it stays in memory.

## region.rs (common/timedate.rs)

One connection is timedated, timesyncd, localed and polkit on a private system bus, and logs every
call that would change the system. timedated and localed refuse a call whose polkit action wasn't
granted first. The locale sources, SUPPORTED and the keyboard list are the test's own
under `MARS_SYSROOT`: container images leave glibc's out.

## session.rs

The fake compositor (`common::wayland`, which power.rs's boost test shares) is a Unix socket given as
`WAYLAND_DISPLAY`, speaking the few Wayland messages of `hyprland_lock_notifier_v1` (one unrelated global first, so core must pick the
notifier by its interface name). Sleep and resume come from logind's signal on the system bus
and aren't faked: the test core has no system bus of the test's.

## media.rs

The fake players (`common::mpris`) log PlayPause, Next, Previous and SetPosition. The scenario
test runs `media` and `osd` acting, after the lyrics have loaded from the replayed answers;
picking another player and back starts the lyrics lookup again, so the shift waits for them.
Every media core has a fake `cava` (writes its pid, prints one fixed frame every 50 ms) first on
PATH, so the real one never runs once a test shows the panel. Hidden sources come from
`audio.streams`, which needs a running app stream; a private `pipewire` without a session
manager gives its nodes no ports, so they never run, and no test covers them end to end yet. The cover test serves an image
from `goldens/media_panel.jsonl` on a local HTTP server (404 for `maxresdefault.jpg`) and lets
the core fetch from it with `MARS_CORE_COVER_URLS`; curl is the real one.

## notify.rs

`Bus::core` waits for `notify {server: owned}`: the socket answers before the bus name is
taken, and a slow (debug) build lost that race.

## sounds_files.rs

`curl` is a fake that saves a WAV header, and `ffmpeg` one that says the file plays for 0.1 s, so
a catalog's remote sound is "downloaded" and placed with no network. `pw-play` only logs.
`curl` waits while the file `hold-downloads` exists, so a test can change things during a download.
`ffmpeg` fails when asked for raw samples, which is how `clicks` decodes, after logging whether the
file was there: no sound device is ever opened.

## spawn.rs

Test cores whose PATH holds only fake programs: shell scripts (builtins only) that write how they
were started to `LOG/NAME.PID` and end, so no real app is ever started. The tests prove what each
command runs (held until the fake user manager's scope holds it, or as it is), in a session of its
own, on /dev/null, in which folder, with which environment, reaped by core (gone from the process
table: a zombie would stay until its parent waits); that observe mode starts nothing; and the Sound
panel's `settings` flag following PATH (looked at again when the panel shows; a file that isn't
executable doesn't count).

## vpn.rs

A made-up tree under `MARS_SYSROOT` (`/sys/class/net`, `/var/lib/mars-vpn/profiles.json`,
`/usr/lib/mars/root/vpn-helper`, `/run`), with the user's state dir through `XDG_STATE_HOME`. A test gets
no uevents, so after the WireGuard interface appears the test writes vpn.json again to make core
look; from then on core re-reads a quiet tunnel's counters every 3 s, which is how it sees the
packets arrive. The kill switch shows when `/run/mars-vpn` appears (the watch on `/run`). The
server row is the server last used, not its country, so no place row is ticked. The core runs
`--observe`, so every acting verb answers `denied` (acting: vpn_act.rs).

## vpn_act.rs

The made-up tree plus fake `systemctl` (a started `wg-quick@NAME` makes the WireGuard
interface in the fake sysfs, a stopped one removes it; kill switch units are kept "active" in a
file `list-units` prints; `wg-quick@broken` fails; a `deny` file makes the kill switch answer
"Access denied"), `journalctl` (wg-quick's lines), `ping` (198.51.100.2 is the fastest) and
`pkexec` (exit code and stderr from files), first on PATH.

## hotspot.rs

wifi over a private system bus with no iwd. Fake `systemctl` writes state.json "on" for a
start (nothing with a `stuck` file, so the 8 s "Couldn't start" runs, past an earlier run's
"failed" state; "not found" with a `missing` file; a "failed" state saying "No Wi-Fi adapter"
with a `refused` file) and removes it for a stop; fake `iw` prints a two-station dump; leases and
the bound passes file are the test's. The real `qrencode` draws the code. USER is `tester`.
Every core gets a private session bus; the doorbell test serves a fake notification server
there that logs Notify and CloseNotification and emits ActionInvoked.

## inbox.rs

Fake daemons served by the test over zbus on a private session bus, each logging the methods
core calls; the core observes, so the log may hold reads only. The Gmail test runs the core with
`MARS_CORE_LOG=info,mars_core::cmd=debug`, so every command it gets is in `core.log`, which is
where the app password must not appear.

## inbox_calls.rs

Calls and the quiet times, against a fake daemon's `Call` property, a fake `pw-play` that logs each ring,
and `common/game.rs`'s Desk for a shared screen: who shows first when two call, what a shared screen
leaves of a call, a held call answered on the phone, a muted chat, a sound set to None, and one ring
that starts again with core.

## capture_notify.rs

The Desk again. `Desk::lists_shares` is what Hyprland answers about running captures, and after how
long: a core restarted in the middle of a share is tested in the time before that answer.

## inbox_mail.rs

A fake Gmail daemon (zbus, private session bus) with the methods of GMAIL-NEXT: Folders,
ListFolder, FindChats, People, Draft, Label, SaveDraft, DropDraft, Compose, each logged with its
arguments; SaveDraft fails for the text "fail". One core observes (folders, finds, quotes, labels,
people, and the refusals), one acts against the fake (labels, drafts, a new mail). Thread 7002 is
archived and a day older than 7001, so their order in a list is fixed.

## inbox_read.rs, inbox_act.rs (common/demo.rs)

Both run `standins/fake_inbox.py` (the Demo daemon) on a private session bus, never a real
account, with a bus monitor recording every method call to an `org.mars.Inbox.*` name and its
arguments (`Structure`'s text). `common::demo::whatsapp` stands in for a WhatsApp daemon with a
Status (four posts; bo@x muted). The read test's core observes, so only READ methods may be
called; the acting test's core acts. The Demo daemon sends a text's Message 600 ms after
SendText answers, which is the window in which `sending-1` shows.

## inbox_slack.rs

Runs `standins/fake_slack.py` (`org.mars.Inbox.Slack`, a made-up workspace) on a
private bus with the same monitor as the Demo tests (`Setup::with(SLACK)`). Its message ids are
made from the start time, so rows are found by their words. It sends a reply's Message 500 ms
after SendReply answers. `common::demo::Home` is a folder of the test's own holding an empty
`prefix/bin/mars-inbox` (the core's `MARS_PREFIX`), so `inbox.accounts` lists accounts; it is the
core's `HOME` and `XDG_STATE_HOME` too, where the test finds `inbox.json` (`options::user_dir`).

## inbox_slack_statuses.rs

The same stand-in with people's availability: it answers Availability for anyone and sends the
`Availability` signal only for the people Watch named, as the daemon does; its Me changes with
SetPresence, PauseNotifications and SetStatus. The DND tests start `--modules inbox,notify`
(notify serves `org.mars.DevNotifications` on the private bus) and change DND with
`notify.dnd`, as the center and the keys do. A pause left from before a restart is an
`inbox.json` written into the test's `Home` before the core starts.

## inbox_conversation.rs

Also on the Demo daemon (it answers Vote, Press, SendPoll/Contact/Place, ChatInfo, Block, Leave,
InviteLink, SetExpiration, ChangeMember, PinMessage, Record, StopRecording, Password, the call's,
Folders, ViewingTopic, Star and Starred, sends a Progress signal, has `topic` on two trek
messages, and a SendText of "!fail" fails). A fake HTTP server in the test answers map tiles (or 429) and Nominatim searches; a fake
portal on the private bus answers OpenFile with a Response signal; a logging `systemctl` on PATH.
A monitor writes a `u` argument as `uint32 N`, an `x` as `int64 N`, and an empty body as "".
The dev core in it shares the first core's map cache, to show a dev core reads cached tiles and
downloads nothing.

## inbox_get_chat.rs

The Demo daemon's `Demo("chat-fails")` makes every GetChat fail until `Demo("chat-answers")`;
its GetChat answers `alice@number` with `alice@demo`, a person asked by an id their chat isn't
kept under.

## lock.rs

Real libpam with `MARS_PAM_DIR` pointing at a folder of the test's own: a `mars-lock` service of
`pam_exec.so expose_authtok` running a script that compares stdin with "right" and logs each run
(so a test sees whether PAM ran at all), or `pam_echo` + `pam_deny` for a refusal with words.
fingerprint.rs's fake fprintd and machine: modules/fingerprint/CONTEXT.md, "Tests".

## polkit.rs

The agent over a private system bus: the test serves a fake polkitd (it records who registered
for which session and calls the agent back as polkitd does) and a fake logind whose
GetSessionByPID fails, so the session comes from the user's `Display` (`7`). The helper is a
shell script given as `MARS_POLKIT_HELPER`: it logs how it was started, the cookie and each
answer, says a fingerprint-style info line (first run only: PAM's info would clear the wrong-password error), asks once and says SUCCESS only for "right". The
real helper, its socket and PAM are never reached. The no-ui test waits out core's 10 s.
An `until MARK` step also ends once the core that started the helper is gone: core leaves an
abandoned helper running, and one waiting on a mark no test writes (`never`) would outlive its test.
Fingerprint steps: modules/fingerprint/CONTEXT.md, "Tests".

## link.rs (common/link.rs)

A stand-in `org.mars.Link` on a private session bus, never the real mars-link. It logs every
acting call. `AnswerPairing(false)` ends the pairing itself (`PairingEnded`), as the real one
does; `AnswerPairing(true)` doesn't: the test ends it with `end_pairing`, standing for the phone
finishing. `Ping` reaches only a device whose `via` isn't empty. `StartSetup` is refused with
the real words unless `State.app`; `Setup()` is always off, and the test sends progress with
`report_setup` and a new code with `change_code`. Needs `qrencode` on PATH. `LookNow` is logged
and refused with `State.refuse_look`'s words when set. The 20 s end of a look is not waited out
here; `link/look.rs`'s unit tests cover it.

## video_encoder.rs

Fake `ffmpeg`, `gst-launch-1.0` and `gst-inspect-1.0` alone on PATH (only shell builtins and
`/usr/bin/sleep`), each logging its arguments to `bin/calls`. A fake encoder names its trial
(`h264_vaapi-renderD129`, `h264_vaapi-renderD129-low-power`, `libx264`; for GStreamer the
element before `fdsink`), appends the name to `tried` and its pid to `pids/NAME`, then does what
the room says for that name: a file in `works/` writes bytes and exits 0, in `silent/` exits 0
with nothing written, in `hangs/` never ends, and no file fails with a line on stderr. While
`hold` exists every trial waits, which is how two picks are made to meet one trial; the test
knows core has both picks once a `forget` sent after each has been answered. `gst-inspect-1.0`
prints the file of the same name in `inspect/`, exit 255 without one. Render nodes, their driver
links and `boot_vga`, the PCI functions and `usr/lib/dri` are under `MARS_SYSROOT`; a new VA
driver is the folder's modification time moved. The hanging trial waits out core's real 5 s. A
killed fake counts as gone once it is a zombie or has no `/proc` entry.

## Shared bus

`common::Bus::start(BusKind::Session | System)` starts a private `dbus-daemon` (unique dir per call, dies with the test process); inbox, inbox_read, media, net and notify use it. Wait limits are `Duration`s (`SHORT_WAIT` 2 s, `LONG_WAIT` 5 s). `common::die_with_parent` is the one place a spawned helper is tied to the test's life.
