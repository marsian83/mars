# Install layout

Mars is installed under one prefix, `MARS_PREFIX` (`/usr` for a package). Every reader finds
Mars's programs and files through it (shell `${MARS_PREFIX:-/usr}`, Lua `mars_prefix`). The top-level `Makefile` (work done by `tools/install`) lays the tree out.

## The tree

| Path under the prefix | What | From the checkout |
|---|---|---|
| `bin/` | the built programs (each project's `make install`), and a link `NAME -> ../lib/mars/bin/NAME` for each script with a `learn:` line and for `mars-app` (startup entries name it bare) | |
| `lib/mars/bin/` | every script | `mars/.local/share/mars/bin` |
| `lib/mars/libexec/` | internal helpers, built (`mars-gio-launch`, `mars-mount`, `mars-link`) and scripts (`mars-first-login`, `mars-refresh`, `mars-desktop-recover`, ...) | `mars/.local/share/mars/libexec` |
| `lib/mars/shims/` | `xdg-open`, first on the session's PATH | `mars/.local/share/mars/shims` |
| `lib/mars/plugins/`, `lib/mars/qml/`, `lib/mars/dictate/` | Hyprland plugins, the Calculator's QML plugin, the dictation code | their projects |
| `lib/systemd/user/` | user units, slices and drop-ins (`hypridle.service.d`, ...) | `mars/.config/systemd/user`, `ghostty/.config/systemd/user` |
| `lib/systemd/user-preset/90-mars.preset` | the units on by default | `tools/90-mars.preset` |
| `share/mars/hypr/` | Mars's Hyprland settings and `hypridle.conf` | `hypr/.config/hypr` |
| `share/mars/theme/` | schemes, templates, catalogs | `theme` |
| `share/mars/{brand,browser,data,store,welcome}/`, `features.toml` | data | `mars/.local/share/mars` |
| `share/mars/cleanup.toml` | the cleanup budgets' defaults | `mars/.config/mars` |
| `share/mars/feels.json`, `settings-index.json` | the shell's springs and the Settings search index, read at run time | `src/mars-shell/ui`, installed by mars-shell's own `make install` (`install-data`) |
| `share/mars/dbus/` | activation files for names other packages also serve (notifications, keyring prompts, FileManager1), put in front per account by a link each in `~/.local/share/dbus-1/services` | `mars/.local/share/mars/dbus`, `mars/.local/share/dbus-1/services` |
| `share/dbus-1/services/` | the Calculator's and the portal backend's activation files | `mars/.local/share/dbus-1/services` |
| `share/applications/`, `share/xdg-desktop-portal/portals/` | desktop entries, `mars.portal` | `mars/.local/share` |
| `share/pipewire/`, `share/wireplumber/` | PipeWire and WirePlumber settings and scripts | `mars/.config`, `mars/.local/share/wireplumber` |
| `share/uwsm/env-hyprland.d/50-mars` | the session's environment: `MARS_PREFIX`, PATH, toolkit settings. uwsm sources `uwsm/env-DESKTOP.d/*` from every XDG data and config folder, `/usr/share` first and `~/.config` last, so the person's own env files win | `uwsm/.config/uwsm/env.in` |
| `share/mars/zsh/` | `zshrc` (loads `setup.zsh`, the shell's setup and Oh My Zsh, then `aliases.zsh`) and `user-zshrc`, the `~/.zshrc` mars-first-login makes | `zsh/` |
| `share/mars/{ghostty,foot}/` | the terminals' settings, which the account's config loads | `ghostty/.config/ghostty`, `foot/.config/foot` |
| `share/mars/{btop,vscode,electron}/` | btop's, VS Code's (and its background picture) and the flags files' defaults, copied into home once | `btop`, `vscode`, `electron` |
| `SYSCONFDIR/xdg/gtk-{3,4}.0/settings.ini` | GTK's settings, under the person's own | `gtk/.config` |
| `SYSCONFDIR/makepkg.conf.d/mars.conf` | AUR builds without tests, LTO or debug packages | `mars/.config/pacman/makepkg.conf` |
| `SYSCONFDIR/xdg/xdg-desktop-portal/hyprland-portals.conf` | which portal serves what (`/etc` for `/usr`; the package xdg-desktop-portal-hyprland owns the `share` one) | `mars/.config/xdg-desktop-portal` |

A file that names a program path is a template, `NAME.in`, with `@MARS_PREFIX@` replaced at
install: the units, the D-Bus files and the uwsm env. Desktop entries name bare programs and
find them on PATH.

Left out of a package (only a checkout uses them): `mars-hypr-plugins`,
`mars-helper-git-date-commit`, `mars-plugins-repair`, `mars-calculator-rebuild` and their units,
and the build queue's shims.

## Per account

`mars-first-login.service` (enabled by the preset) runs before the session starts and makes,
only where missing, `~/.config/hypr/hyprland.lua` (it requires `$MARS_PREFIX/share/mars/hypr/hyprland`,
reading `MARS_PREFIX` when Hyprland loads it, so one file serves `/usr` and a dev prefix),
`user.lua`, `monitors.lua`, `idle-steps.conf`, and for an account new to Mars the Welcome and
dictation-off seeds. Over Mars's other defaults it makes the person's files the same way: for zsh,
foot and Ghostty a small file that loads the prefix's, their own lines after it (`~/.zshrc`,
`foot.ini` with `include=`; Ghostty's `config` names the prefix's and then `user` beside it, as
Ghostty reads named files after the one naming them), for a dev prefix a `makepkg.conf` that
sources its etc's, and a copy of btop's, VS Code's `settings.json` and the code and Electron flags
files (those apps read only their own file). Mars's aliases are in `share/mars/zsh/aliases.zsh`;
a person's own go in `~/.zshrc` or `$ZSH_CUSTOM`. It never writes over a file that exists. It runs again at every session
start (`graphical-session-pre.target`), also when the user manager outlived the last session. It also links each file of
`share/mars/dbus` into `~/.local/share/dbus-1/services` where nothing is there (a link, so an
update follows), FileManager1's only while Settings leaves Files the file manager (`[files]
file_manager`; switched off, its link goes).

## make install

    make install [PREFIX=/usr] [DESTDIR=...] [SYSCONFDIR=...] [PROJECTS=...]

`install-desktop` copies the files above (only those git keeps, never untracked ones; every file outside git).
`install-projects` runs `make -C src/P install PREFIX=... DESTDIR=...` for each `P` in
`PROJECTS` (`mars-nightlight hypr/plugins/mars-glass`, or `all`: every project whose Makefile
installs under `PREFIX`), so a package recipe installs one project at a time. `PROJECTS` is empty
unless given.

## make dev-install

    make dev-install [PREFIX=~/.local/share/mars/dev]
    make dev-uninstall [PREFIX=...]

The same tree for a machine run from this checkout:

- Files and scripts are links into the checkout, so an edit is live (folders such as
  `share/mars/hypr` and `lib/mars/bin` are one link each). The dev-only scripts and the build
  shims are there too.
- Programs, plugins and mars-shell's data are what each project's `make install PREFIX=...`
  puts there (setup.sh runs them), never links to build trees: an install is the moment a build
  goes live. dev-install leaves those real files as they are.
- Templates are rendered with the dev prefix, into the prefix and where the session reads them:
  user units (and the hypridle drop-in) in `~/.config/systemd/user`, the Calculator's D-Bus file
  in `~/.local/share/dbus-1/services`. The claimed D-Bus names (all but FileManager1's, which follows
  Settings > Files and is mars-first-login's) are linked there as mars-first-login links them.
- `~/.config/environment.d/50-mars.conf` sets `MARS_PREFIX`, puts the prefix's shims, scripts
  and programs first on PATH, the prefix's `share` first in `XDG_DATA_DIRS` (uwsm's env file,
  desktop entries) and its `etc/xdg` first in `XDG_CONFIG_DIRS` (GTK's settings, the portals). It takes effect at the next login.
- `share/mars/dev-checkout` holds the checkout's path, for tools that only make sense there.

It never replaces a file it didn't make, outside the prefix; links to nothing or into the
checkout (stow's) it does replace. Run again, it adds what is new and removes the links it made
whose source is gone. What it made is listed in `share/mars/dev-installed`, and
`dev-uninstall` removes exactly that.

## A machine run from a checkout (setup.sh)

`setup.sh` exports `MARS_PREFIX=~/.local/share/mars/dev`, runs `tools/install dev-install` and
then `mars-first-login` before anything else writes the account's state, builds every project
with `PREFIX` set to the prefix, and stows only what the prefix doesn't serve to home readers
(`mars` without the `.in` templates and the claimed D-Bus files; uwsm's env comes from the
prefix's `share/uwsm`). SUPER+SHIFT+R runs `lib/mars/libexec/mars-refresh`: with a dev prefix
(`share/mars/dev-checkout`) that checkout's `setup.sh`; installed from packages, it reloads
Hyprland (swapping the plugins pacman replaced) and restarts the shell.

A machine set up before the prefix moves on its next run. Before dev-install, each copy setup.sh
used to install in home (`~/.local/bin`, `~/.local/share/mars/{libexec,plugins}`,
`~/.local/lib/mars/qml`) is copied into the prefix where it has none, so units and keys that name
the prefix work before the builds overwrite them (and if a build fails); a carried copy makes its
project build again. Right after dev-install the user manager gets `MARS_PREFIX`, the prefix's PATH
and `XDG_DATA_DIRS` (the old shims folder taken off PATH), before any unit is restarted, and each
templated unit sets `MARS_PREFIX` itself. A unit whose program isn't there yet is not restarted.
The running Hyprland gets the same through `hl.env` (only its environment, also when an older
Hyprland than the installed one runs). Enable links left dangling by units that became templates
are made again, and stow no longer links the shims (their old links go). `hyprland.lua`'s old
require line is rewritten by `mars-first-login` at the next login, before Hyprland starts (it does
nothing while a Hyprland of the account runs, which would reload and load every plugin again); it
also makes a stowed `~/.config/hypr` real files and carries an old `monitors.conf` into
`monitors.lua`. Until that login, `hyprland.lua` keeps loading plugins and helpers where the old
layout has them, and the old home copies stay; they go on the first run whose Hyprland started
with the prefix. `mars-gio-launch` stays a link to the prefix's while the session's
`GIO_LAUNCH_DESKTOP` still names it.

Mars's defaults for zsh, the terminals, btop, VS Code, the flags files and makepkg were stow's
links into the checkout, written through by apps and people. `tools/move-defaults` (run before
`mars-first-login`) makes each the account's own: a link still as git has it goes (and
`mars-first-login` makes the file over the prefix's); one written through is kept, for `~/.zshrc`
and Oh My Zsh's `aliases.zsh` only the lines added after Mars's, under the file that loads Mars's
(else the whole file), and the checkout's copy is made git's again, the edited one kept in
`~/.local/state/mars/moved-defaults`. stow no longer links them.

When `MARS_PREFIX` doesn't reach Hyprland, the `hyprland.lua` stub tries the dev prefix
(`~/.local/share/mars/dev`) before `/usr`.

Tested by `tests/install/run`.
