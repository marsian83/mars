# Install layout

Mars is installed under one prefix, `MARS_PREFIX` (`/usr` for a package). Every reader finds
Mars's programs and files through it (shell `${MARS_PREFIX:-/usr}`, Lua `mars_prefix`). The top-level `Makefile` (work done by `tools/install`) lays the tree out.

## The tree

| Path under the prefix | What | From the checkout |
|---|---|---|
| `bin/` | the built programs (each project's `make install`), and a link `NAME -> ../lib/mars/bin/NAME` for each script with a `learn:` line | |
| `lib/mars/bin/` | every script | `mars/.local/share/mars/bin` |
| `lib/mars/libexec/` | internal helpers, built (`mars-gio-launch`, `mars-mount`, `mars-link`) and scripts (`mars-first-login`, `mars-desktop-recover`, ...) | `mars/.local/share/mars/libexec` |
| `lib/mars/shims/` | `xdg-open`, first on the session's PATH | `mars/.local/share/mars/shims` |
| `lib/mars/plugins/`, `lib/mars/qml/`, `lib/mars/dictate/` | Hyprland plugins, the Calculator's QML plugin, the dictation code | their projects |
| `lib/systemd/user/` | user units, slices and drop-ins (`hypridle.service.d`, ...) | `mars/.config/systemd/user`, `ghostty/.config/systemd/user` |
| `lib/systemd/user-preset/90-mars.preset` | the units on by default | `tools/90-mars.preset` |
| `share/mars/hypr/` | Mars's Hyprland settings and `hypridle.conf` | `hypr/.config/hypr` |
| `share/mars/theme/` | schemes, templates, catalogs | `theme` |
| `share/mars/{brand,browser,data,store,welcome}/`, `features.toml` | data | `mars/.local/share/mars` |
| `share/mars/cleanup.toml`, `feels.json`, `settings-index.json` | defaults read at run time | `mars/.config/mars`, `src/mars-shell/ui` |
| `share/mars/dbus/` | activation files put in front per account: FileManager1, and the ones whose names other packages also serve (notifications, keyring prompts) | `mars/.local/share/mars/dbus`, `mars/.local/share/dbus-1/services` |
| `share/dbus-1/services/` | the Calculator's and the portal backend's activation files | `mars/.local/share/dbus-1/services` |
| `share/applications/`, `share/xdg-desktop-portal/portals/` | desktop entries, `mars.portal` | `mars/.local/share` |
| `share/pipewire/`, `share/wireplumber/` | PipeWire and WirePlumber settings and scripts | `mars/.config`, `mars/.local/share/wireplumber` |
| `share/uwsm/env-hyprland.d/50-mars` | the session's environment: `MARS_PREFIX`, PATH, toolkit settings. uwsm sources `uwsm/env-DESKTOP.d/*` from every XDG data and config folder, `/usr/share` first and `~/.config` last, so the person's own env files win | `uwsm/.config/uwsm/env.in` |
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
dictation-off seeds. It never writes over a file that exists.

## make install

    make install [PREFIX=/usr] [DESTDIR=...] [SYSCONFDIR=...] [PROJECTS=...]

`install-desktop` copies the files above (those git keeps; every file outside git).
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
- Programs and plugins are links to the copies setup.sh installs in home (`~/.local/bin`,
  `~/.local/share/mars/{libexec,plugins}`, `~/.local/lib/mars/qml`), never to build trees: an
  install is the moment a build goes live. A real file a build installed into the prefix itself
  is kept as it is.
- Templates are rendered with the dev prefix, into the prefix and where the session reads them:
  user units (and the hypridle drop-in) in `~/.config/systemd/user`, the Calculator's D-Bus file
  in `~/.local/share/dbus-1/services`.
- `~/.config/environment.d/50-mars.conf` sets `MARS_PREFIX`, puts the prefix's shims, scripts
  and programs first on PATH, and the prefix's `share` first in `XDG_DATA_DIRS` (uwsm's env file,
  desktop entries). It takes effect at the next login.
- `share/mars/dev-checkout` holds the checkout's path, for tools that only make sense there.

It never replaces a file it didn't make, outside the prefix; links to nothing or into the
checkout (stow's) it does replace. Run again, it adds what is new and removes the links it made
whose source is gone. What it made is listed in `share/mars/dev-installed`, and
`dev-uninstall` removes exactly that.

Tested by `tests/install/run`.
