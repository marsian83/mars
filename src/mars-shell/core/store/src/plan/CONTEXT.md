# plan

`store.plan` and `store.news_read`: what an install, remove, Update all or repair would do,
worked out before the password prompt (STORE-BUILD.plan.md contract §4).

- Pacman does the planning, as the user, with `-p --print-format '%n %v %r %s'`
  (`-Sp --needed`, `-Sup --needed`, `-Rsp`) and `--noconfirm` so a provider or replace
  question takes its default instead of waiting on stdin. Printing takes no lock and needs no
  root. Lines starting `::` are pacman's notices on stdout, never packages. `%s` is the
  download pacman would still do (0 for a file already in its cache), so it is the plan's
  download; the installed delta comes from the sync DB's `%ISIZE%` minus the local size.
- When pacman can't satisfy a dependency, stderr only says so in general; which package needs
  what is in `::` lines on stdout. `broken_need.rs` reads them. The usual cause is an AUR package or a leftover that needs the old
  version of a library.
- Blocked Update all (`planner/blockers.rs`): when every blocker, and all that needs one
  (`pacman -Rp`, asked again until nothing more does), is in no repo and isn't Mars's own
  (`PartOfMars`), the plan takes them out. The rest is
  planned by pacman against `db_without.rs`, a folder of links to the local database without them,
  so it is a whole plan pacman has worked out, not the first one with lines dropped. The plan's
  `removes` is `[{name, version, blocks, goes, app}]` (`goes`: `blocks` is removed by the update,
  not updated; `app`: it has a launcher), `[]` otherwise. Any other blocked plan fails with who
  needs what, and with advice that fits: wait for a blocker a repo has, remove one none has, or
  choose Update all when that wasn't what was asked. Only Update all removes blockers.
- A plan with `removes` offers no AUR updates (a chosen build could be of the package going);
  `aur_waits` says that some are there, for the sheet.
- Planning never touches pacman's real sync DBs: `--dbpath $XDG_CACHE_HOME/mars/store` holds
  `sync/*.db` downloaded by mars-store and `local` → `/var/lib/pacman/local`. Each `.db` comes
  from its repo's own servers, the first of three that answers (`pacman-conf --repo REPO Server`: on an installed machine
  `[mars]` and Arch's pinned day each have their own, not the mirrorlist's) with curl's
  `--remote-time` + `--time-cond`, so an unchanged DB is a 304 and the copy keeps the
  mirror's Last-Modified. A download is moved in only once it reads as a list: a Wi-Fi sign-in
  page answers any http address with 200, and its date of now would keep every later request a
  304. One refresh serves every plan for 5 minutes, and a lock on `sync/`
  keeps `mars-store check` and an open Store from downloading into it at once. A remove reads only
  `local`, so it never downloads.
- For an install or Update all with the VAUR filter on, all selected AUR builds (including dependencies) need a
  fresh version and tree match before the Store can issue a plan id. The helper still gets
  the original pinned AUR commits. See ../aur/CONTEXT.md.
- Behind: an install whose `-Sp` list holds a package that is already installed, or that would
  break one, is a partial upgrade (the new app needs newer versions of installed packages). The plan becomes
  `-Sup --needed -- APP` and `system_first` counts the updates in it.
- `kind: packages` (Settings > Drivers, through core) names the packages itself (`install` or
  `remove`, never both) under its own `title`; its plan says `install` or `remove` like an
  app's, so the job and the sheet need nothing new. Its install is always behind the mirrors
  (`-Sup --needed -- NAMES`, helper `update NAMES`, `system_first` even with 0 updates): a
  driver package can depend on a bare `linux`, which `-Sp` never shows as an update.
- Replaces (`kind: packages` installs only): pacman's print mode skips the conflict check
  (`-p` sets `NOCONFLICTS`), so `-Sup` neither fails on a conflict nor lists what it would take
  out. The planner works that out itself (`planner/replaced.rs`, alpm's outer conflicts): an
  installed package outside the printed list is replaced when the sync `%CONFLICTS%` of a
  requested package or a new dependency (a printed row that is a target or not installed; the
  system-first upgrades run without `--ask`, so they never count) matches it, or its own local
  `%CONFLICTS%` matches one of those, by name or `%PROVIDES%`, with versions compared as pacman
  does (a versioned conflict matches a provide only through `=VERSION`; one parser for
  `NAME[OP VERSION]`, `mars_pacman::Relation`). They go in the plan's `replaces` (sorted names, `[]` when none; the caller
  names none itself), their installed size comes off `installed_delta`, and the sheet says
  "Replaces NAME". The way back from a driver is the same: drivers asks for an install of the
  stock package, which the driver's own `%CONFLICTS%` makes replace it. A plan with `replaces`
  runs as `store-helper replace` (job/CONTEXT.md); root works out again which of these it may
  take out, and its hook, not this list, is what pacman is held to. A plan with `replaces` and
  AUR builds or `ends_holds` is refused (`cant_replace`): `install-built` and `update --anyway`
  answer no conflict.
