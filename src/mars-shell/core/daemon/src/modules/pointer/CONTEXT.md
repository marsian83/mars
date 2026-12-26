# pointer (INTERFACE 3.1x)

Settings > Pointer's core half. `building/` (its own CONTEXT.md) turns one look into an
icon-theme folder; everything else here finds, downloads, applies and cleans up.

## Catalog

- One file per theme in the repo's `theme/pointers/` (found as theme/schemes are), read at the
  `commit` it pins: every repo path in it (`svgs`, `ready_path` without `ready`, `[cards]`)
  names a file at that commit, and nothing calls the GitHub API at run time (60 requests an
  hour per address). Release assets (`ready`) are pinned by their tag in the URL.
- A colour with `fill`/`outline` has drawings holding the stand-in colours (#00FF00 fill,
  #0000FF outline, Bibata's spinner ring #FF0000); `ring` is that colour's ring, else its
  outline. Custom colours recolour the theme's first such colour, ring = outline. A theme with
  none has no Custom dot and `pointer.try` refuses custom colours for it.
- `theme/pointers/<id>/` (`svg/` + `shapes.toml`) is a vendored copy so the default works
  offline. Its `svg/` mirrors the first recolouring colour's `svgs` folder (dereferenced, no
  links), so every colour of that theme that recolours, and Custom, builds from it with
  `ReadyMade::Shapes`, and card paths inside that folder are read from it. Other colours
  download.

## Downloads and the cache (`$XDG_CACHE_HOME/mars/pointers/`)

- `archives/<sha1 of url>.*`: release assets and repo tarballs
  (`codeload.github.com/OWNER/REPO/tar.gz/COMMIT`), one file each. `cards/`: card SVGs from
  raw.githubusercontent.com, recoloured cards, and PNG cards. `work/NAME.<hex>/` (one build)
  and `work/pictures-<hex>/` (one set of PNG cards): archives unpacked, removed when done and
  at start, except a build's that is still running (below).
- Every cache entry is one file, touched (mtime) on each use, so mars-cleanup's job `pointers`
  (7 days unused) can never leave half an entry behind: it deletes per file. Unpacked trees are
  never kept for that reason; unpacking again costs well under the build. bsdtar extracts with
  `-m` (dated now, not the archive's dates), so cleanup's 7 days and grace hour never reach a
  tree in use. `work/` stays inside the job's folder on purpose: cleanup then also removes
  what start-up had to leave (a tree of a build that outlived a module restart).
- One download per file at a time, four at once: the module's loop owns them (`Fetching`) and
  every asker for the same file waits on the same one. A download outlives a superseded try,
  so trying the theme again finds it in the cache. Several colours of one theme share an
  archive (Phinger's variants) and its single download.
- bsdtar extracts only the folders needed: from a repo tarball the top folder of each needed
  path (all of `svg/`, not just `svg/modern/`: repos link between those folders), under the
  tarball's one top folder (`REPO-COMMIT`, read from the first entry, since bsdtar's `*`
  crosses `/`); from a release, `ready_path` (its patterns also match `./`-prefixed entries).
- raw.githubusercontent.com serves a git symlink as its target path in text, status 200. A
  card whose text is one short line without `<` is such a link and is followed (relative to
  its folder, at most four in a row, never above the repo root).
- Themes without drawings (`svgs` and `[cards]` absent: Catppuccin, Nordzy) show PNG cards
  drawn from the colour's ready-made `left_ptr`/`default`, `hand2`/`pointer`, `xterm`/`text`
  (the largest image, first frame), which needs that colour's archive.

## Installed themes in Settings

- Xcursor themes in `$XDG_DATA_HOME/icons`, `~/.icons` and each `$XDG_DATA_DIRS/icons`
  use the first usable folder of each name, in that order. The folder identifies the theme
  across upgrades. The display name comes from `[Icon Theme]` in `index.theme` when present.
  A real Xcursor arrow distinguishes pointer themes from ordinary icon themes. The
  `default` indirection and Mars's generated folders must not come back as choices.
- A directory may be created after login or filled one file at a time. Watches cover the
  nearest existing ancestor, the icon folder, each theme's index and its cursors. The
  blocking scan only reads metadata, the index and an arrow signature. Cards decode on
  demand using the theme revision, falling back to the arrow for a missing hand or text
  shape. Building from these files uses the same two formats as downloaded themes.
- Install from file accepts a ZIP or tar archive containing one `cursors/` directory.
  A dedicated short-lived helper reads the archive through libarchive. It writes only a
  new index, validated Xcursor files and aliases within the same directory. It ignores
  other content, including install scripts and the separate `cursors_scalable` tree.
  The archive limit is 96 MiB and the expanded limit is 128 MiB across 2048 entries.
  The child has 10 seconds of CPU, 20 seconds of wall time and a 384 MiB data limit.
- Sources live in `$XDG_DATA_HOME/mars/pointers/imported-<16 hex>`, separate from
  generated files. A hidden work folder is renamed into place with a `.trial` marker.
  The saved choice takes precedence over that marker after a restart. Save removes the
  marker. An unclaimed trial is discarded once neither the active choice nor a pending
  switch needs it. A live core clears interrupted imports at startup. The archive and
  external themes stay owned by the user. Re-read the saved and tried choices under the
  trial folder lock before discarding a source. Save may have happened while a different
  pointer was being built.
- Leaving the page while an import is pending also requests a revert. On revert or
  window close the theme module waits for the internal `pointer.cancel` before ending the
  trial, so a slow import cannot start a new trial after the page is gone.

## Generated themes (`~/.local/share/icons/mars-pointer-<8 hex>/`)

- The name is a hash of theme, commit, colour (or the custom colours) and `BUILDER_REVISION`,
  so a catalog update is a new folder, and so is a builder change that makes other files from
  the same inputs (bump it then). The size is not in it: the hyprcursor part (SVG drawings, the bitmaps at
  every size the theme ships) serves any size, and only the Xcursor pictures are drawn at one
  (the size and double). A size change is applied at once with the folder as it is; the Xcursor
  pictures are then redrawn in the background (`redrawing.rs`: a whole rebuild at the new size,
  swapped in over the folder, one per name, a newer size superseding an older one), and only
  XWayland and older GTK apps wait for it. Building is skipped when the folder's Xcursor
  pictures are already at the size (`drawn_size`); the hidden `.NAME.<hex>.building/` beside it
  is `building`'s, swapped in whole.
- `pointer.preview` moves only Hyprland's size (`setcursor` on the applied folder) while the
  slider is dragged: no trial write (each would wake every module watching the trial), no
  gsettings, no redraw. Until the next apply the applied pointer counts as not shown, so a
  reconcile puts the chosen size back.
- A superseded build is not aborted but told so through a flag it checks before the blocking
  build starts; once building, it finishes and its folder is kept or swept. Trying that look
  again joins it; a redraw that finishes after a newer one has claimed the name can't land
  over it, since the newer one waits on the claim and then finds the wrong size.
- A blocking build can't be stopped, so it outlives a module restart (the supervisor drops the
  runner, its tasks and their state). The names being built are therefore one process-wide set
  (`build_claim.rs`, a static watch channel: the one place this module keeps state outside the
  runner): an install claims its name before anything else and holds the claim until its build
  ends; a second install of that name waits, then finds the folder and is done. Start-up
  leaves the claimed names' workbenches and `work/` trees alone.
