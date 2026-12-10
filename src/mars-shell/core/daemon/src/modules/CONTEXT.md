# Modules

One folder per larger module (each may have its own CONTEXT.md); the small ones are the files
here. The INTERFACE.md section of each module is in its row of section 3. `core` always runs,
whatever `--modules` says: without it nothing answers `core.ping` or `ui.shown`.

## core (core.rs, INTERFACE 3.0)

`core.ping`, `ui.shown` (only the ui or the locker), `ui.pref.set`, and `prompt.answer` /
`prompt.cancel` / `prompt.password` (only the ui), which go on to the module that owns the
prompt. `ui.prefs` lives here; the media module keeps its `media.*` keys in `media.json`
(media/CONTEXT.md), and this module keeps `panes.*` (side pane widths) in `panes.json`, both through `util/saved_prefs.rs`:
at start the file fills in keys not set yet, afterwards each change is merged into the file as
it is on disk then, and a key set to `null` leaves it.

## theme, wallpaper, settings (theme/, wallpaper/, settings.rs)

The Settings app's core half; theme/ and wallpaper/ have their own CONTEXT.md. `settings` owns
the Settings window's process (`mars-ui --app settings`): it starts it, and while it runs
(core's child, or someone holds the flock on `settings.pid` beside the socket, which finds a
window started before a core restart) it raises or closes it through `settings.events`. The
settings process says hello as `ctl`: a second `ui` would replace the shell's. Opening a window
changes nothing on the system, so a dev core does it too. `settings.open {page, row}` reaches the
window as the `settings.page` state topic, not an event: a window core is only starting is not
subscribed yet, and events are not replayed. Every open rewrites it (`opens` counts them from
1, so the same page asked twice still changes the topic; the window forgets the count with
the core session, ui/qml/settings/CONTEXT.md).

Nothing the window started may outlive it: a tried theme (theme/CONTEXT.md, "Trying before
saving"), an arrangement trial, a pairing code (link/CONTEXT.md). The settings module names
none of them. It publishes `settings.window {open, generation}`, and each module that holds
something for the window follows it through `settings::SettingsWindow` and undoes its own as
left over (`SettingsWindow::left_over`): when it reads closed at its start (a core restart while
Settings was open left the window closed unwatched), and whenever `generation` differs from the
last it saw. Only publishing sets the generation, from the last value the hub holds (so a
module restart continues it): it grows whenever `open` differs from that value (a window
started or ended, or ended while the module restarted), except when the window found open was
started before this core (its trial is that live window's). A follower busy in another
`select!` arm still sees a close and reopen as a change, where comparing `open` would not. Only the watch's end (`Watched::ended`, polled first in the
`select!` so a command never acts on a window already gone) turns it closed; a command
that finds no window only looks for one started before this core. core.service is
`KillMode=process`, so a Settings window survives a core restart and is no longer core's
child: the new core finds it by `settings.pid` (held with flock, the pid inside) and watches it
through a pidfd.

The window is started as core's child (so the pid stays the `mars-ui` process that `settings.pid`
and the pidfd watch), then moved right away into its own transient scope in `app.slice`, named
for the caller's desktop entry the way spawn names app scopes (`app_scope::fresh_unit_name`:
`app-Hyprland-com.marslinux.settings-<8 hex>.scope`, the explorer's `app-Hyprland-mars\x2dfiles-...`),
by `settings::watched::Watched::started`, which the explorer's `files` process goes through too,
with `StartTransientUnit` (`util::user_manager`, shared with the focus module). The name is what
gives the window a launch card (launch below). The move lands after exec, a few ms in: mars-ui
maps its first window only after Qt starts, so the card is reserved first, but nothing holds
the process the way spawn's scopes do (making `started` async would ripple through settings
and explorer). Without that it would count as mars-core.service's cgroup, and
Activity would bill the window to Mars core. The scope is an app scope like any other: focus
boosts it to 500 while it has focus. A failed move is logged and the window still works. The
scope's weight is left at the default (it ran inside mars-core's 1000 before).

