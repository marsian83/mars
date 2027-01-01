# Shared helpers for modules

`age`, `inotify`, `lines`, `py`, the clock, detached spawns, fds, `remove_if_present` and
`send_if_listening` are `mars-ext`'s (`core/mars-ext/CONTEXT.md`), re-exported here: extensions
use the same ones.

## which (which.rs)

Python's `shutil.which` on Linux: a name with a directory part is checked as is; otherwise each
directory of `PATH` in order, once each (unset: `/bin:/usr/bin`, CS_PATH; set but empty:
nothing; an empty entry: the current directory); the first that exists, is executable by the
real uid and isn't a directory.

## Desktop entries (desktop.rs)

As `Gio.DesktopAppInfo.new(id)` finds them: the first data
dir (`XDG_DATA_HOME`, then `XDG_DATA_DIRS`) with `applications/ID`, or the id's dashes as
folders (`a-b-c.desktop`, `a/b-c.desktop`, `a/b/c.desktop`, `a-b/c.desktop`; the first four
dashes). The first file found decides, as GLib's index does. GLib refuses an entry that isn't
`Type=Application`, is `Hidden`, or whose `TryExec` or `Exec` program isn't installed (or whose
Exec doesn't parse as `g_shell_parse_argv` would).

- `all` is `Gio.AppInfo.get_all()`: each id once, from the first data dir that has it (a Hidden
  one there hides the app), in dir order then path order. Gio's own order is its index's hash
  order; this one is stable.
- The display name is `X-GNOME-FullName`, else `Name`, localized as GLib picks the language:
  `LANGUAGE`, else `LC_ALL`, `LC_MESSAGES`, `LANG`, each with its variants
  (`de_DE.UTF-8` → `de_DE.UTF-8`, `de_DE`, `de.UTF-8`, `de`), then `C`.
- The icon is `GIcon.to_string()`: a path as is, a theme name without `.png`/`.xpm`/`.svg`.
- `executable` is Exec's first shell word (`get_executable()` would leave its quotes on).

### App identity (`installed_apps`, `AppIndex`)

The one answer to "which app is this?" for a window class, app id, desktop id, notification
`desktop-entry` or stream name. Lowercased, `.desktop` dropped, then tried as is and without a
`-bin` suffix (Zen's binary is `zen-bin`); each try asks, in order: a desktop id, a
`StartupWMClass`, an id's last dotted part (`com.mitchellh.ghostty` answers `ghostty`), and the
identifier's own last dotted part as an id (`org.mozilla.firefox` finds `firefox.desktop`), and
last the program its `Exec` starts (`code` finds `com.microsoft.VSCode.desktop`), counted only
when exactly one shown entry starts it (`env`, `sh` and `flatpak` start many apps). A Proton
game's class, `steam_app_<appid>`, finds the shortcut whose `Exec` runs that id. An
entry shown in this desktop wins a shared class or short name over a `NoDisplay` one.
`installed_apps()` keeps one index for the whole core and reads it again only when an
`applications` folder's mtime changes (no watch of its own, so it costs nothing while nobody
asks; an edit inside a subfolder waits for the next top-level change). `forget_installed_apps`
drops it: the handlers module's watch does that while Settings shows the default apps, so an
in-place edit counts there too. `App` has both `name` (short, for
labels) and `display_name` (`X-GNOME-FullName`, as notifications and the camera notice show).
- `should_show` is GLib's: not NoDisplay, and shown in `XDG_CURRENT_DESKTOP`.
- `AppIndex` also keeps every `Entry` by its exact id (`entry`, `entries`, in data-dir order),
  with `mime_types` (`MimeType=`) and `data_dir` (where the winning file was): the handlers
  module resolves file associations from them instead of a second `.desktop` reader.

### Exec lines (exec_line.rs, shell_words.rs)

