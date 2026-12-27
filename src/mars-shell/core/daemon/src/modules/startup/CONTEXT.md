# startup: Open at login

Interface: INTERFACE.md 3.1o2. Settings > Apps' "Open at login" page and each app's page follow
the topic `startup.entries`. Only while it is followed, `entries_watch.rs` watches each autostart folder
and its parent (a folder made later), and a change (dot files aside: they are temporaries)
lists again after 150 ms of quiet; a write of our own lists at once. The generator's
environment (below) costs a few processes, so `mod.rs` keeps the `Places` it gives: worked out
once per subscribe and again after each reload of ours, dropped on unsubscribe. A command
works it out when nothing is kept and hands it back to the loop.

## What the session starts (systemd 262, checked against its source and the binary)

- uwsm's session target pulls in `xdg-desktop-autostart.target`, and
  `systemd-xdg-autostart-generator` turns each entry of `$XDG_CONFIG_HOME/autostart` and every
  `XDG_CONFIG_DIRS` folder's `autostart` (unset: `/etc/xdg`; set but empty: none) into
  `app-NAME@autostart.service`.
  The folders are the list: there is no Mars list beside them, so apps that add themselves
  (they write the user folder) and every other tool agree with it.
- The first regular file per name wins, user folder first (`foo` and `foo.desktop` are one name);
  dot files, backup names (`~`, `.bak`, `.old`, `.dpkg-*`...), folders and dangling links are
  skipped, and a skipped file masks nothing. A file that doesn't parse counts as hidden, so it
  still masks.
- The parse (`autostart_file.rs`, settled by the parity fixtures): only `[Desktop Entry]` is
  read. The file fails on a non-comment line that isn't UTF-8 (in any group), a section header
  without `]`, a `Hidden`/`X-systemd-skip` that isn't a boolean, or an escape other than
  `\s \n \t \r \\ \;` in a string key the generator reads (Name, Exec, Path, TryExec, Type,
  the condition and phase keys); other keys' escapes don't matter. Duplicates: booleans keep the
  last, every other key the first (a later copy isn't even unescaped). `OnlyShowIn`/`NotShowIn`
  with a bad escape are ignored, so a later copy can count. A line ending in an odd number of
  backslashes continues on the next line; lines without `=` are skipped.
- No unit for: `Hidden`, `X-systemd-skip`, `Type` other than Application, no or empty `Exec`,
  a `TryExec` or `Exec` program not found, `X-GNOME-Autostart-Phase` with `OnlyShowIn` only
  GNOME. Any other phase only adds GNOME to `NotShowIn`.
- `OnlyShowIn`/`NotShowIn` become an ExecCondition checked against `XDG_CURRENT_DESKTOP` at
  start: the first desktop named in either list decides, else it runs unless `OnlyShowIn` is set.
- **`X-GNOME-Autostart-enabled=false` is not read**: such an entry starts, and shows on. The
  only off switch is the spec's `Hidden=true`.
- `AutostartCondition` and `X-KDE-autostart-condition` become a condition only when
  `gnome-systemd-autostart-condition` / `kde-systemd-start-condition` is on the generator's PATH;
  without it (as here) the unit starts every time. So the list shows no "conditional" state.
- The generator sees the **user manager's** environment, not core's (manager.c: the manager's
  own environment, PATH set to `systemd-path search-binaries-default`, the session variables
  dropped, then each user environment generator in turn, environment.d included). What
  `systemctl --user import-environment` (uwsm) adds later never reaches it. `generator_env.rs`
  rebuilds that from `/proc/$MANAGERPID/environ` (core's own environment when core wasn't
  started by the manager) and takes PATH, `XDG_CONFIG_HOME` and `XDG_CONFIG_DIRS` from it. That
  PATH is `/usr/bin` and the like plus what environment.d adds (a dev prefix puts its `bin/`
  there), so it finds `mars-app` in `$MARS_PREFIX/bin` and never `~/.local/bin`.
  `would_start` takes the PATH and the desktops as arguments, so the parity test can hand it
  the generator's.
- The generator runs when the user manager starts or reloads, and a manager can outlive a
  logout (another session, the stop delay), so after every set/add/remove core calls the user
  manager's `Reload` (D-Bus, `util/user_manager.rs`): it only regenerates units and starts
  nothing. The reload runs beside the command loop, one at a time; changes made during one
  share one more after it, and a set that changes nothing doesn't reload. A change still shows at the next login, never at once. A unit's exit result says
  nothing about the start (the unit lives as long as the app and `mars-app` leaves its cgroup),
  so the list shows no "didn't open" state.
- `startup.set_app` is one app's switch: all its entries under one lock, so a second flip never
  meets a half-done first. An entry is an app's by file name, by its link, or by its command
  (`AppIndex::started_by`): the program goes by a name of the app, or it is the app's `Exec` program
  and the command holds every plain word of that `Exec`, or a lone app started through `env` would
  own each entry that is. The entries are read again when `apps.installed` changes: a package puts
  its login entry down before its launcher.

`tests.rs` runs the real generator on the same fixtures in a tempdir and compares the names it
starts (conditions run with `XDG_CURRENT_DESKTOP=Hyprland`) with `starts_at_login`; it is
skipped with a message when the generator isn't installed.

## Listing and switching

- Listed: what starts now, plus what the user switched off. A user file that is only `Hidden`
  (a stub) shows the system entry under it. A user-folder entry whose program is gone shows
  as not installed and can be removed; a system one is the package's and isn't listed. An
  orphan stub (its system file left with the package) is not listed and stays. A full user
  copy over a system entry (another desktop's settings, by hand) is installed when either file
  would run: On deletes a copy that wouldn't run itself, so the system entry takes over.
- Origin: `you` when the file says `X-Mars-Added=true`, else `system` when a config dir has the
  name, else `app` (the app wrote it). Remove takes only `you` entries and not-installed
  ones: an app recreates its own file from its own setting, so Off is the honest switch.
  Remove deletes the user file, or, when a config dir has the name, writes the stub over it:
  deleting would let the system entry start again.
- Off writes `Hidden=true` into the user file (a full file keeps every other line,
  `util/kept_lines.rs`) or, for a system entry, writes the stub. On deletes a stub, else drops
  `Hidden`. A linked user file is replaced by a file of its own (the target's text plus the
  change): autostart links usually point at a launcher entry or a package file, which must not
  change. A file gone before the write is `not_found`; nothing is written (an empty file would
  mask the system entry).
- Added entries: `Exec=mars-app --login ID` (by name, so a changed `MARS_PREFIX` keeps them
  working) so the app starts the way the launcher starts it, from its current desktop entry.
  Entries written before named it by path (`~/.local/share/mars/bin/mars-app`): when the module
  starts (acting cores only), `mars_app_by_name.rs` rewrites every `X-Mars-Added` entry whose
  Exec is `/ANY/PATH/mars-app --login ID` to the name. No `TryExec`: an app's first
  Exec word (`flatpak`, `env`, `sh`) often outlives the app. Once the desktop id is gone,
  `mars-app --login` exits quietly with a journal line, and the list shows the entry as not
  installed (from the app index, not the file). Not a link to the app's file: switching it off
  would write into the package's file.
- The Add list leaves out apps whose desktop id already has an entry: `foo` and `foo.desktop`
  are one id, and a linked entry also counts under its target's file name.
- Writes go through `util/atomic_file.rs` (`Link::Replace`); its temporary is
  `.NAME.mars-XXXXXX` beside the file: the generator reads every regular file in the folder,
  and skips dot files.
- Each command runs in a task of its own; set, add and remove hold one lock across their
  read-modify-write, so two never interleave.