`settings.commands` lists the terminal commands worth learning (the Learn > Commands page). A
command is listed only when its own file says so, so its words live beside it and nothing else
names it:
- A script in `mars/bin` (installed as `$MARS_PREFIX/lib/mars/bin`) has a line
  `learn: GROUP: SUMMARY` (in a `#` comment or its docstring), and the lines right under it indented by two spaces or more (after the `#`) are its usages:
  `NAME ARGS`, two spaces, then what it does; an indented line not starting with the command's
  name carries on the one above. The block ends at the first line less indented, so a script
  keeps internal subcommands below a line like `# Also:`. Only the first tag in a file counts.
- An alias (`alias NAME=VALUE`) of a tagged script takes the script's row under its own name, and
  its usages may start with either name. Any other alias is listed only with a trailing
  `# learn: GROUP: SUMMARY`, as what it runs.
- Groups keep the order they first appear in: the alias files first, then the scripts by name.

## portal (portal/)

The Settings backend for xdg-desktop-portal, with one job:
making running GTK 4 apps take up new theme colours. GTK 4 reads gtk.css once, at start, and
parses it again (reading the files it `@import`s from disk, so mars-theme's gtk4.css) only when
one of the portal's appearance settings changes. So after the theme applier's mars-theme run (or
a colors.css change from a mars-theme run outside core) `portal.pulse` sends `SettingChanged`
for `org.freedesktop.appearance reduced-motion` = 1 (reduce) and straight back to 0. Not
colour-scheme or contrast: flipping those could show a frame of light or high-contrast styling
in every app that follows them; nothing on screen follows reduced-motion.

- It answers only that key: `ReadAll` (exact namespace names or a prefix ending in `.*`; none
  means everything), `Read`, else `org.freedesktop.portal.Error.NotFound`; property `version` 1.
  `mars/.config/xdg-desktop-portal/hyprland-portals.conf` picks it for Settings and
  `mars/.local/share/xdg-desktop-portal/portals/mars.portal` names it.
- Name: `org.freedesktop.impl.portal.desktop.mars` in the live profile (or with `--allow
  portal`), queued behind an owner still running;
  a dev or test core takes `org.mars.DevPortal` and never touches the live one.
- The D-Bus activation file stays, now starting mars-core.service: xdg-desktop-portal is itself
  D-Bus activated and can come up at login before core owns the name. With the file, its first
  call waits for core instead of failing, which would leave GTK apps without the pulse until
  the portal restarts.

## sounds (sounds/, its own CONTEXT.md, INTERFACE 3.1c)

System sounds: the catalog, the choice, the applied theme folder for GTK, and playback for the
other modules (`sounds.play`). It tells `clicks` which key and click cuts to use.

## fonts (fonts/, its own CONTEXT.md, INTERFACE 3.1f)

The text and coding font for every app: the catalog, the fonts in use in
`~/.local/share/fonts/mars/`, and `[fonts.text]` / `[fonts.code]` in settings.toml, which
mars-theme renders. It reaches the applier as the wallpaper module does, with `theme.apply`.

## pointer (pointer/, its own CONTEXT.md, INTERFACE 3.1x)

The pointer theme, its colour and size (Settings > Pointer): the catalog, downloads, building
each look into an icon-theme folder (`pointer/building/`), and applying it to Hyprland, GTK and
new sessions. Its `[pointer]` table is tried and saved with the theme's.

## camera (camera/, its own CONTEXT.md, INTERFACE 3.1g)

Each camera's picture choices (settings.toml `[camera]`, handed to the system camera service
with `set`) and what the cameras are doing, from the service's control socket.

## arrangement (arrangement/, its own CONTEXT.md, INTERFACE 3.1h)

Where the screens sit and how each is used (Settings > Arrangement): arrangement.toml, the
monitors.lua it keeps written for login and mars-clamshell, applying through Hyprland's
`eval`, trials, hotplug. `notify` follows its `mirroring`.

## link (link/, its own CONTEXT.md, INTERFACE 3.1j)

Phones and tablets paired with mars-link (Settings > Phones & Tablets): the list, pairing by QR
code with a confirm, forgetting and pinging one, and the sound state of linked devices
(`link.sound`, `link.together`). A client of `org.mars.Link` on the session bus.

## files (files/, its own CONTEXT.md, INTERFACE 3.1l)

Folder listings, places, recents and search for the file picker, its commands (rename, trash,
pin) and the pick sessions the portal's FileChooser starts. Nothing runs while no picker is
open; the portal module translates FileChooser calls into `files.pick`.