An Exec line splits as GLib's `g_shell_parse_argv` splits it (shell_words.rs: single and double
quotes, backslashes), which is laxer than the spec's double-quotes-only rule, so entries GLib
starts also start here. Field codes are expanded per word after splitting, as uwsm did:
`%f`/`%u` take one file (`%u` as a `file://` URI) and mean one start per file, `%F`/`%U` take
them all and must be words of their own, `%i` is `--icon ICON`, `%c` the name, `%k` the entry
file, `%%` a percent sign; deprecated and unknown codes drop. A word that was only a code and
expands to nothing drops; a literal `""` stays. Files given to an entry with no file code are
refused (uwsm's "does not support arguments").

## App scopes (app_scope.rs, user_manager.rs)

A launched app goes into its own transient scope before it can run a line of its own code. std's
`Command::spawn` returns only after exec, so a `pre_exec` that waits would block the spawn that
should hand back the pid. The child instead tells its own pid: over a CLOEXEC socketpair it
writes `getpid()` from `pre_exec` and blocks reading one byte, while `spawn` waits in
`spawn_blocking`. Core then calls StartTransientUnit with `PIDs=[pid]` and waits for that job's
`JobRemoved` (`done`): the method reply only queues the job, and the scope's pids move when it
runs. Then it writes the byte and the child execs, already inside. On a refusal core drops its
end; the child reads EOF, `pre_exec` fails, and nothing ever runs (the child closed its copy of
core's end first, or the EOF would never come). The pid stays ours (unreaped) the whole time, so
it can't be reused. systemd sends `JobRemoved` to the job's requester without a `Subscribe()`;
the signal stream is opened before the call, so a fast job is never missed. A process the app
forks later is in the scope from birth. `UserManager::shared()` is the one connection spawning and launch cancelling use;
`stop()` is `StopUnit(unit, "replace")` and reads systemd's `NoSuchUnit` as already gone. `ran()`
is `StartUnit(unit, "fail")` waited on the same way (`job_ended`, `JobError`): a stop already
queued (a feature switched off) wins over it, and for a oneshot the job ends when ExecStart
exits. A start merged into a job already queued answers that job's path, and systemd tracks the
new requester too, so its `JobRemoved` still comes. `is_starting()` reads the unit's
`ActiveState` (`activating`: a oneshot's ExecStart running; not loaded is not starting).
Rejected: moving the pid after exec (settings/watched.rs
still does this for mars-ui windows; anything forked first stays outside), and running
`systemd-run --scope` as a wrapper (a process per launch, and its own pid in front of the app's).
A process another program forked and holds (`spawn.adopt`, GLib's helper waiting for the
answer before it execs) gets the same scope by `AppScope::properties(pid)` alone: it is the
caller's child, held by the caller, so the same before-exec guarantee holds without the pair.

`fresh_unit_name` is the one place an app scope gets its name (launcher part from
`XDG_CURRENT_DESKTOP`, else `mars`; 8 random hex digits): spawn's scopes and the Settings and
explorer windows' all use it, so launch reads every one back from the user manager's signals
the way it reads other launchers' (no list of scopes made here).
`desktop_id_of_unit` reads the convention back (systemd.special's `app-[LAUNCHER-]ID-RANDOM.scope`,
`\xNN` unescaped); it needs the ID escaped, which uwsm, flatpak and this file do.
`unit_name.rs` reads any app unit name back loosely (Activity's rows, its memory-kill notice,
`requester.rs`): the launcher, random and `-work-` parts go, and `shorter_guesses` drops one
dashed part at a time until `AppIndex::app_for` knows it.

## Who is asking (requester.rs)

`Requester::of(pid)` names a process for a prompt: `/proc/PID/comm`, its command line, and the
app of the innermost `app-*.scope`/`app-*.service` in its cgroup path (slices skipped). A process
outside any app unit (a system service, a script started from a login shell) has no app; the
sheet then shows the process name. polkit and keyring rows carry it as `requester`.
A process core started for an app is named after that app first (`name_process`: the Store's
`mars-store serve` is "Store" while it runs a firmware update the Store window asked for, as
fwupd's password prompt has it as its subject; `forget_process` takes a name back, matched by
the same pidfd), matched by a pidfd held since the spawn, never by pid: an entry whose process ended reads as no pid and is
dropped, so a later process given the same number is never named. It is a shared table, as
the polkit, keyring and pinentry modules each ask without knowing which module started what.

## Apps started on the bus (activatable_app.rs)

The Desktop Entry spec's D-Bus activation: an entry with `DBusActivatable=true` is started by
calling `org.freedesktop.Application` on the session bus, not by its Exec line. The bus name is
the desktop id without `.desktop` (an id that isn't a valid well-known name stays an Exec app),
the object path `/` + that name with `.` as `/` and `-` as `_`. `ActivateAction(action, [],
platform_data)` for an action, `Open(uris, platform_data)` for files (a path as a `file://`
URI, as `%u` gives it), `Activate(platform_data)` for neither; an action with files has no
method and stays an Exec launch. `platform_data` carries the launch's XDG activation token as
both `activation-token` and `desktop-startup-id`, so the window may take focus.

- Reachable means a service file or an owner now. The file is looked for as
  `dbus-1/services/NAME.service` under `XDG_DATA_HOME` and each `XDG_DATA_DIRS` folder (the
  session bus's own service folders; by file name, as dbus-broker and dbus-daemon expect it to
  match `Name=`). A flagged entry with neither (`org.gnome.Zenity` here) runs its Exec line.
- The call may start the app: no NO_AUTO_START, so the bus starts the service first (Ghostty's
  is `SystemdService=app-com.mitchellh.ghostty.service`, run with `--initial-window=false`, so
  the action makes the only window).
- `ServiceUnknown`, `NameHasNoOwner`, `UnknownMethod`, `UnknownObject` mean nobody there can
  take it (`ActivationError::NotOnTheBus`), and the caller runs the Exec line once instead.
  For `RunCommand` (a terminal's `new-window-command`), `InvalidArgs` is GApplication's answer
  to an action it doesn't have (`NoSuchAction`), and the caller falls back the same way.
- No answer within 15 s is a failure. A running app answers in milliseconds and a cold one as
  soon as it owns its name; by 15 s the launch card is gone (12 s give-up + 1.6 s hold), so the
  wait never cuts a card short, and the caller (`mars-app` on a key binding) hears of a hung
  app ten seconds before the bus's own 25 s.
- `session()` is one shared session-bus connection, made on the first activation.

## Steam's files (steam/)

Installed apps, library folders and app kinds, shared by the launcher and game mode: own CONTEXT.md.

## Bus name owners (name_owner.rs)

The one `NameOwnerChanged` watcher: `rule`/`stream` for a name or a namespace (always from the
bus's own sender), `new_owner` for a message (`Some(None)` when the name vanished), `current`
for the owner now. objmgr, inbox and the link client use it; MPRIS matches the same signal in
its own rule because its streams are built from one generic rule builder.

## D-Bus object managers (objmgr.rs)

A read-only mirror of a service's object manager (iwd and BlueZ on the system bus), as Gio's
`DBusObjectManagerClient` keeps one: every object's interfaces and properties,
kept current from InterfacesAdded, InterfacesRemoved and PropertiesChanged, and started over
when the service's name changes owner. A burst of signals within 5 ms is one update; a change of owner ends a burst, so a quick restart still shows `None` before the new model.
`None` means no owner: an owner whose GetManagedObjects failed is an empty model, never `None`.

- Strictly a reader: the only methods it calls are GetManagedObjects (and the bus's own
  GetNameOwner), always with NO_AUTO_START, so a service that isn't running isn't started by
  asking. It registers nothing on the bus. Proxies cache nothing and follow no signals.
- zbus can't check a well-known sender name on its side, so every rule on a connection gets
  every other rule's signals. The mirror keeps only what the name's current owner sent, and
  sends no update for a burst that held nothing from it.
- Every signal of the service comes through one stream, because only one stream keeps the order
  they were sent in. An adapter that drops and returns while core is frozen (a resume from
  sleep) leaves both its InterfacesRemoved and its InterfacesAdded waiting; with a stream per
  signal the removal could be applied last, and the adapter stayed gone.
- Invalidated properties are dropped from the copy, as GDBusProxy does without
  GET_INVALIDATED_PROPERTIES.
- `DBUS_SYSTEM_BUS_ADDRESS` (the tests' private bus) wins over the system's.

## Method calls (bus_call.rs) and root sockets (root_socket.rs)

- `answered` is the one call path: a `Call` says whether the service may be started and whether
  polkit may ask (`Call::may_ask_password` sets ALLOW_INTERACTIVE_AUTHORIZATION, so polkit asks
  for a password through mars-core's agent). `call` / `call_starting_service` are its unit
  cases without an ask. All take a deadline: give one that covers the password ask.
- `CallError::is_denied()` is a refusal by polkit or the service (AccessDenied,
  InteractiveAuthorizationRequired, PermissionDenied, NotAuthorized): a dismissed ask.
  `CmdError::from(&CallError)` answers it as `denied`, anything else as `failed`.
- `permission::granted` asks polkit for one action for core itself, right before the service call
  that needs it. Use it for systemd's own services (timedated, localed, hostnamed): they give polkit
  25 s to answer (sd-bus's default, `bus-polkit.c`), after which a typed password is accepted and
  changes nothing. The prompt is the action's own, so its words say what it is for. Unanswered at the
  deadline, it is taken off the screen and counts as `denied`. The action is also the ask's cancellation id, so a module
  asks for one action at a time (polkit refuses a second ask with the same id).
  It counts only for an action whose policy is `auth_admin_keep` (their set-* actions are): polkit
  then remembers the yes for core for about five minutes and the service's own check finds it. With
  plain `auth_admin` the person would be asked twice, so don't use it there.
- `root_socket::told` sends a line to a socket-activated root helper (`/usr/lib/mars/root/power`, `locale`,
  `firewall`, `wifi-network`) and reads one back: "ok" and what follows it, or the reason
  (`asked`: only "ok"; a bare "ok" to `told` is `Unanswered`, since its caller wanted something
  told).
  `RootFailure::is_not_set_up`: the socket missing, refusing or closed to the caller (setup.sh
  hasn't installed or started its socket unit). A connection reset or a broken pipe is
  `Unanswered`, not "not set up": the per-connection service failed to start, or systemd turned
  the connection away past the socket's MaxConnections. `RootFailure::to_cmd_error` answers
  every failure in the module's own `Wording` (not set up, `denied`, unanswered; the helper's
  reason as it is otherwise); `is_passing` is silence or a broken reach that may not happen
  again. A helper that answers in fixed codes (`refused CODE`, `failed CODE`: the tripwire)
  is read with `RootFailure::code`, and its module maps each code to its own words, so the
  helper's English (or a tool's stderr) never reaches the person. `READ_WITHIN` and `PASSWORD_ASK_WITHIN` sit just past the units' PollLimitIntervalSec
  (10 s) and TimeoutStartSec (6 min), the same in the `firewall` and `wifi-network` units:
  changing them in one means changing them in both, and the constants here.

## State files (state_file_watch.rs)

`StateFileWatch` follows one file in a folder that may not exist yet:
the folder and the nearest of its ancestors that exists (normally its parent). When the next
folder on the way comes, or that ancestor goes, it moves along the path, so a state folder made
after core started (the first tripwire scan, a first install) is still picked up.
`StateFileWatch::any_entry` follows every entry of the folder instead of one file (an entry
coming, going or being written), its `path` being the folder.

## Loading C libraries (dynamic_library.rs)

Libraries the core uses only sometimes (libasound) are dlopened, not linked:
no build dependency, a missing library is an error a module logs, and a module that is off
keeps nothing loaded (dlclose on drop).

## Kernel uevents (uevent.rs)

The kernel's broadcasts on netlink group 1 (open to any user; udev's copies are group 2):
`ACTION@DEVPATH`, then NUL-separated `KEY=VALUE`, at most 2 KiB plus the header (8 KiB read, as
udev does; longer is dropped, or a hit for `event`). Every socket wakes for every subsystem, so the
needle is matched on raw bytes (BPF can't find a field at a varying offset); ENOBUFS ends a read.
`event_of_any` wakes for any of several needles (`USB`, `ACPI`, `PCI`, `BIND`, `UNBIND`: the
last two match the `ACTION` field of any subsystem) on one socket, and returns as soon as the
socket is drained, with no wait after it: a `select!` that drops it then loses no hit. `event`
adds the settle wait and a second drain on top.

## USB devices and fingerprint readers (usb.rs, fingerprint_readers.rs)

`usb::plugged_in` lists `/sys/bus/usb/devices/*` with an `idVendor` and `idProduct` (interfaces
have neither); a device's drivers are its interfaces' (`NAME:C.I` folders inside it, sorted), as
the device itself is always bound to `usb`. `fingerprint_readers` is the one reader of the
installed libfprint's own `60-autosuspend-libfprint-2.hwdb` (Fingerprint and Drivers both; not
systemd's `60-autosuspend-fingerprint-reader.hwdb`, which follows systemd's release, not the
installed libfprint): ids under "# Supported by" and "# Known unsupported devices", read again
only when its mtime changes. `UsbId` (and `pci::PciId`) are `mars-hardware-ids`'s, re-exported,
so sysfs ids and the driver catalog's ids are one type, and the kit never pulls in the catalog's
parser.

## Downloads and caches (mars-fetch download.rs, recently_used.rs)

curl to a file, https only, with a size cap: the callers say what a failure means to the user.
A cache file's mtime is its last use (`recently_used::touched`); mars-cleanup reads it to prune
the cache folders on its daily run.

## HTTP (the mars-fetch crate: http.rs, download.rs)

`Request::new(url, agent)` is the one way to run curl: 8 s to connect, 30 s in all unless
`.within(..)`, 8 MB unless `.up_to(bytes)`, redirects followed, http(s) only unless
`.https_only()` (redirects too), killed with core. `get` (blocking), `get_async` and
`save(path)` (the file is removed on any failure) answer `HttpErr`: `Status` for anything but
200, `TooLarge`, `Offline` (could not resolve or connect, or timed out) and `Broken` (any other
curl failure) with curl's words. `download::downloaded` is `save` with a 120 s limit, https
only, answering `DownloadError` (`TooLarge`, `Offline`, `Failed`); `downloaded_within` takes the
limit, for a file too large to fetch in 120 s on a slow link (depth's 99 MB model). Both give
up when fewer than 1 KiB/s arrive for a minute (`Request::given_up_when_stalled_for`; curl's
timeout, so `Offline`), rather than holding a dead transfer until the limit. `quote` is the one
percent-encoder. `remove_if_present` removes a file that may already be gone;
`first_this_login` makes a mark in core's folder (emptied at logout) and is true only for the
call that made it. `atomic_file` is the one file replacer (fsynced, old mode's 0777 bits kept
past the umask; `Link`: target or link).
`offered_record` is the file behind "offered once, ever" (drivers by device id, ext by
Bluetooth address): one id per line, a missing file reads as empty, and one that is there but
can't be read is an error, so its module offers nothing rather than everything again;
`remember` writes only when an id is new. `note_posted` is the `notify.post` of such an offer:
true only once notify answered without an error, the reason logged otherwise.

## Colours (colour.rs)

`Rgba::from_hex` reads `#rgb`, `#rrggbb` and `#rrggbbaa`; `hex([u8; 3])` writes `#rrggbb`;
`hls_of` / `rgb_of` convert between RGB and HLS like Python's colorsys. Theme, clipboard swatch, launcher colour rows, lens
and the cover accent all use these.

## Paths (xdg.rs)

The only reader of `HOME` and `XDG_*`: `home`, `config`, `data`, `state`, `cache` and `runtime`
follow the environment as the core sees it, so a dev core is moved into its scratch dir. The
`user_state` and `user_cache` pair is the user's own value (`options::user_dir`): use it only
for what another program of the user's owns (cliphist's history, the inbox's saved state).
`tilde` writes a path for people to read. `zsh_setup.rs` (does `~/.zshrc` load Mars's setup) and
`shell_line.rs` (a shell line's commands and words): modules/terminal/CONTEXT.md.

Mars's own installed files (theme data, the settings index, catalogs, scripts, helpers) are
under `MARS_PREFIX` (default `/usr`), read once, through the `mars-prefix` crate (`core/prefix`):
`share()` is `$MARS_PREFIX/share/mars`, `scripts()` `lib/mars/bin`, `libexec()`
`lib/mars/libexec`, `shims()` `lib/mars/shims`, `bin()` `bin`. Nothing finds a checkout: a
developer's prefix is a tree of links into it.

## File URIs (file_uri.rs)

`percent_decode` keeps a malformed escape as written. `uri_path`
accepts a `file://` URI whose host is empty or `localhost`, drops `?` and `#`, and decodes;
any other host is no local path. `uri_of_path` is the way back (thumbnail names, the portal's
answers), quoting as `http::quote` does for a path.

## Free names (free_name.rs)

- One way Mars numbers a name already taken: `numbered("photo.jpg", 2)` is `photo 2.jpg`, the
  number before the extension (`.tar.gz` and its kin kept whole), the stem cut between
  characters so the result fits `LONGEST_NAME_BYTES` (255). `cut_to_fit` is that cut. Copies,
  moves and extractions (fileops), the trash and saved wallpapers all name through it.

## Named presets (named_presets.rs)

Presets people name themselves (camera, sound effects) all go through `OwnPresets`, so a name is
refused the same way everywhere, whatever its case. Saving never replaces: `update` is the only
way to change one. The errors' words are shown to people as they are.

## Wire names (wire_name.rs)

`named_on_the_wire!(T, ...)` gives a serde unit enum `Display` and `FromStr` through its serde
name (`rename_all = "snake_case"`), so the enum is the one list of its wire strings.

## Wire paths (wire_path.rs)

The one encoding for a path in JSON (INTERFACE "Paths"): text when UTF-8, else NUL then the
bytes with `%` and broken-UTF-8 bytes as `%XX`. NUL is the marker because no path holds one,
so the ui can keep paths as plain strings. `wire_path`/`path_from_text`/`path_from_wire` for
`Value` code, `StoredPath` for serde types (journal, manifest, helper wire), `one`/`maybe`/`many`
for `#[serde(with)]` on `PathBuf`/`OsString` fields. Every path on the helper wire goes through it
(`Undoable`, `Trashed`, job wire). It replaced the journal's byte-array form; `StoredPath`
still reads that array as the exact bytes, so an older build's journal sweeps its `into`.

## File chooser (file_chooser.rs)

The one way core asks the user for files: `files_chosen` sends `files.pick` through the hub to
the `files` module (INTERFACE 3.1l) and waits for as long as the user takes; a cancel is an
empty list. In-shell callers name themselves (`AskingApp::of_id` where the app has a desktop entry, which
the picker looks up; else `of_the_shell`) and give a `key` so
each keeps its own last folder. They skip xdg-desktop-portal on purpose: a dev core's callers
then reach its own picker, not the live shell's, and nothing depends on portals.conf.

## Clipboard (clipboard.rs)

`copy_text`, `copy_secret` (`--sensitive`: clipboard history skips it) and `copy_bytes` feed `wl-copy` on stdin (an argument holds less than 128 KiB) without `LD_PRELOAD`, with a 20 s limit.

## Sysfs (sysfs.rs)

`text` and `int` (from mars-ext's `util::sysfs`, shared with mars-power-state) read a kernel
file: the text stripped, the integer parsed like Python's `int`. `bound_driver` is the kernel driver bound to any device folder (PCI, USB interface, ACPI: the
`driver` link's name); `sorted_entries` lists a folder such as `/sys/bus/*/devices` in name
order.

## PCI devices (pci.rs) and installed packages (installed_package.rs)

The one reader of PCI ids: a sysfs class's numbered devices (`GRAPHICS` is `/sys/class/drm/cardN`,
not its `cardN-eDP-1` connectors), their vendor and device (`id_of`) and class from the hex
files, `FUNCTIONS` (`/sys/bus/pci/devices`), and names from hwdata's `pci.ids` (About,
Activity, Drivers, Dictation). The one reader of pacman's local database (`var/lib/pacman/local`,
a folder `NAME-VERSION-RELEASE` per package): `pacman_database` is where it is for every module
(`MARS_STORE_PACMAN_DB` when set, as the Store's backend reads it, else under the system root),
`folders` lists the packages by name, `is_installed` asks for one.

## QR codes (qr.rs)

`qrencode` (packages.txt) at error correction M with no margin, one character per module (its
ASCII output draws each module two characters wide). The quiet zone is the ui's: `QrTile` pads
the code by at least four modules. The text goes in on stdin, never as an argument: a Wi-Fi
password would be readable in `/proc/PID/cmdline`. The hotspot's share code, the inbox's link codes and
mars-link's pairing code all come from here.

## charge (charge.rs)

The one home of "critical" (10), the laptop's `Levels` (warn at, save power below; their lists
and defaults, 20 and 20, for settings.toml `[battery]`; the idle topic publishes the lists for Settings), and `shown()`, the fields every topic carrying a battery publishes: `battery` (0-100
or null), `charging`, `low` (at or under the `low_at` given), `critical` (false while charging),
`seconds` (to full, when known). Power, link devices and Bluetooth rows pass the chosen
`warn_at`; power's hold guard asks `Levels::is_low`. The ui words the rest (`Format.charge`) and colours it
(`Tokens.batteryTone`).

## battery (the `mars-power-state` crate, `power-state/src/battery.rs`)

The one reader of the machine's own batteries under `/sys/class/power_supply`, for power,
Activity, the idle levels and power's hold guard.

- A battery is a supply whose `type` is Battery, whose `scope` isn't Device (a mouse's or a
  phone's own) and that has a `capacity`, `charge_now` or `energy_now` file; `present` 0 (an
  empty bay) is left out. Never by name: the kernel names it after the firmware's node
  (BAT0, BAT1, CMB0, BATT). `system_battery_folders` answers from those files alone, with no
  trip to the embedded controller.
- All of a battery's attributes come from one read of `uevent` (one trip to the EC), keys
  lowercased without `POWER_SUPPLY_`. When that gives no level (the kernel gives up on the
  whole file when one attribute fails), the listed attributes are read one by one.
- Firmware counts in charge (`charge_*` µAh, `current_now` µA) or in energy (`energy_*` µWh,
  `power_now` µW), never both; `Gauge` keeps the battery's own unit. A rate missing in that
  unit is worked out from the other one and `voltage_now`. Signs differ by driver, so a rate
  is its absolute value.
- Several batteries add up as energy: one counting charge is converted with
  `voltage_min_design` (else `voltage_now`), since amp-hours at different voltages don't add.
  The percent is the summed amount over the summed full (the mean of their percents when one
  has no gauge); the status is Charging or Discharging when any is, Full only when all are.
- Health is full over design, at most 100 (a new battery can hold more than its design);
  none when either is 0. A cycle count of 0 or less means the firmware doesn't count.

## Fingerprints (fingerprint.rs)

- `Fingerprint`: the one "is this still that item" record (dev, inode, birth time, size, mtime,
  ctime, whether it is a folder, from one `statx`), used by every fileops undo path, trash undo and the archive code.
  `read` never follows links, `read_through_links` does (archive passwords and unpack copies),
  `read_at` is fd-relative, `of_open` reads an open fd.
- `same_item`: dev, inode and birth time (ext4 and tmpfs give a freed inode number to the next
  new item). `unchanged`: also size and mtime; ctime is left out because a rename or chmod
  moves it. `untouched`: also ctime (delete for good of what a job made; nothing renames those
  entries after they are read). `ItemId::is_surely` says no where the drive keeps no birth time.
- `Display` names what `unchanged` compares (unpack copy folders). No `PartialEq`: ask one of
  the three.

## Tree walks (tree_walk.rs)

- The one read-only walk over a folder's contents, used by `props.size` and by fileops (the
  scan's totals, recursive mode changes). Directory fds only, `O_NOFOLLOW` and
  `AT_SYMLINK_NOFOLLOW`; each opened folder must match the dev+inode its `statat` gave, so a
  folder swapped for a link mid-walk is unreadable, not followed.
- `Mounts::StayOnDevice` never enters a folder on another device than the walk's start;
  the visitor still sees that entry (`on_other_device`). `Mounts::Cross` enters.
- The visitor decides per entry (`Descend::Into` / `Past`) and can stop with `Break`; `left`
  runs after a folder it entered, for post-order work. Depth limits, hard-link counting and
  ownership rules belong to the visitor.

## Helper processes (helper.rs, helper_child.rs)

Work that can hang on a dead mount or crash on hostile input runs in a child: the core's own
binary as `mars-core helper` (`/proc/self/exe`, so the same build even after a deploy
replaced the file), JSON lines on its stdin/stdout. A syscall stuck on FUSE or NFS can't be
stopped in a thread but dies with a SIGKILL to the process (sent through a pidfd, so no
pid-reuse race).

- Ops are named `MODULE.VERB` and listed in `modules/helper_ops.rs`; each request runs on
  its own thread in the child. Lines (`mars_core_proto::child`, shared with the Store): `{"id","op","args"}` and `{"id","tell"}` down;
  `{"id","note"}` (any number), then one `{"id","done"}` or `{"id","failed":{code,msg}}` up.
  A request dropped without an answer answers `failed`.
- Each child has one task in the core and nothing else. Its idle sleep exists only while
  no call is open; when it fires, the child leaves its pool under the pool lock (a call that
  raced in is still served), stdin closes, the child exits on EOF and is reaped. Nothing
  polls on either side.
- `answer_within` / `next_within` bound the silence between lines, not the whole call, so a
  slow but live mount can stream a big folder.
- Children are moved into background.slice right after spawn (`placed_in_background`, also
  used for the wallpaper module's `mars-depth`: a transient scope, best
  effort: no bus leaves them in the core's cgroup), or into app.slice when somebody waits for
  what they do (`Helper::spawn_waited_for`), and get the parent-death signal, which
  follows the forking thread: spawn only from async tasks, never inside `spawn_blocking`.
- The child's stdout is the wire: nothing in a helper op may print.
- `spawn_program` runs another program on the same wire (mars-store): no idle exit, no
  parent-death signal, not killed when its task is dropped, so it can finish a job across a
  core restart. It ends when `close_input` closes its stdin; replies are read until it exits.
- The caller names the program that answers: `Program::Core`, or in its tests
  `Program::TestBinary`, the test binary itself running only its `helper_child` test, which
  prints libtest's banner first; the core ignores lines that aren't JSON. The kit can't tell
  the two apart (its `cfg(test)` is off when another crate's tests use it), so a crate that
  starts helpers picks by its own `cfg!(test)` (`modules::helper_ops::program`) and defines
  that test at its root with `helper_child_test!`. A test's child stays out of
  background.slice. The testkit's `DeadMount`
  starts a holder process (`fuse_holder.rs`, the test binary again, in its own process group)
  that mounts a FUSE file system through the setuid fusermount3, answers `INIT` and then holds
  every request from the test process and its children unanswered: any stat on it hangs the
  calling thread until the mount goes. Requests from any other process (another test run, a
  running core scanning every mount) fail at once with `EIO`, so they neither hang nor count.
  Code under test must never touch it on a thread it waits on; a test may touch it on purpose
  only from a thread it leaves behind (empty_tests' 2 s probe). Its tests take turns (one dead
  mount at a time). `stuck_threads` is the check that nothing waits on it: the held requests
  whose sender (the header's thread id) is a thread of the test process. It sees nothing else,
  needs no root, and doesn't rest on `wchan` names or `D` states (kernel-dependent, and they
  see waits on other mounts). An interrupt (a killed helper) fails the held request with
  `EINTR`, so a held helper still dies to `SIGKILL`. The holder is a process of its own
  because of that: the kernel waits for the answer to an interrupt without a way out, so a
  server that died with a killed test process left the test's stuck thread unkillable, the
  process a zombie that kept `/dev/fuse` open, and the mount hanging every process that
  looked at it. The test and the holder talk over a socket pair that is the holder's stdin
  (one byte asked, a `u32` answered); when the test process is gone the socket ends and the
  holder leaves. The holder refuses its own requests, so it can't hold itself. A holder that
  never says whether it mounted fails the test (a renamed holder test would otherwise skip
  every dead-mount test), and after any unanswered question the test drops the socket, so a
  late answer is never read as the next one and the holder unmounts by itself. Leaving (asked by Drop or `stuck_after_leaving`, or the socket's end) looks
  the mount up in mountinfo again and, only when it is still the `fuse.marsdead` mount on the
  device it was made with, writes `/sys/fs/fuse/connections/<minor>/abort`; it closes
  `/dev/fuse`, waits up to 2 s for the connection's `waiting` count to reach 0 (answered
  while the one-at-a-time lock is held), and unmounts lazily, again only when still its own.
  `files/trash_places_tests`,
  `fileops/empty_tests` and `fileops/admission_tests` use a real dead mount.

## Windows names (windows_names.rs)

- Shared rules for names on drives Windows reads (FAT copies, renames on vfat/exfat/NTFS).
  Linux can't be asked: the kernel drivers accept device names, and only Windows' own file
  layer reserves them. The list is the one Microsoft documents ("Naming Files, Paths, and
  Namespaces": CON PRN AUX NUL, COM1-9, LPT1-9 and their ¹²³ forms, with or without an
  extension) plus `CONIN$`/`CONOUT$`, matched as Go's `filepath` does: the part before the
  first `.` or `:`, trailing spaces dropped, ASCII case ignored. Windows 11 no longer reserves
  the forms with an extension; older Windows does, so they count.