- `kind: install_anyway` (Install Anyway on a skipped app) plans like a packages install: always
  behind (`-Sup --needed -- PKG HELD...`), its plan's `kind` is `install`, and only it says
  `ends_holds: true`, which the job turns into `update --anyway`. HELD are the held packages
  `-Sp` finds PKG needs when run with the holds lifted (`pacman_print::printed_past_holds`,
  store/CONTEXT.md "Held packages"); they become targets, so the helper names them.
- Restart: `crate::restart_rule` over every package of an install or update plan, never a
  remove.
- Arch news: shown for Update all, repair and a behind install. An item counts when it is
  newer than the last full upgrade pacman's log says completed (none found: every item in the
  feed) and names an installed package: a word of its title, a whole `<code>` element, or an
  archlinux.org/packages link in its text. Title words can match short package names by chance
  (`code`, `linux`); that only adds a note unless the item also asks for manual intervention.
  "Manual intervention" anywhere in the item makes it `manual`; manual and not in
  `$XDG_STATE_HOME/mars/store/news-read` (one link per line, written by `store.news_read`)
  is `blocking`. The feed is kept 10 minutes; an unreachable feed is `news_checked: false` and
  never blocks.
- A plan's `id` is kept with the plan (the last 8, `KeptPlans` in serve) so `store.run {plan}`
  names a plan by id.
- AUR install: the target's dependencies come from `.SRCINFO` at the pinned commit (the same
  clone `store.script` shows and the helper builds), never from the RPC. `pacman -T` drops
  what is already satisfied; the rest is repo (by name or a repo package's `%PROVIDES%`) or
  another AUR package, resolved the same way (deps first in `aur`, at most 12). Repo rows are
  printed twice (runtime deps alone, then with build tools): a row only the second run has is
  `build_tool`, so tools pulled in by tools count too. AUR rows carry `source: aur`, no sizes.
- Update all offers the AUR's updates and builds none by itself: `aur_updates` (named by the app,
  `selected` only for a routine change) with `aur` empty. The updates are `installed/aur_watch.rs`'s
  last look, the one Installed lists, so the page and the sheet can't differ. serve puts them into
  the plan (`planner/aur_offer.rs`): the plan thread never waits for the AUR, or one slow answer
  would hold up every other plan. A look still running gives `aur_checking`, and `store.check_aur`
  answers when it ends.
- The offer is kept beside its plan (`KeptPlans`), so what `store.choose_aur` builds is the commit
  whose changes were shown, even after a newer look. Every choice is a new plan with a new id: a
  plan that was shown never changes under its id. A choice that leaves out an update another one
  needs is refused, never widened: nobody gets something built that they didn't choose. Choices
  come one for each click, so a choice with a newer one behind it is dropped (`Superseded`). Repo
  needs are told from the system's updates by printing twice, as for an AUR install.
- Diffs are strangers' text of any size, and core drops a backend that sends a line over 16 MiB:
  `aur_offer/sent_files.rs` bounds a line, a file, an update and the plan, and says what is missing.
- `local` in the private folder follows `MARS_STORE_PACMAN_DB`, so a test's plans read its packages.
- An app may come with packages (`[[with]]` in any of `mars/.local/share/mars/store/curated/*.toml`,
  read at each plan): an install of a repo app also installs its repo companions as targets,
  and when it has an AUR companion that isn't installed yet (Steam's GE-Proton) it plans as that
  companion's AUR install with the app and its repo companions as repo targets, so one
  `install-built` call installs all of them as explicit. A companion counts as there when a
  package of its name or of a name it provides is installed (`proton-ge-custom` built from
  source); when its AUR side can't be planned (offline, gone) the app plans alone. Companions of an AUR app are ignored;
  a remove never takes them.
- A package may need its service started (`[[service]]` with `package`, `start` units and `join`
  groups, in the same curated files, read at each plan). The plan's `services` is `{start, join}`:
  the de-duplicated union over the rows of reason `target`, empty lists when none; a remove
  plans none. The sheet says "Starts a background service" for it, and the job passes both to
  the helper (job/CONTEXT.md).
- `pacnew` is always 0 until a later slice counts the `.pacnew` files a plan would leave.