## apps (apps.rs, INTERFACE 3.1d)

Options for other programs' look that mars-theme renders (the browser's `[browser]`
and `[browser.site]` tables). The sites are the repo's `theme/browser-sites` files, the same folder
mars-theme renders from, so a new site needs no change here. Not part of `theme`: they are no scheme choice, are never tried (a write goes to
settings.toml and, while a trial is on, to the trial file too, so the apply that follows reads
it), and a terminal's options belong beside the browser's. It reaches the applier as the
wallpaper module does, with `theme.apply`.

## terminal (terminal.rs, INTERFACE 3.1u)

The zsh prompt (`[terminal] prompt`) from the repo's `theme/prompts/prompts.json`, which
`theme/prompts/record` records from real terminals; mars-theme renders the pick. Kept apart from
`apps` because its list is a file core publishes whole for the Settings previews. A pick is
tried in the theme's trial file (`try: true`; saved or dropped with the theme's) and reaches the
applier with `theme.apply` as `apps` does; the `terminal` state follows the trial file. The recording is committed, so
it holds stand-in names (`alice@laptop`); core swaps in this machine's on publishing, which keeps
anyone's real names out of the repo while each machine's previews show its own.

## store (store/, its own CONTEXT.md, INTERFACE 3.1w)

The Store window (started, raised and adopted as Settings is) and the `mars-store serve` child
it relays topics and commands to; `store.badge` from updates.json needs no child.

## activity (activity/, its own CONTEXT.md, INTERFACE 3.1m)

What runs and what it costs (Settings > Activity): Mars features from the catalog, apps,
system parts, and the machine's specs, sampled only while `activity` has a subscriber. Switches
features off and on (settings.toml `[features] off`), quits apps, restarts sound and portals.

## gamemode (gamemode/, its own CONTEXT.md, INTERFACE 3.1e)

Says when a game Steam started is the focused window, and keeps the switches for what the
shell then does. It does none of it to another module: `notify`, `clicks` and `power` follow
its state and read one flag each, so nothing has to be put back when the game goes, and a
restart of either side lands right.
It also puts `mars-game` into every Steam game's launch options when asked, closing and
restarting Steam around the edit.

## focus (focus/, its own CONTEXT.md)

A bigger CPU share (systemd `CPUWeight`) for the focused window's app, kept 10 s after it
loses focus; programs of another executable that the app started are moved out to scopes of
their own. It follows `hypr.active`; no topics, no commands.

## record (record.rs, INTERFACE 3.17)

Whether mars-toggle-screen-record is recording and for how long, as the bar's Recording source
and its pill have it: recording means
the pid in `wf-recorder.pid` is alive (`kill(pid, 0)`) and `wf-recorder.start` holds the start
time, both in `MARS_RECORD_DIR` (tests) or `/tmp`. Re-read when the script says so
(`send bar recording`) and every second while it records, which also notices a recorder that
died on its own. A running tick keeps its beat when the script speaks; `beat` is the glyph's dim
half (odd seconds).

- A start time of 0 counts as recording but never ticks (the pill shows
  0:00); pid 0 is the caller's own process group, so it's alive; -1 always includes ourselves.
- A start time of nan or ±inf counts as 0 seconds. A pid past a C int is not recording.
- `record.toggle` starts the script in its own session; its own
  `send bar recording` brings the change.

## setup (setup.rs, INTERFACE 3.25)

The sheet over the screen while setup.sh (SUPER+SHIFT+R) runs,
with its state in core so it survives a ui restart mid-run. setup.sh drives it through the
front door: `step EPOCH TEXT` (running), `pause EPOCH TEXT` (a password prompt is coming: the
sheet steps aside so the prompt gets the screen and keyboard), `done EPOCH` (a check, then it
goes by itself after 1.3 s), `problems EPOCH` (stays until dismissed), and `open setup`
(wanted back: dismissed cleared, so the end shows on the sheet, not as a notification).

- An EPOCH (`date +%s` of the run) more than 0.5 s from the last one is a new run.
- Dismissing while it runs hides it and the run carries on; the end then comes as a
  notification ("Setup applied", through `notify.post`).
- A run that ends without problems plays `complete`; its "Setup applied"
  note is then posted with `suppress_sound`.
