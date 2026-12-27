# handlers: which app opens a file

Topic `handlers.defaults` (state), the shape the Settings page reads:
`{roles: [{role, app: app|null, choices: [app], elsewhere: [{app, count}]}]}` with every
`app = {id, name, icon, terminal}` (as `handlers.list` gives them), roles in page order; a
chosen terminal that isn't installed is `{id, name: id, icon: null, terminal: false,
installed: false}`.

Interface: INTERFACE.md 3.1o. Apps come from `util::desktop::installed_apps()` (the one
`.desktop` reader; `Entry.mime_types` is its `MimeType=`, `Entry.data_dir` the data dir the
winning file came from). Types and their parents come from `files::mime::MimeDb`.

## Lookup (XDG MIME Apps spec 1.0.1, resolved as GLib 2.90 resolves it)

- Levels, highest first: `$XDG_CONFIG_HOME`, each `XDG_CONFIG_DIRS` entry, then each data dir's
  `applications/` (`$XDG_DATA_HOME` first). In each level, `{desktop}-mimeapps.list` for every
  `XDG_CURRENT_DESKTOP` entry (lowercased) comes before `mimeapps.list`. GLib puts the user's
  data dir before the system config dirs; the spec's order is used here and the two only differ
  when `/etc/xdg` and `~/.local/share/applications` both carry a list.
- Keys and `MimeType=` values are compared after unaliasing (`MimeDb::canonical`).
- For the type and then each ancestor (`MimeDb::lineage`, breadth first), as GLib's
  `g_app_info_get_default_for_type` does: the `[Default Applications]` ids of every level, then
  that type's associations; the first one installed that takes files is the default. So an
  explicit default for `text/plain` loses to an app that declares `text/x-python` for a Python
  file, and wins when nothing declares it.
- Associations, per level: its `[Added Associations]` ids (unless blocked), then its
  `[Removed Associations]` ids join the block list, then (data levels) the entries from that
  data dir declaring the type, minus blocked. So a removal blocks its own level and lower ones,
  never a higher Added; the block list carries on into the ancestors, as GLib's does.
- Each read (`Read::now`) indexes every level once (`choices.rs` `Lookup`: per level, type ->
  ids of each list group and type -> declaring entries), so a lookup is a few map hits per
  lineage type, cheap enough for `handlers.defaults` to look up every type of a role.
- Documents are not archives. shared-mime-info makes every office, OpenDocument and e-book type
  a subclass of `application/zip` (and RTF one of `text/plain`), so GLib's lookup lands a
  `.docx` on whatever opens zip files, and Files opened it as an archive. A type in
  `files/mime/documents.rs` (OOXML, OpenDocument, the old Office types, RTF, EPUB, XPS) is looked
  up through `MimeDb::opening_lineage`: its own lineage minus those two generic parents, so an
  app declaring the type, a `[Default Applications]` line naming it, or an app declaring one of its
  other parents still wins, and only the zip and plain-text fallbacks are gone. The rule is
  by type, not by app: any archive app installed later is kept off documents too. This is a
  deliberate difference from GLib (`tests.rs` records it for `.odt` and `.xlsx` against the gio
  golden); a program calling `g_app_info_get_default_for_type` itself still sees the archive app,
  which only matters when that program is not started by us: everything in the shell, the
  launcher, the xdg-open shim and Files asks this module. The same table gives the explorer its
  kind, so `is_browsable` is false for these files and a double click never browses them.
- `mimeinfo.cache` is never read; the desktop files' `MimeType` stand in for it. GLib reads the
  cache, which lists each type as written (sorted), so an app declaring an alias
  (`audio/x-flac`) comes after the apps declaring `audio/flac`: the declared keys are sorted
  the same way.
- A type that would run (lineage holds `application/x-executable` or `application/x-desktop`)
  opens as its first `text/*` type; without one it has no default, so a downloaded program or
  `.desktop` file never runs on double click. Picking an app explicitly still works.

## The apps stamp

`all` and `list` both carry a stamp of the offered-apps list (`stamp_of`: a hash of the apps'
JSON, so it moves only when that answer would), so the explorer keeps one `handlers.all` answer
and refetches it only when `list` reports another stamp. It follows `installed_apps()`, which
rereads when an `applications` folder's mtime moves.

## Launching

`spawn::start_app_with_files` starts the entry as `spawn.app {files}` does (util/exec_line.rs,
as uwsm 0.27 did): `%f %F %u %U` expanded (one instance per file for `%f`/`%u`, `file:` URIs for
`%u`/`%U`), `Terminal=true` apps in a terminal, and arguments refused for an entry without a
field code, which is why such entries are never offered.

`spawn.open` asks `default_opening` (uri_opener.rs) for one URI: an absolute path or a local
`file://` URI goes by the file's type as above, any other `SCHEME:` by `x-scheme-handler/SCHEME`
(through the same levels and lineage; such a type has no parents). `file:/x`, `file:///x`,
`file://localhost/x` and any letter case of the scheme are one local path (util/file_uri.rs).
The answer is an `Opening`, so what may reach the real xdg-open is a matter of type:

- `App`: the default app, with the path or link.
- `ShowInFolder`: a file no app opens by default (an unknown ending, a program). spawn asks
  the file manager on the bus to show it selected in its folder (util/file_manager.rs:
  `org.freedesktop.FileManager1`, or the dev name the explorer serves outside the live
  profile). Only when nobody is there to ask does it start the default file manager on the
  folder, and with none set either it is `no_app`; a file manager that fails or doesn't
  answer is an error, not a second window. Such a file is never left to the real xdg-open,
  which picks by content: a web page saved as `received.bin` would reach the browser, and the
  never-runs rule above would be undone.
- `UnhandledLink`: a link whose scheme has no default. Only this goes to the real xdg-open.

A `ShowInFolder` also carries an `Offer` when `offer.rs` names an app for the type's kind
(LibreOffice for office types and RTF, Foliate for EPUB, by catalog id: the Store's
`org.libreoffice.LibreOffice`, which `store/curated/office.toml` links, and Flathub's
`com.github.johnfactotum.Foliate`; not XPS, which LibreOffice can't open). With a UI connected
(`ui.shown`), spawn then raises the prompt instead of showing the folder: a `prompts` row of kind
`open.install` owned by this module, `{files, mime, noun, app, app_name, can_show}`, `can_show`
true because showing the folder is the fallback the prompt must still offer. `handlers.open` without
`app` does the same when every path without an app has an offer: it opens the others, and the
prompt holds all the paths of the first offered app (`offered` in the reply, `can_show` false); a call with
`app` never offers. Without a UI the old behaviour stays. `without_offer: true` on either call
is how the prompt itself asks again (its Show in Files, and opening the file once the app is
installed) without raising a second prompt. The module only removes the row on `prompt.cancel`;
the install runs in the UI through the Store's own plan flow (qml/openwith/CONTEXT.md), so
nothing installs without its confirmation.

Text that is neither an absolute path nor a link (a relative path, a `file:` URI of another
host) is refused with `bad_request`: xdg-open would read it as a file and pick by content. The
xdg-open shim (`$MARS_PREFIX/lib/mars/shims`) keeps the same rule: it runs the real xdg-open only
when the core can't be reached or the arguments aren't one path or link, never because the core
refused. The shell's own QML opens links with `spawn.open`, never `spawn.cmd ["xdg-open", ...]`,
which runs whichever xdg-open core's PATH finds first.

## Writing mimeapps.list

Only `$XDG_CONFIG_HOME/mimeapps.list` and the `{desktop}-mimeapps.list` beside it that already
sets the type (it would win otherwise). The file is kept as lines: only the changed keys are
rewritten, a missing key goes at the end of its group, a missing group at the end of the file;
comments, unknown groups and keys stay as they were. A type's lines are found by canonical key:
the first (under any alias) is rewritten as the canonical type, other lines of it (aliases,
duplicates) go, so no stale line can still win when read. A default goes in `[Default
Applications]`, first in `[Added Associations]` (GLib's `set_as_default_for_type` appends there;
first is a choice here, so the pick also leads the recommended apps) and out of `[Removed
Associations]`. Written as `.NAME.mars-XXXXXX` beside the target (same mode), fsynced, renamed
over it, then the folder fsynced. A symlinked list is written at its target, so a stowed list
keeps its link. The writing is `util/atomic_file.rs`'s `write_atomically`, shared with startup.
`MimeAppsList` is a thin wrapper over `util/kept_lines.rs`'s `KeptLines` (the one line-keeping
INI editor, shared with startup: `values`, `set_where`); `xdg-terminals.list` is read through
it too.

Every command that writes (`open` with `remember`, `set_default`, `set_role`, the terminal pick)
holds the module's one write lock (a `tokio::sync::Mutex` owned by `run`) from reading the lists
to the last file written, so two quick picks can't both read the old state. Outside writers
(GLib, xdg-mime, a browser's "make default") are not locked out: the last writer wins, as
between any two of them.

Distro defaults are not seeded into the user's list (they would look like the user's picks and
undo them): `$MARS_PREFIX/share/applications/hyprland-mimeapps.list`, a data dir's list that the
package ships and a dev prefix gets from `tools/install` (both made by `tools/mimeapps`, the
one generator), names Files for folders and the archives it browses, the viewer for the
pictures and PDFs, mpv (`mpv.desktop`'s video and audio types, read at build time) for video
and music, and `micro.desktop` for text and the common code and data types (a fixed list
there: micro's own entry declares `text/html` and none of JSON, YAML or TOML). `/etc/xdg` stays
the admin's own: it is read above every data dir, and `root/apply.sh` removes the one it once
wrote there. A `[Default Applications]` line of any level beats every level's associations for
its type, so these win over declaring apps and lose to any pick of the user's. A type's own
entry is asked before its ancestors' defaults, so `text/html` and `application/xhtml+xml` stay
with the browser and `image/svg+xml` with the viewer though they descend from `text/plain` and
`application/xml`, both micro's. Two consequences, both intended: an archive app installed later
doesn't take archives by declaring them (pick it once), and picking another Files app leaves
archives on Files. A default naming an app that isn't installed is skipped, so removing mpv or
micro in the Store needs no change. Lines setup.sh seeded into users' lists before stay (no
migration).

## Default apps (Settings > Apps > Default apps)

`roles.rs` is the one table of roles: each has a main type (what the row shows and what
`xdg-settings`, GNOME and `mars-app -m` read: `x-scheme-handler/http` for the browser), a scope
of other types, and maybe a registered Category. It answers through the same lookup and writer:
no list of its own. Scopes: `Main` (the main type only), `Types` (a fixed list: the browser's
https, html, xhtml), `Family` (every `image/`, `video/`, `audio/` type an installed app
declares) and `Descends` (text: every type an installed app declares that is a `text/` type or
descends from `text/plain`, minus any type whose lineage another role's scope holds, so html,
xhtml and svg stay the browser's and the images'). Scopes are disjoint, so no type flips
between two rows. `about`/`unknown` schemes are not in the browser's scope: xdg-utils'
`xdg-settings set default-web-browser` writes them with http/https, but nothing opens them
through the lookup.

Choices: apps declaring the main type (recommended and related, as `list`), apps carrying the
role's category, offered as `list` offers, taking `%u`/`%U` for the scheme roles (GLib looks up
scheme handlers among URI-taking apps) and `%f %F %u %U` otherwise; plus the current default,
NoDisplay or not. A category app (an editor whose entry declares no text type) becomes the
default through `[Added Associations]`, which the spec has for exactly that. `elsewhere` counts
the other apps that are the default of the role's other types: for text all of them, otherwise
the ones the current app declares. A default only a system level's `[Default Applications]`
names (`/etc/xdg`, data dirs) doesn't count: a pick takes those types anyway. Never a majority vote: the row shows the main type's default.

`set_role` writes the main type, plus each scope type the new app declares whose default is the
old app, implied, or none; a type someone named another app for in `$XDG_CONFIG_HOME`'s lists
(Open With > Always) stays, while one only a system level names moves. Text also moves every
type the old app held, declared or not. Picking the current app again ("Use X for all") also
takes the named third apps' types (text: all of them). A type the new app already opens without
the user's lists naming it first is written too, so the pick holds when another app that
declares it is installed later.

`handlers.defaults` is published only while followed: `run` waits on `hub.subscribed`, then
`DefaultsWatch` (defaults_watch.rs) watches `$XDG_CONFIG_HOME` and every data dir's
`applications/` folder and its subfolders (CLOSE_WRITE, MOVED_TO/FROM, DELETE, CREATE). A
mimeapps or xdg-terminals list, a `.desktop` file or a folder there republishes once changes
have been quiet for 150 ms, or 1 s after the first of a longer burst (`Settling`); a `.desktop`
or folder change first drops `installed_apps()`'s index (its folder-mtime key misses in-place
edits and subfolders), and a folder change rewatches. A queue overflow counts as all of these.
The module's own writes (`open` with `remember`, `set_default`, `set_role`) republish at once,
without waiting for inotify (a symlinked list is written in its target's folder, unwatched).
The read runs off the command loop (`spawn_blocking`, its handle a `select!` branch); changes
during a read make one more read after it. A watch that failed is started again on the next
subscribe or own write. The last follower leaving drops the watch and its fd. Folders that
don't exist when the watch starts are not waited for. Not watched, by choice: the config
dirs (`/etc/xdg`) and a symlinked list's target folder; a change there shows at the next
follow or own write.

The terminal is not a MIME type. Its choice lives where xdg-terminal-exec (the reference
implementation of the proposed XDG Default Terminal Execution spec) reads it,
`xdg-terminals.list`, so everything opens the same one: `mars-app -t` (SUPER+Return) starts
`xdg-terminal-exec --print-id`'s entry and action (xdg-terminal-exec is a dependency, so no
fallback), core's `spawn.cmd {terminal}` with nothing to run does the same, and with a command
or folder, like `Terminal=true` entries, runs `xdg-terminal-exec` in a scope named after that
entry; GLib runs Terminal=true apps with it too. The current choice is asked of
`xdg-terminal-exec --print-id` (its own lookup, levels, fallbacks and cache), never resolved
here. `spawn` and this module (for `handlers.defaults`) each keep the answer (`ChosenTerminal`)
and ask again only when a
`[desktop-]xdg-terminals.list` it reads (config home and dirs, `DATA_DIR/xdg-terminal-exec/`)
or a data dir's `applications/` folder changes mtime (an install or removal of a terminal
changes xdg-terminal-exec's pick too); a pick writes the user's list, so it moves that. A pick
goes first in the user's list with the entry's `new-…window` action (spawn's rule,
`new_window_action`) when it has one; the other lines (fallbacks, `-id` exclusions,
`/directives`) stay. `root/etc/xdg/xdg-terminals.list`
names Ghostty until the user picks; without it xdg-terminal-exec would take any installed
terminal (foot, the rescue one).

Ghostty and single instance: its entry and its `new-window` action both run
`ghostty --gtk-single-instance=true`. With an instance running, a second such process only asks
it for a window: `--working-directory` alone is dropped (the window opens in `$HOME` or the
focused window's folder), while `-e CMD` still runs, the folder honoured, in a process of its
own. Only `ghostty +new-window [--working-directory=D] [-e CMD]` (1.2+) carries both into the
running instance, and no entry or action has that Exec line. So a folder with nothing to run
(the launcher's "open in a terminal") runs `$SHELL` (else the passwd login shell, else
`/bin/sh`) through `-e`, which every terminal keeps the
folder for. The bare window (SUPER+Return,
`mars-app -t`) goes on the bus (`DBusActivatable`, `ActivateAction new-window`).

SUPER+B and SUPER+F are `mars-app -m x-scheme-handler/http` and `mars-app -m inode/directory`:
`handlers.new_window {mime}`, the type's default (as `list` answers) started with its first
`new-…window` action, or plainly without one; with no core running mars-app asks `xdg-mime`.
The browser is `http` everywhere, the main type of the browser role. The Files app needs no
case of its own: its Exec line opens the explorer.

## Tests

`tests.rs` builds temp XDG trees (no host lists). `associations_match_what_gio_answers_for_the_same_lists`
reads the fixed tree `daemon/tests/fixtures/handlers/gio` (apps, user, desktop-specific, system
config and system data lists, and the slice of shared-mime-info's aliases and subclasses those
types need) and compares default and recommended with `gio_mime.tsv` beside it. GLib takes an
app's types from `applications/mimeinfo.cache`, not from the desktop files, so the fixture
keeps that file too. `record_gio.sh` regenerates the cache and re-records the golden with
`gio mime TYPE` under those XDG dirs; run it after changing the fixture. `Settling` and `Changes` (the
debounce and the event sorting, overflow included) have unit tests. The role tests use the
host's shared-mime-info (aliases like `audio/x-flac`, `text/x-c`) and pass the terminal choice
in, so they never run xdg-terminal-exec.
