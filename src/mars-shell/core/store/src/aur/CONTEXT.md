# aur

The AUR's live data: app pages, variants, clones, what waits and what changed.

- The catalog's AUR facts are a day old and were linked by the builder, so an app page asks the
  AUR RPC (v5) when it opens: `search by=provides` on the stripped name, then one `info` for
  those names plus the app's package (search answers carry no `Provides`). Answers are kept in
  memory 10 minutes (failures 30 s, 64 packages at most); offline gives `live: failed` and the
  page keeps catalog data. The thread starts with the first app page.
- Re-check (contract Q12b): an AUR-linked app is installable only if the live `URL` normalizes
  (storecat's `normalized_homepage`, never a generic forge host) to the catalog homepage and
  `package_matches_app` holds, or a `[[link]]` or `[[app]]` in any of Mars's
  curated files (`$MARS_PREFIX/share/mars/store/curated/*.toml`) names the pair; a file that
  doesn't parse is skipped with a warning, the rest still count. Otherwise the page has `button: null`, no variants, and search
  lists the package under Other packages.
- Variants use storecat's `is_variant` (shared with the builder) plus the catalog's variant
  fixes; a `Joins` fix may name a repo package (an older major such as `fltk1.3`, labelled with
  the app's name and storecat's `version_suffix`: "FLUID 1.3"). Install picks repo > `-bin` > source build, never `-git`; an installed variant is shown
  instead of the pick.
- Clones: `$XDG_CACHE_HOME/mars/store/aur/<pkgbase>`, `git clone --no-checkout --depth 5000` as the user with
  hooks off and https only, nothing in it is ever run. A clone younger than 10 minutes is
  reused, so the plan, `store.script` and the helper's `COMMIT` agree. `.<pkgbase>.lock` beside it
  is held (flock) shared while a `Pinned` lives and alone while it is cloned again: the plan and AUR
  threads and `mars-store update-aur` share it. Never hold one `Pinned` while fetching another base.
  Clones older than what the RPC says are cloned again before any update is planned, and only while
  they are still at that old commit: a plan read by then would name a commit that is gone.
- What waits (`aur/updates.rs`): the RPC says which foreign packages have a newer version, then
  each base is fetched, planned and compared, four at a time; one that fails is `unread`.
- An update's build also builds the AUR packages it needs (`also_builds`): another update that
  waits, or a package that isn't installed yet, whose scripts are all new. Its mark is the worst of
  all of them (`ScriptChange` is declared from harmless to worst) and their files are shown with it.
  `choice` leaves an update out with any other it builds: that one would be built all the same.
- The comparison decides whether an update is selected for people, against someone who took over
  the AUR repo and can push any commit but not take one back:
  - The start is the commit the root helper recorded when it installed the package
    (`/var/lib/mars-store/built`, store-helper's BUILT), for as long as version and build date are
    the installed package's. A version alone is only the repo's own word: whoever registers a free
    name can push a first commit under the version a local package has, and a bump after it.
  - Without a record (built with yay) the version counts only when the AUR had the package before
    that build (`FirstSubmitted` before `BUILDDATE`), as the history up to then can't be made up
    later. Then every commit whose `.SRCINFO` or `PKGBUILD` gives the installed version is compared,
    and the worst answer counts. Picking one (the oldest) would let a merged-in history or a later commit
    under the same version stand in for what was installed.
  - Without a record, a clone cut short (more than 5000 commits) is `Unknown`: junk commits could
    push the installed one out of sight. So are `-git` packages and a `pkgver()`, whose installed
    version is no commit's. Always `Unknown`: a recorded commit the clone lacks, and a package
    signed by a repository or built from another base.
  - `install=` can name its file through a variable, or a link: where the file can't be told, any
    other changed file counts as the install script. `$pkgname.install` can be told, as every
    `*.install` file counts as one.
  - Version and checksum lines keep their place in the script and only their value is ignored, so
    one inside a heredoc or a function hides nothing. A version that starts to look like a commit
    is a change: GitHub serves a fork's commit under the original project's address.
  - `.SRCINFO` must give the `PKGBUILD`'s version, or an old release passes as a new one.
    `.gitattributes` can change files on checkout, so with one nothing is routine.
  - Trees and files are read from git's objects, never from the work tree (a link could point
    anywhere), and shown text has control, bidi and invisible characters written out.
  - Not seen: new sources behind the same address with new checksums, which every update has.

- The plan reads `.SRCINFO` and the script sheet reads ordinary files directly from Git
  objects at the pinned commit. A dirty checkout or Git replacement ref in an older cache
  must never change what the user reviews.
- Build minutes (contract §4, PROPOSED): `$XDG_STATE_HOME/mars/store/aur-build-times`
  (`PACKAGE SECONDS` per line, last line wins) replaces the rule once the jobs slice writes it.
  `aur-installed` (one name per line, also the jobs slice's) keeps a package out of `first_aur`
  after its first install.
- Update checks skip IgnorePkg and IgnoreGroup matches before sending names to the AUR and
  when displaying cached offers.
  An undo hold can also put a name in IgnorePkg. Those packages still need a version check
  so a newer version can end the hold.

## VAUR filter

- The local catalog ranks a bounded set of candidates. A filtered search sends **package
  names** from those results to the AUR and VAUR v5 info endpoints after a 300 ms pause.
  A new query cancels the lookup. An AUR result needs the same name, package base and
  version in both replies and a nonempty reviewer in VAUR's `ReviewedBy`. This is a version
  match only. Repo results don't depend on either service.
- Install planning checks the versions again, this time against the actual AUR builds,
  including dependencies and split packages. VAUR can give the same files a different
  commit id when it republishes them. Compare the **root Git tree** of the pinned AUR
  commit with the root tree advertised by VAUR for each package base. This covers patches,
  install scripts, modes and file names as well as the PKGBUILD.
- VAUR serves static Git data at `https://vaur.butterfly.so/BASE.git`. The Store reads
  `refs/heads/master` from `info/refs` and the corresponding loose commit object over
  HTTPS. It checks the object's size, type and Git id before reading its tree. Missing
  or ambiguous refs, a packed-only object or a timeout prevent a filtered plan. The
  whole VAUR check has a 30 second budget. No code from VAUR runs.
- This trusts the review service's account of its own work. The check covers the files
  committed to the AUR, leaving the contents of downloads and build outputs outside it.
  The original AUR commit stays pinned through the usual review and install flow.