- `sheet` in the topic is whether the sheet is wanted up. The clock counts
  each second while it runs with the sheet up. A ui that comes up after the end shows how it
  ended. It is titled from the start, for an `open setup` before any message.
- An unknown verb still resets a new run; a dismissed run's end leaves the title and text as
  they were; `open` on an old run doesn't touch its state. A non-finite EPOCH shows an elapsed
  time of 0s.

## spawn (spawn.rs, INTERFACE 3.0)

Starting programs for the ui, which never forks; a module of its own so `--allow spawn` lifts
observe mode for it alone. Every command acts: `denied` in observe mode before anything is
looked up. Programs start like this:

- an app (`app: true`, `spawn.open`, `spawn.app`) runs in a systemd scope of its own that core
  makes (util/app_scope.rs; the unit names follow uwsm's:
  `app-<first XDG_CURRENT_DESKTOP>-<entry id or program>-<8 hex>.scope` in `app-graphical.slice`,
  Description "Name - GenericName", SourcePath the entry file), because activity, focus and the
  `app-.scope.d` drop-in read those names. No fallback: no user manager, or a refused scope, is
  `failed` and nothing runs;
- in a session of its own (setsid), stdio on /dev/null, reaped by core, no parent-death signal
  (it outlives core, which runs with KillMode=process);
- without `LD_PRELOAD` and `PYTHONPATH`, without a stale activation
  token (GTK takes `XDG_ACTIVATION_TOKEN` out of the environment at start), with the ui's
  token when it gives one;
- a dev or test core's scratch `XDG_STATE_HOME` / `XDG_CACHE_HOME` are given back as the user's
  own, so an app never writes into core's scratch dir;
- in `cwd` when given (absolute, a directory), else `$HOME`: what a user service has.

`spawn.cmd {argv, app?, slice?, terminal?, folder?, cwd?, token?}`: `terminal` runs `xdg-terminal-exec`
(the terminal chosen in Settings > Apps, `xdg-terminals.list`, handlers/CONTEXT.md) `[--dir=FOLDER] -e argv`
in a scope named after the chosen entry (`--print-id`); with no argv and no `folder` it starts the
chosen entry (and action) as `spawn.app` does, on the bus when it is activatable.
`slice` (with `app`) names the slice the scope goes in, a name ending `.slice` (autostart's feature daemons: `mars-app -s SLICE --`).
`spawn.app {desktop_id, action?, files?}` runs the entry's Exec line expanded (util/exec_line.rs:
field codes, one start per file for `%f`/`%u`; the entry's `Path` wins over `cwd`).
A Terminal=true entry runs inside `xdg-terminal-exec -e`, not inside the terminal's own entry Exec:
ghostty's is `--gtk-single-instance=true`, which hands the command to the running ghostty,
outside the new scope. The launcher still sends Terminal=true entries as `spawn.cmd {terminal}`.
The environment is `child_env()`'s only. Each answers once the program has been
exec'd (a missing program is `failed` "NAME: No such file or directory"),
not when it ends. `mars-app` (mars/bin) asks for the same launch from key bindings and scripts.
An entry with `DBusActivatable=true` whose bus name has a service file or an owner is instead
called on the session bus (util/activatable_app.rs; `spawn.app`, so also `spawn.open` and
`handlers.open`): no scope, no process of ours. Running Exec on a running single-instance app
starts a second process that hands over and exits: slow, and five quick `ghostty:new-window`
launches gave two windows. A name nobody can take runs Exec once instead; any other error is
`failed`. Here only `com.mitchellh.ghostty` changes; every other entry runs Exec as before.

`spawn.open {uri}` (and `open_as_app`, calendar's and link's) asks `handlers::default_opening`
for the URI's default app (handlers/uri_opener.rs: a file's type, or `x-scheme-handler/SCHEME`)
and starts it as `spawn.app {files: [URI]}`, so a link or file gets the entry's scope and a
launch placeholder. Only without a default it runs `xdg-open URI` as an app, the first one on
PATH that is not the shim (`util::which_outside`): a candidate is skipped when its canonical file
is `$MARS_PREFIX/lib/mars/shims/xdg-open` or the one under `~/.local/share/mars/shims`, where
setup.sh linked the shims before the prefix and which an older session's PATH may still carry.
Files are compared, not folders: a dev prefix links each file, so the same shim sits in folders
that differ. core's PATH starts with the shims folder, whose `xdg-open` sends `spawn.open` back
here. The shim strips its own folder from PATH before handing anything over (options, no core,
`not_found`). Both set `MARS_XDG_OPEN_GUARD` to the arguments they hand on (core on the xdg-open
it starts, `Started::PastShims`); a shim asked for those same arguments again passes straight on
without calling core, so a copy either side missed still can't loop, while an app started on
the way opens other links through core as before. Not an absolute `/usr/bin/xdg-open`: tests put
a logging `xdg-open` first on PATH, and an absolute path would run the real one there.
Tests that open a link must give the core empty data dirs (`XDG_DATA_DIRS`, `XDG_DATA_HOME`):
with the user's, `https` resolves to the real browser's entry, which then really starts.

