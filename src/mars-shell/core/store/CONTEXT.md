# mars-store

`mars-store serve` answers mars-core's `store` module over the child wire (contract:
`INTERFACE.md` §3.1w).

## Catalog data and live data

- The catalog (`~/.cache/mars/store/catalog-v1.mcat`) is built daily by a CI job from AppStream,
  the Arch package lists and the AUR. It says what an app *is*: names, text, pictures,
  categories, popularity. It is never the source for what is installed or which version is
  current: it lags the mirrors by up to a day.
- Live data (`Live`) is read from this machine: pacman's local and sync databases, the
  part-of-mars list and the running kernel's package. Every row's `state`, `version` and `to`,
  the app page's `installed`, `removable` and `part_of_mars`, the Installed page and the repo
  half of search's "Other packages" come from it.
- Pages publish only once both are there, so a button never shows Install and then flips to
  Open a moment later.
- The catalog is refreshed (downloaded when stale) only after core's `catalog` call, which core
  sends while the Store window runs. A backend core keeps for Settings > Drivers alone (no
  window) plans and runs jobs from live data and never downloads the catalog.

## Watching pacman

- The live data is read again when `/var/lib/pacman/db.lck` is deleted, not on changes inside
  `local/`. pacman holds that lock for the whole transaction (and for `-Sy`), and removes it
  only after the local and sync databases are fully written. Watching `local/` would fire once
  per package folder, mid-transaction, while the database is half written.
- `MARS_STORE_PACMAN_DB` replaces `/var/lib/pacman` (pacman's `--dbpath`); the tests point it
  at an empty folder so a test's rows don't depend on what the machine has installed.

## Held packages

- After an undo, mars-undo lists the packages the undone update brought in
  `/var/lib/mars-boot/held` (`NAME<TAB>VERSION`, readable by everyone; `MARS_STORE_HELD` replaces
  it in tests). A package whose newest repo version is at or below its held version is not an
  update: `updates()` and `state()` leave it out, so the counts, the badge and Update all never
  include it. Installed shows it as skipped (the word people read; the code's is held): a held
  app is a row after the app updates carrying `held {undone, offered, installed}`, a held system
  package a line after the system updates (`held: true`), `held {apps, system}` counts both, and
  the summary names them after the updates ("· Firefox 146.0 is skipped", or "Firefox 146.0 is
  skipped. Everything else is up to date." with none). Every version about a hold is shown
  without epoch or pkgrel (`pacman::shown_version`), as people read it. Only packages a repo still offers are shown: the summary must agree
  with what Update all leaves out. The rule is the same `vercmp` one mars-undo applies, so
  the Store agrees with what pacman skips (IgnorePkg in `/etc/pacman.d/mars-undo-held.conf`)
  even before mars-undo has dropped an ended hold. Planning needs nothing of its own: pacman's
  `-Sup` skips the ignored names.
- Install Anyway (`store.plan {kind: install_anyway}`) installs the offered version, which may
  be below the undone one, so the row's menu and the question name `offered`. pacman resolves
  dependencies with ignored packages left out, without asking, so a held app that needs another
  held package (firefox needing a held icu) can't be planned as `-Sup -- firefox`: the planner
  first resolves `-Sp --needed -- PKG` with the holds lifted (a copy of `/etc/pacman.conf`
  without the `Include` of the held file, in the plan cache), names every held package in that
  list as a target too, then plans `-Sup --needed -- PKG HELD...` with the holds in place.
  pacman takes a named package even while IgnorePkg lists it (its question's default is yes, and
  `--noconfirm` takes it), so the plan shows what the job will do. The plan carries
  `ends_holds: true` and `held {version, also}` for the question; its job runs `store-helper
  update --anyway PKG HELD...`, which has mars-undo's `held-drop` end those holds once the
  upgrade has succeeded (job/CONTEXT.md).

## Part of Mars

- `$XDG_STATE_HOME/mars/store/part-of-mars` is written by `setup.sh` from `packages.txt`
  (`NAME` or `NAME optional` per line), so mars-store needs no path to the dotfiles repo.
- `/var/lib/mars-store/removed` is written by the root helper when the Store removes an
  optional Mars app; `setup.sh` and `apply.sh` skip those. A removed app is no longer shown as
  part of Mars.
- Removable = installed and (not listed, or listed `optional`).
- Restart needed (`restart_rule.rs`) is the contract's proposed list; the running kernel's
  package is read from `/usr/lib/modules/$(uname -r)/pkgbase`.

## AUR live data (`aur/`)

- The catalog's AUR facts are a day old and were linked by the builder, so an app page asks the
  AUR RPC (v5) when it opens: `search by=provides` on the stripped name, then one `info` for
  those names plus the app's package (search answers carry no `Provides`). Answers are kept in
  memory 10 minutes (failures 30 s, 64 packages at most); offline gives `live: failed` and the
  page keeps catalog data. The thread starts with the first app page.
- Re-check (contract Q12b): an AUR-linked app is installable only if the live `URL` normalizes
  (storecat's `normalized_homepage`, never a generic forge host) to the catalog homepage and
  `package_matches_app` holds, or this machine's `~/.local/share/mars/store/curated.toml`
  `[[link]]` names the pair. Otherwise the page has `button: null`, no variants, and search
  lists the package under Other packages.
- Variants use storecat's `is_variant` (shared with the builder) plus the catalog's variant
  fixes; a `Joins` fix may name a repo package (an older major such as `fltk1.3`, labelled with
  the app's name and storecat's `version_suffix`: "FLUID 1.3"). Install picks repo > `-bin` > source build, never `-git`; an installed variant is shown
  instead of the pick.
- Clones: `$XDG_CACHE_HOME/mars/store/aur/<pkgbase>`, `git clone --depth 1` as the user with
  hooks off and https only, nothing in it is ever run. A clone younger than 10 minutes is
  reused, so the plan, `store.script` and the helper's `COMMIT` agree.
- Build minutes (contract §4, PROPOSED): `$XDG_STATE_HOME/mars/store/aur-build-times`
  (`PACKAGE SECONDS` per line, last line wins) replaces the rule once the jobs slice writes it.
  `aur-installed` (one name per line, also the jobs slice's) keeps a package out of `first_aur`
  after its first install.
