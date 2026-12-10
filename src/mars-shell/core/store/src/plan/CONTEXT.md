# plan

`store.plan` and `store.news_read`: what an install, remove, Update all or repair would do,
worked out before the password prompt (STORE-BUILD.plan.md contract §4).

- Pacman does the planning, as the user, with `-p --print-format '%n %v %r %s'`
  (`-Sp --needed`, `-Sup --needed`, `-Rsp`) and `--noconfirm` so a provider or replace
  question takes its default instead of waiting on stdin. Printing takes no lock and needs no
  root. Lines starting `::` are pacman's notices on stdout, never packages. `%s` is the
  download pacman would still do (0 for a file already in its cache), so it is the plan's
  download; the installed delta comes from the sync DB's `%ISIZE%` minus the local size.
- Planning never touches pacman's real sync DBs: `--dbpath $XDG_CACHE_HOME/mars/store` holds
  `sync/*.db` downloaded by mars-store and `local` → `/var/lib/pacman/local`. Each `.db` comes
  from the first `Server` of `/etc/pacman.d/mirrorlist` (every repo in pacman.conf, so a repo
  with its own `Server` line would be fetched from the wrong place) with curl's
  `--remote-time` + `--time-cond`, so an unchanged DB is a 304 and the copy keeps the
  mirror's Last-Modified. One refresh serves every plan for 5 minutes. A remove reads only
  `local`, so it never downloads.
- Behind: an install whose `-Sp` list holds a package that is already installed is a partial
  upgrade (the new app needs newer versions of installed packages). The plan becomes
  `-Sup --needed -- APP` and `system_first` counts the updates in it.
- `kind: packages` (Settings > Drivers, through core) names the packages itself (`install` or
  `remove`, never both) under its own `title`; its plan says `install` or `remove` like an
  app's, so the job and the sheet need nothing new. Its install is always behind the mirrors
  (`-Sup --needed -- NAMES`, helper `update NAMES`, `system_first` even with 0 updates): a
  driver package can depend on a bare `linux`, which `-Sp` never shows as an update.
- `kind: install_anyway` (Install Anyway on a skipped app) plans like a packages install: always
  behind (`-Sup --needed -- PKG HELD...`), its plan's `kind` is `install`, and only it says
  `ends_holds: true`, which the job turns into `update --anyway`. HELD are the held packages
  `-Sp` finds PKG needs when run with the holds lifted (`pacman_print::printed_past_holds`,
  store/CONTEXT.md "Held packages"); they become targets, so the helper names them.
- Restart: `crate::restart_rule` over every package of an install or update plan, never a
  remove.
- Arch news: shown for Update all, repair and a behind install. An item counts when it is
  newer than pacman.log's last "starting full system upgrade" (none found: every item in the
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
- An app may come with packages (`[[with]]` in `mars/.local/share/mars/store/curated.toml`,
  read at each plan): an install of a repo app also installs its repo companions as targets,
  and when it has an AUR companion that isn't installed yet (Steam's GE-Proton) it plans as that
  companion's AUR install with the app and its repo companions as repo targets, so one
  `install-built` call installs all of them as explicit. A companion counts as there when a
  package of its name or of a name it provides is installed (`proton-ge-custom` built from
  source); when its AUR side can't be planned (offline, gone) the app plans alone. Companions of an AUR app are ignored;
  a remove never takes them.
- `pacnew` is always 0 until a later slice counts the `.pacnew` files a plan would leave.