`spawn.adopt {pid, desktop_file}` is for apps GLib starts (GTK apps opening links and files, the
desktop portal's OpenURI, `gio open`). GLib 2.90 makes no scope of its own: it runs
`$GIO_LAUNCH_DESKTOP ARGV...` (stock `/usr/lib/gio-launch-desktop`, which only sets
`GIO_LAUNCHED_DESKTOP_FILE_PID`, points stdout/stderr at the journal, and execs ARGV) with
`GIO_LAUNCHED_DESKTOP_FILE` set, and reports that helper's pid as the app's. So
`src/mars-gio-launch` sends its own pid here and execs the stock helper after the answer: the
pid, environment (activation token, display), passed fds and journal stream stay what GLib
gave, and only the cgroup changes. Starting the argv from core instead would lose all of those
and make GLib see its "app" exit at once. The entry is found by file, not id, because GLib
passes only the path; no entry is `not_found` and the helper goes on unplaced. The process is
followed by pidfd (it stays GLib's child). DBusActivatable entries never reach the helper:
GLib calls `Activate`/`Open` on the bus and the app's D-Bus service starts it.

## launch (launch/, INTERFACE 3.1t)

Which started apps are still waiting for their first window. It hears of launches from the
user manager's app scopes (`app_scopes.rs`), whoever started them, and of bus activations from
spawn; `hypr` tells it of `openwindow` and the `hyprskeleton>>` lines. Nothing names an app
here: a scope named for an installed entry is a launch.

- `app_scopes.rs`: core subscribes to the user manager's signals (`Subscribe`; systemd sends
  `UnitNew` only to subscribers) and reads `UnitNew`, `JobRemoved` and `UnitRemoved` in one
  ordered stream. A new `.scope` named by the XDG app-unit convention
  (`app_scope::desktop_id_of_unit`: `app-[LAUNCHER-]ID(-|@)RANDOM.scope`, the ID escaped, so
  exactly one or two dash-separated parts before RANDOM; the same split xdg-desktop-portal uses
  to find an app id) waits for its start job; when that is `done` and the entry is installed,
  the scope's first process (`GetUnitProcesses`) is followed through a pidfd for its exit.
  Core's own scopes are named by the same rule (`app_scope::fresh_unit_name`, the one naming
  function): spawn's apps and adoptions, and the Settings and explorer windows
  (`Watched::started` takes the caller's desktop id).
- Timing: spawn holds the child before exec until the scope's job is `done`, then releases it.
  The stream sees the same `JobRemoved`, then asks `GetUnitProcesses` (one bus round trip) and
  reads the installed entries (cached), so the board hears of a launch about when the app execs,
  as the direct call did (it ran after `spawn()` returned, i.e. after exec): the stream adds
  well under a frame, far less than any app needs to map a window. A `spawn.cmd` as an app whose
  program is an installed entry's id is a launch too.
- Intents: spawn gives a unit at most one `app_scope::Intent` before the scope exists
  (`set_intent`), and the stream takes it at `UnitNew` (`take_intent`, also when the unit names
  no entry, so none is left behind). `NoWindow`: `spawn::start_in_background` (gamemode's
  `steam -silent`, Activity's feature switches), dropped, no card. `NewWindow`: a `spawn.app`
  (launcher, `mars-app ID:ACTION`) of an entry action whose id is `new-…window` (`new-window`,
  `new-private-window`, `new-empty-window`): the app's own word that the launch opens a window
  even when it runs already. No intent (other launchers, plain launches) is `any_window`.
- Seen in practice: ghostty's `app-ghostty-transient-PID.scope` per terminal (entry
  `transient` doesn't exist, ignored), VS Code's nested `app-ID-PID-work-PID.scope` (too many
  parts), flatpak's `app-flatpak-ID-PID.scope` follows the convention. GLib 2.90 makes no scope
  at all (libgio has no StartTransientUnit): an app a GTK app or the portal's OpenURI starts
  stays in the caller's or xdg-desktop-portal.service's cgroup and is seen only through
  `spawn.adopt`.
- Bus activations (`activation_launch.rs`): spawn tells `launch.started` itself, with no pid
  or unit, the intent as for a scope, `at_ms` when the call is sent (before it, so a running
  app's quick window finds the row). An activation of a running app makes no scope; a cold one
  runs in the app's D-Bus service unit (`app-ID.service`, which `desktop_id_of_unit` ignores),
  so the stream never announces it again. A failed call (`launch.failed`) ends the row and
  releases the card at once, before a fallback Exec, whose scope is a launch of its own. With no
  process there is no exit grace: a window, a claim, a cancel or the 12 s give-up ends it. A
  cancel only drops the card (no scope to stop); the window may still open later. A launch
  without a scope that joins a row keeps that row's pid and scope.
- A dev core in observe mode doesn't follow scopes (it would reserve cards on the live plugin)
  and refuses `launch.started`, so it tracks no launch at all, its own included.

- A window matches by class: the lowercased `StartupWMClass`, id, id's last dotted part and
  exec basename (also without `-bin`), as `Entry::window_classes` lists them; both `class` and
  `initialClass` of a mapped client count.
- Which launches get a row: app closed (no mapped window of its classes) -> always (cold
  start). App open -> only a `new_window` launch; a plain launch of an open app only raises its
  window in a single-instance app, so a card would never be claimed.
- A process gone before `GetUnitProcesses` (a single-instance app handing over to its running
  copy at once) leaves an empty scope: no row. For a cold start its exit starts the 2 s grace; a
  window of the app already open ends the row at once. For an open app's new window the started
  process is a messenger (Zen's remoting, Ghostty's `--gtk-single-instance`, `code
  --new-window`) that exits at once while the running copy opens the window, so its exit is
  forgotten and only the 12 s give-up ends a row that gets no window.
- A plain launch of an entry whose row has not given up joins that row (its pid, unit and
  process to follow), whatever order the scopes and exits arrive in. That is how a client that
  hands off works: the launcher's Settings entry runs `mars-shell open settings`, which exits
  once core has started the window in a second scope of the same entry. A `new_window` launch
  never joins: each opens its own window, so each gets its own card.
- One window ends one row, the oldest it matches: the plugin also claims for the oldest
  reservation whose class matches, and Hyprland posts `openwindow` before `window.openEarly`, so
  the `openwindow` line comes before the `claimed` one and ends the same row.
- Show delay: the plugin shows a card only when no window came within 150 ms of the reserve
  (`skeleton::SHOW_CARD_AFTER`); `reserved` is posted when it shows (`launch.card_shown`). A
  quicker window comes as `openwindow`, `claimed`, `released` with no `reserved`. Each row that a
  window ends logs `NAME: first window after N ms (card shown|no card)` at info, N from the
  scope's `JobRemoved` (`Started.at_ms`, stamped by the stream) to that window, to tune the
  delay from real use.
- Cancel of an open app's new window: the scope holds only the messenger, usually gone by then
  (`NoSuchUnit`, quiet). The running copy may still open the window; it then opens without a
  card. Closing it for the user was rejected: a window of a running app can't be told apart
  from one the user opened there.
- The mars-hyprskeleton plugin (`skeleton.rs`): `started()` sends one eval per launch
  (`hl.plugin.mars_hyprskeleton` checked inside it, `reserve(token, nil, icon, name, mars,
  class_hint or nil, scope unit or nil, 150)` (the plugin also claims a window whose process is
  in that scope) then `claim_next` with the classes as an anchored, case-blind regex: plain
  `(?i)` does not exist in ECMAScript). Success is the answer `ok`; the Lua `error()`s on a
  missing plugin or a refusal (`reserve` answers `false, why` when the spot is uncertain), which
  is logged at info, and then the row is never reserved, so no caption or release follows; the
  launch is still tracked. `mars` rows get a card but no caption at all. `Board` returns
  `Effect`s (caption on a phase change, release on removal) and the loop sends them; a claimed
  row sends nothing (the plugin consumed the slot). Names are used as the entry gives them.
- Cancel (`cancelling.rs`): the plugin sends `released` then `cancelled` for a card closed with
  the close-window binding, so the slot is already free when the cancel comes; a release is
  sent only if the row still holds one. The unit is the launch's own scope (the latest one
  after a join), named before the app runs, so the scope stopped is the one this launch made.
  Every mapped client's pid is checked first (`/proc/PID/cgroup`, a path component equal to the
  unit): a window there means the scope is not only this launch's, and nothing is stopped. When
  the clients can't be read, nothing is stopped either. `NoSuchUnit` (the scope was collected
  after an app handed off and exited) is the normal quiet case.
