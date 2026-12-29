# apps: other programs' look, and the list of installed apps

Interface: INTERFACE.md 3.1d. The look's options are described in `../CONTEXT.md`.

## The list (installed/, topic `apps.installed`)

Settings > Apps follows it. It is only that list: what an app opens, starting at login, the dock
and Always solid each keep their own topic (`handlers.defaults`, `startup.entries`, `dock`,
`windows`), and the page puts them together by desktop id.

- `watch.rs` runs only while the topic is followed: the launcher folders
  (`util/desktop/launcher_folders.rs`, which Default apps uses too) and pacman's `db.lck`. While
  the lock is there, launchers and package records disagree, so nothing is read until it goes.
  The first read doesn't wait for it.
- `packages.rs` finds each launcher's package from the `files` lists pacman keeps, on four threads
  at most, and reads `desc` only for packages with a launcher or with no files at all. Nothing is
  kept between reads.
- An entry the user's folder puts in place of a package's keeps that package: removing the
  package is still how the app goes. A Flatpak's launcher never does, also when a package has
  one of the same name.

### Came with other apps

`rows.rs`, in this order; there is no list of names:

1. `NoDisplay`: `hidden`.
2. No package, one of Mars's own apps (`com.marslinux.`), or one of its optional apps: `asked`.
3. On a checkout, a package Mars needs: `with_others`. `setup.sh` installs its list with pacman's
   "on purpose" reason, so the reason says nothing about the person there. On an installed machine
   Mars's needs are dependencies of the `mars` package, and one somebody installed on purpose was
   asked for.
4. Installed on purpose, or needed by a bundle (a package without files, such as a whole desktop's
   apps) that was: `asked`.
5. Everything else: `with_others`.

## Websites as apps (web_app.rs)

Zen makes them (`share/mars/browser/features/web-apps.sys.mjs`): a launcher `zen.webapp-UUID.desktop`
in the user's folder that starts Zen with `-taskbar-tab UUID`. Removing one here takes the launcher
only. Zen keeps its own list and the icon, in its profile, which no other program may write while it
runs; it lets go of an app whose launcher is gone the next time it starts, or when a site is made an app.