- After every switch, and when the saved or tried choice changes, every `mars-pointer-<8 hex>`
  folder is removed except the saved, the in-effect, the applied (what Hyprland shows), the
  session's login `XCURSOR_THEME` (apps started at login still load it) and those being built.
  At start the hidden unfinished ones go too. Nothing is swept while settings.toml or the trial
  can't be read or names a theme the catalog lacks (a `git pull` mid-way, a broken file): the
  sweep would take the user's own pointer. Only a live-profile core that may act sweeps,
  `work/` included: a dev core shares the real cache and icons folders but not the live core's
  claims.

## Applying

- `setcursor` on Hyprland's socket (it answers `ok`) comes first; once it agrees, that pointer
  is the applied one. Then, each tried whatever the others do: gsettings `cursor-theme` and
  `cursor-size` (GTK on Wayland reads them through the settings portal's gtk backend, live),
  `~/.local/share/icons/default/index.theme` with `Inherits=NAME` (X11 apps and anything that
  asks for the `default` theme; it replaces nwg-look's file, which inherited nothing), and
  `$XDG_STATE_HOME/mars/pointer`; failures are reported together. At start the state file is
  what counts as applied.
- When `icons/default` is a symlink (some setups link it to a real theme), the link is removed,
  never its target, and a real folder is written: writing through it would overwrite that
  theme's `index.theme`.
- envs.lua reads the state file at each config load and sets `XCURSOR_*`/`HYPRCURSOR_*` for
  the session (without a valid line: Xcursor Adwaita at 32, the default size, no hyprcursor theme); GTK's settings.ini names no cursor, so gsettings and the `default` theme decide.
  Programs started before a switch keep the environment they had: X11 apps keep the old pointer
  until restarted (accepted, no note in the page).
- The choice in effect (trial file, else settings.toml) is applied at start (the default
  builds from the vendored folder, so setup.sh's core restart moves every machine off Adwaita)
  and whenever the trial file appears, changes or goes; nothing happens when the wanted folder
  is installed and is the applied one. When the files can't be read or the chosen theme isn't
  in the catalog, the applied pointer stays; the default stands in only when nothing was ever
  applied.
- `pointer.try` writes the trial only once its folder is installed, then applies, so a failed
  download changes nothing. It notes whether a trial was open when asked: if so and the trial
  has ended by then (`settings.revert`, checked under the settings folder's lock), it writes
  nothing, applies nothing and answers `{}`. A trial event while a try builds supersedes it
  only when the in-effect pointer choice moved away from the one the try started over; other
  modules' trial writes leave it running.
- Only a core that may act installs, applies or sweeps; a dev core publishes the state and
  answers `pointer.pictures` from its scratch cache.

## Shake

The "Shake pointer to find it" switch lives in the windows module (`windows.set {shake}`), not
here: it is a Hyprland plugin's switch like press and throw, and its one place stays the
`shake-off` state file.