- `icon_path` repeats the ui's lookup (`ui/src/design/icons.cpp`: the GTK icon theme from
  gtk-4.0/settings.ini, its `Inherits`, hicolor, then pixmaps) so the plugin can load a file;
  change one and change the other.
  Per theme folder the file comes from GTK's `icon-theme.cache` (`launch/theme_cache.rs`, read
  once and kept until the cache's mtime or size changes; checked by two stats per lookup, no
  watcher) when the cache is not older than the theme folder, else from walking the folders.
  Both feed the same `best_of`, so the choice is identical; only size/context folders two deep
  count in either path. Cache flags: svg = 2, png = 4 (xpm = 1). Icons are the only lookup in
  core that reads the cache; `launch/icon_file.rs` is the one resolver.

## lens (lens/, its own CONTEXT.md)

Circle to search: the screen frozen, read, translated and searched; INTERFACE.md has no section,
lens/CONTEXT.md is its interface.

## windows (windows.rs, INTERFACE 3.1i)

Settings > Windows: spacing, focus follows the pointer, the mars-press dent, the mars-fling2snap
throw and how far it carries; also the mars-shake switch Settings > Pointer shows, whose choice
stays the `shake-off` state file the plugin's Lua and the `mars-shake` script read. The choices live in settings.toml because Hyprland's Lua reads
them there at each config load (hypr/.config/hypr/window-choices.lua, through
mars-settings.lua's line reader). To apply a change core runs that same file again (`mars_run_again`
in hyprland.lua), so the Lua is the only place that knows a spacing's pixels, a carry's seconds or an
option's name; core knows the choice names, and reads the gaps and the carry back from Hyprland
for the state.

Glass (windows/glass.rs): the numeric keys hold the values in effect, not only a Custom's, so
Custom opens on the numbers of the choice it came from and the Lua never needs the presets; core
owns the preset numbers (published as `glass.presets` for the UI's samples), the Lua owns what
each number does to Hyprland. App names and icons for classes (`solid_apps`, `windows.open_apps`)
come from `desktop::installed_apps().app_for`, as Activity's do. The always-solid apps are
one named window rule: windows.lua declares "mars-always-solid" once with its opacity effect, and
window-choices.lua re-declares it with only name, match and `enabled`. Hyprland 0.57 appends the
effects of a named rule on every re-declaration (position and object are kept, `enabled` toggles
it, the match is replaced), so adding the effect there would grow the rule at each change. The
declaration sits last in windows.lua because a named rule keeps its first place and later rules win
over earlier ones (the zen and steam rules would otherwise undo it). `windows.open_apps` offers only
classes `windows.set` would take, and answers `full` with no apps once the list is at its cap.
Ghostty keeps its text solid (windows/terminal_glass.rs): core writes the focused number (1 when
it is always solid) into `theme/ghostty-glass` and sends SIGUSR2 when the text changes, before the
Lua runs, and window-choices.lua fades only an unfocused Ghostty, by others/focused, in
`mars-terminal-glass` (an opacity effect added again wins over the earlier ones).
Panel glass (windows/panel_look.rs, Settings > Bar & Panels): `panel_glass` follows the windows'
by default. Core writes the numbers in effect to the `panel_*` keys whenever a `windows.set` leaves
them different from what following gives, so window-choices.lua only reads them (a missing key
reads as the windows' own number there). Panels have no blur of their own: they use the windows'. The shell's glass ground (`ground`, `others_ground`,
`panel_glass.ground`) is derived here once, from the opacity, never in QML: below Frosted it falls
fast to a floor of 10 with the mars-glass lens (it darkens what is behind) and 45 without it,
where a light ground over little blur can't be read; a panel ground under the floor reads at it.
Loaded plugins and `lens_draws` (mars-glass's status `drawing`: hooks in, which stay out while no
option is on or hooking failed) come from the `hypr.plugins` registry, followed and published again
on each change; windows publishes nothing before its first value, so the floor never starts wrong. A glass change
from `windows.set` publishes with the old value until the plugin's `marsstatus` line is read.
Gaps and carry are read on each publish and on `windows.hyprland_reloaded` (internal; the hypr
module tells it on `configreloaded` or reconnect). Per-frame fallbacks (a colour-managed draw goes
plain) are out of the registry's reach. Whenever mars-glass's loaded state is first known or
changes (Hyprland may list it only after its own reload), core catches up a settings file whose
`panel_edge` is missing or out of step with the panels' ground in effect,
in the file in effect only, so a trial's ground never reaches the saved file.
Not part of `hypr`: that module reads Hyprland, this one keeps saved choices.

## input (input/, its own CONTEXT.md, INTERFACE 3.1i2)

Settings > Keyboard & Mouse: settings.toml `[input]`, applied by running its hypr/input*.lua again.

## bar (bar/, its own CONTEXT.md, INTERFACE 3.1y)

Settings > Bar: the bar's shape and whether it is solid, where workspace numbers start, workspace 0's icon, where
the workspace strip and the Mars logo sit, and the order of the other items (core derives the
bar's places from them).
A named choice in a settings table (the bar's shape, the numbering, the
windows module's spacing and carry) is a `theme/choice.rs` `Choice`: a name the file doesn't
list reads as the default, and only a listed name is written.

## clicks (clicks/, its own CONTEXT.md)

A sound for every key press and pointer button press, told what to play by `sounds`
(`clicks.set`). Off by default, and off costs nothing: no thread, library or device.

## polkit (polkit/, INTERFACE 3.5)

The authentication agent; its own CONTEXT.md.

## keyring (keyring/, INTERFACE 3.5a)

gnome-keyring's password prompter, drawn by the polkit sheet; its own CONTEXT.md.

## about (about/, its own CONTEXT.md, INTERFACE 3.25a)

What Settings > About shows, read only when the page asks: no topic, nothing at start.

## startup (startup/, its own CONTEXT.md, INTERFACE 3.1o2)

Open at login: the XDG autostart folders, read when Settings asks; nothing at start.

## region (region/, its own CONTEXT.md, INTERFACE 3.25b)

Settings > Date & Language and the clock's hours: timedate1 for the time, a root helper for
the locale, settings.toml's `[clock]` for 24-hour.

## firewall (firewall/, its own CONTEXT.md, INTERFACE 3.25d)

Settings > Firewall: ufw through a root helper's socket, read only while the topic is followed.

## users (users/, its own CONTEXT.md, INTERFACE 3.25c)

Settings > Users: accounts-daemon for the accounts, `passwd` for your own password. Nothing
runs while no `users/*` topic is followed.

## test (test.rs)

The test profile's modules (`test`, `test2`): one topic of each kind, a family with arguments
(`test.echo/*`), and commands that drive the hub the ways the conformance tests need: publish,
`rows` (a list of `n` made rows of `size` bytes from id `r<from>`, for lists too big for one line),
flood (each value differs so every patch carries it), `sleep` (holds the module, so its mailbox
fills, without holding the loop), `block` (holds the loop thread: the stall detector's case),
panic, a prompt of the fake kind `test` ("right" ends it; anything else is a wrong password),
act (observe mode), and `hang` (answered only by `release`, after the 300 ms timeout). `count` is
latest-wins per `target`, as a slider is per control. It registers a quieter for notify:
"[quiet]" in a summary is shown elsewhere, "[maybe]" isn't sure yet.
