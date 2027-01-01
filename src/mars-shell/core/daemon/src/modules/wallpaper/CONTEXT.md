# wallpaper

## GitHub

- What a collection is, how its pictures are listed and addressed (the trees API, LFS pointers),
  the made-ahead thumbnail names and the 40 MB picture cap are `mars-wallpaper-collections`
  (`core/collections`, its CONTEXT.md), shared with the job that makes the thumbnails. This
  module keeps what only core needs: the cache, the replies' JSON, `name` and `origin`.
- Without a token GitHub allows 60 requests an hour per address, shared with everything else on
  the machine, and answers 403 (or 429) past it; so each repo's picture rows (path, URL, bytes,
  blob sha) are kept in `$XDG_CACHE_HOME/mars/wallpapers/repos/OWNER__REPO.json` for an hour and
  read from there, loaded only for the reply. An hour, not longer, so a picture added upstream
  shows the same day; not shorter or a conditional request, since GitHub counts an unsigned
  request it answers 304 against the 60 like any other, so asking on every visit would cost a
  request per repo each time. One trees request lists a whole repo, so the
  file is per repo and a folder collection is filtered out of it when answering: a scheme
  listing `dharmx/walls/outrun` and `dharmx/walls/monochrome` costs one request, not two. An
  owner name can't hold `_`, so `OWNER__REPO` names exactly one repo. `RepoListings`, owned by
  the module's loop and shared with its answer, set and thumbnail tasks, lets one fetch of a
  repo run at a time; the others wait for it and read what it kept. A listing older than that still
  answers when GitHub refuses, fails (5xx) or can't be reached, not when it answers 404: the
  repo is gone. After such an answer GitHub isn't asked about that repo for five minutes and the
  kept listing answers at once: its file's time is left alone (it is no fresher), so without
  this every ask, and every one waiting behind it, would try GitHub again and wait out curl's
  time limit on a network that connects but doesn't answer.
  The hour is for browsing (`wallpaper.catalog`). A scheme pick's first picture takes a listing
  up to 7 days old: a pick must not hold the theme's apply for a request once an hour, and it
  needs a picture that is still there, not the newest list. A trees answer GitHub cut short (`truncated`, a huge repo) is used as it is and
  logged once per fetch. Before this, listings were kept per collection as
  `wallpapers/*.json`; the module removes those once as it starts.
  Only when GitHub refuses does `mars_fetch::github::get` ask again
  as the person's GitHub account (5000 an hour): it takes a token from `GH_TOKEN`/`GITHUB_TOKEN`
  or `gh auth token`, sends it to `api.github.com` alone, and hands it to curl on stdin, so it
  never shows in a process list. Asking signed in from the start would
  touch a keyring that may be locked for a listing that works without it. git's own credentials
  aren't read: a credential helper can open a password prompt, and an SSH remote has no token.
- A picture belongs to a collection when its origin (`OWNER/REPO/path`) lies inside the
  collection's path; it is made for every scheme with such a collection. Core alone says so: the
  catalog and the favourites carry `origin` and `made_for`, and Settings only looks them up.
  Each scheme's collections come from the theme module's `theme.schemes` topic (its
  `wallpapers`), not the scheme files: the module keeps one `SchemeCollections`, replaced when
  it follows that topic changing (the `select!` polls it first, so a `wallpaper.for_scheme`
  sent right after a new scheme sees it). The theme's apply reads the topic once per run.
  Pictures themselves come from `raw.githubusercontent.com`, which has no such limit.
- `origin` is the picture URL read back (`repo_file_of_url`) with its path percent-decoded here.
  An LFS picture's real size isn't in the tree, so its `bytes` is null.
- `wallpaper.catalog` doesn't act: a dev core lists too (its cache is its scratch dir's).

## Recolour or not

One rule (`Fit::recoloured`) for every picture placed, picked by hand or by a scheme pick: one
made for the scheme in effect keeps its own colours, unless the wallpaper follows and an accent
other than the scheme's own is chosen (the picture would clash with it); any other picture,
"Yours" included, is recoloured. Callers don't send `recolour`. The `wallpaper` topic's
`recolours` is the rule's answer for each kind, so Settings' tiles show what a pick would give.
A scheme pick keeps the chosen accent, so with one chosen it recolours the scheme's own picture
too. The picture a scheme ships counts as made for it. Only while recoloured is it in
`[wallpaper]`, with `original` in the shipped folder; each apply works it out again from the
scheme, and takes it out once it isn't recoloured (`following::shipped_followed`). A scheme that ships none keeps the
picture shown: clearing the keys would delete the file on screen.
The rule is asked again on every apply, never stored: once a picture made for the scheme stops
being recoloured (the accent is cleared, or follow turned off) its original is shown, and
choosing an accent later recolours it. An apply saves its picture only while `original` is
the same and the rule still gives the answer it began with, so follow turned off during a
recolour ends with the original. When it can't be asked (no `origin`, set before core kept
one; no theme folder; a scheme `theme.schemes` doesn't list) the picture stays as it is.
The topic's `recolour` is what is shown (`made_for` is kept exactly while the file is a
recolour), not the rule: with follow off, a picture placed as made for one scheme stays its
original after a switch to another scheme, though the rule now says "recolour".
`strength` belongs to the picture it was placed with: a set that sends none (a gallery tile, a
scheme pick, a favourite) is placed at the default, never at the strength the picture before
it had, which was chosen for that picture alone (0 in the Yours editor means "as it is").
`wallpaper.strength` changes it for the picture in effect. The topic's `default_strength` is
that default, so Settings draws a tile and starts the Yours slider at what a pick gives and
keeps no number of its own for it.
Every write of `[wallpaper]` also drops `recolour`, a key callers used to send and core
stored, so a stale one goes the next time the table is written.
Settings gets the shipped picture back through `wallpaper.set|try {shipped: true}`, which
writes what a scheme pick of a shipping scheme writes (`Change::shipped_placed`), never a copy
in the wallpaper folder: a copy would be "a picture picked", lose the follow rules above and
outlive an update of the shipped file. The topic's `shipped` names it for the scheme in effect,
so the Default tile shows from disk while the catalogs load or fail. Its `shown`, and whether
`shipped_placed` keeps what is there, ask about that scheme's own picture
(`Shipped::picture_shown_by`); another scheme's shipped picture still in effect is not it.
Following and the fit ask about any shipped picture (`Shipped::is_shown_by`), so an apply
works it out again from the scheme in effect and swaps it.

## Files

- `~/.local/share/mars` is a stow-folded link into the dotfiles repo, so nothing core writes may
  go there: pictures live in `$XDG_STATE_HOME/mars/wallpaper/` (a real folder). An acting core
  moves the saved and tried pictures from the old `$XDG_DATA_HOME/mars/wallpaper` once, rewrites
  the settings files' paths, deletes the old folder and applies so mars-theme relinks.
  The caches (`~/.cache/mars`), settings.toml (`~/.config/mars`) and core's runtime dir are
  real folders, not links.
- Everything lives in `$XDG_STATE_HOME/mars/wallpaper/`: the original (`STAMP-original.png|jpg`,
  the extension from its content; a downloaded one's STAMP ends in `-` and its URL's sha1) and, when recoloured, `STAMP.jpg`. Every set or follow
  makes new names: mars-theme restarts swaybg only when its link's target changes, so reusing
  `current.jpg` would leave the old picture on screen. The previous files are deleted only after
  mars-theme succeeded, and an acting core deletes any other file there at start, so only the
  wallpaper in use and favourites stay on disk. A picture the user chose is copied in; their file is never
  touched.

## Yours

- A picture set from a `path` (`wallpaper.set|try`) is kept in `yours/` under the wallpaper
  folder, named by the sha1 of its content and its extension. The chosen file is checked (a
  regular file, at most 40 MB, a PNG or JPEG signature) and hashed before anything is copied, and
  a `yours/SHA.EXT` already there is used as it is, so choosing the same picture twice copies it
  once. `[wallpaper] yours = [{path, name, strength?}, ...]` lists them newest first (`[[wallpaper.yours]]`
  tables read the same); `name` is stored because the kept copy's file name is a hash. The same
  content chosen again, whatever its file is called, moves to the front with the name and
  `strength` it has in the list. A path
  already in `yours/` is used as it is and moves to the front. `strength` is the picture's own:
  a pick with a `strength` stores it, one without places the picture at its stored strength (else
  the default), and `wallpaper.strength` on a kept picture in effect stores it too.
- The STAMP-original is a hard link to the kept copy (a copy only where linking fails), so the
  picture is stored once, and deleting either name never touches the other:
  `wallpaper.yours_remove` of the picture in effect leaves it on screen.
- `origin` of such a picture is `file:` + the kept path, never the person's file: that is how
  the UI tells which of `yours` is shown. Its readable name goes in `[wallpaper] name`, written
  with `origin` by every writer of the picture (cleared by those that place any other), so the
  topic's `name` stays right after the picture leaves `yours` and before the list is written.
  Without `name`, the topic's name comes from `origin`; settings from before keep `file:` + the
  chosen path, named from it.
- Only the list of the file being written changes: a set writes settings.toml's and the
  trial's, a try only the trial's, so a reverted try adds nothing and `settings.save` brings
  the trial's list over with the rest of `[wallpaper]`. Each list is changed from what the file
  holds under its folder lock (`settings_file::edited_from`), so a set and a remove at once
  can't bring back an entry the other took out. A tried picture's kept copy stays on disk until
  the next start: the sweep there (before the wallpaper folder's) deletes every file in `yours/`
  that neither list names. A `yours` key that can't be read shows no pictures and keeps every
  file in `yours/`. Picks and removes leave such a list as it is (nothing listed, nothing
  deleted) until someone fixes the file: writing over it would let the next sweep delete the
  copies it named.
- `darken` and `blur` (`wallpaper.effects`) are strengths from 0 (off) to 100, drawn by the UI;
  core only stores them, absent from the file while 0, and reads a number out of range as the
  nearest end. They always save, even during a theme trial (written to
  settings.toml and the trial alike, as favourites are): effects are not part of a theme, so a
  reverted trial keeps them.
- A favourite once downloaded keeps its original and depth files (`kept_favourites.rs`), and
  picking it again downloads nothing. Un-favouriting deletes nothing at once: the next clean-up
  at start takes it.
- Downloads go through curl to a file (`mars_fetch::download`, shared with sounds: `--max-filesize`
  40 MB here, https only, redirects too), not through `mars_fetch::http`, which holds bodies in memory.

## Recolouring is a child process

`mars-recolour` (its own crate, `core/recolour`) decodes, recolours and encodes in a process of
its own: a decoded 4K picture is 30+ MB, and a resident core's allocator would keep that heap
after the work. The child returns it to the system as it exits. The formula is
`core/recolour/src/recolour.rs` (σ 42/255, nearest boost 0.6, luma kept 0.55, strength 0.85 by
default); `ui/shaders/recolour.frag` must match it.

## Depth maps

Words as in the glossary (Wallpaper). `mars-depth` (crate `core/depth`, its `CONTEXT.md`) works
out the depth map of the wallpaper in effect (tried or saved), in a child process for the same reason as the
recolour, with the model the depth module keeps.

- It runs on core's own originals only (in the wallpaper folder), named by the stamp:
  `STAMP-depth.png` (the map) and `STAMP-depth.json` (the facts). A follow or recolour keeps
  the original, so it keeps the map. Only a core where both `wallpaper` and `depth` may act
  runs it (`depth_maps::may_run`): with `depth` observing, nothing would keep the model.
- The module follows the `depth` topic rather than being told: `off` means Depth effects are
  off, `ready` that the model is there, anything else that it is coming. Whenever that topic,
  the settings files or the set queue change, the module catches up: with the feature on, the
  model ready, the set queue drained and no facts for the original in effect, it starts a run; a
  run for any other picture, or any run once the feature goes off, is stopped: the child is
  killed and reaped before its parts are removed, so no late write leaves one. A tried picture (`wallpaper.try`, `theme.try`) gets its run like a saved one, so
  depth effects show during the trial; trying another stops it, and a revert brings back the
  saved original, which has its map or catches up. Waiting
  for the queue keeps a run from competing with an apply.
- `mars-depth` runs in background.slice (`util::placed_in_background`, as helpers do, scope
  `mars-core-depth-PID`): it is never waited on, while a recolour is, so a recolour stays in
  core's cgroup. Both get the parent-death signal (`mars_fetch::stop_with_core`, which also
  ends a child whose core died before the signal was set): core's unit has
  `KillMode=process`, so a restart would leave them.
- Each run writes parts named by its run number (`STAMP-depth.png.N.part`), so a stopped run
  removing its own parts never touches a newer run's. The map and then the facts are renamed
  into place only after it succeeded and its facts parsed; if the facts' rename fails the map
  goes too. Facts that can't be read, facts whose map is missing, and facts made by another
  model count as missing: both are removed and the picture runs again. The facts name the
  model by its file's stem (`mars-depth` takes it from `--model`), so the model store's file
  name is the one source of the id.
- A failed run (a non-zero exit, or output that can't be read) is remembered in memory, not on
  disk, until the next `depth` topic event: each is a change, even when an off and on were
  coalesced into one `ready`, so switching off and on retries it, and so does a core start. A
  child killed by a signal (oomd on background.slice) is not remembered: it counts as stopped
  and runs again at the next catch-up.
- The files go with their original (`following::removed_if_unused`, the original first). The
  theme module calls that outside the set queue, so a run can finish after its original is
  gone: a run checks the original after renaming its files into place and removes them if it
  is gone. Either the run sees it gone or the removal comes later and takes the files. The
  start-up sweep keeps only the depth files of a picture in use, so parts and orphans left by
  a crash go there.
- `depth` in the topic is worked out at each publish from the `depth` topic, the files on disk
  and the remembered failure (`depth_shown.rs`): `ready`/`flat` with `file` whenever this
  model's facts and map are there; else, on a core that may run, `failed` (the model
  failed, or the run failed) or `working` (the model is coming, or a run is going or waits for
  the queue). For a theme's shipped picture (none
  picked) it is `ready` with the map shipped beside it, `NAME-depth.png`, without the model. It
  is null while the feature is off, for a picture that has neither, and on a dev core with no map on disk: that
  core never runs, so `working` would never end. A run's seconds and peak resident memory come
  from its facts and are logged.

## Order

`wallpaper.set` runs one at a time in arrival order; catalog, choose, follow and thumbs answer
meanwhile. Applying (mars-theme and the follow-recolour) belongs to the theme module's applier
(theme/CONTEXT.md); `following.rs` is the part of it that touches this folder.

## Thumbnails

`wallpaper.thumb` is a 480×300-covering JPEG (a 300×188 tile at 1.6x) of the picture: about
25 KB where the picture is 1-30 MB. A picture in a collection Mars offers by default (a
scheme's `wallpapers` or the `recolour` list) has one made ahead in the public repo
`marsian83/mars-wallpaper-thumbs`, named by the picture's git blob sha from the trees listing.
Settings sends `wallpaper.thumb` only the picture's URL (a favourite is only a URL too), and
core finds the sha in its kept listing of the URL's repo, so a client can neither skip the
made-ahead thumb nor name another picture's. Core asks the repo only for a picture with a sha
whose origin lies in a collection offered by default (`SchemeCollections::offers_by_default`,
the module's copy from `theme.schemes`), at the address `MadeAhead` builds. The URL→sha rows
are `RepoListings`' alone: a repo's are read from its kept listing once for a burst of asks,
replaced whenever a fetch or a stale fallback answers for that repo, so a change upstream is
seen without a restart, and dropped 30 s after the last ask, so they cost no memory between
visits to Settings. A daily workflow
in that repo runs `mars-wallpaper-thumbs` (`core/wallthumbs`) over the dotfiles' `theme/` to make the missing ones, with the same
`Picture::covering` and JPEG encoder as `mars-recolour --cover` here, so a thumb is the same
picture whichever side made it. A picture changed upstream has a new sha,
so a made-ahead thumb is never stale, only missing until the next run. When there is none
(missing, a collection the person added, a repo not listed yet), core
downloads the whole picture with the same curl limits as a set and `mars-recolour --cover`
shrinks it here, so the repo only makes thumbnails fast and nothing depends on it. No
third-party resizer is asked: it would learn every picture a person browses. Either way the thumb lands in
`$XDG_CACHE_HOME/mars/wallpapers/thumbs/<sha1 of url>-<blob sha>.jpg`, the sha being the one
the listing gives now. Picture URLs name the branch `HEAD`, so a name of the URL alone would
outlive an upstream change; a name of the sha alone would claim content the file may not have:
the fallback downloads `HEAD`, which can be past the listing (an hour old when browsed), and that picture
would then pass as the old blob, for every URL with it. Named by both, a thumb is made again
whenever the listing changes. A shipped picture (`wallpaper.thumb {scheme}`) is shrunk from
the install's copy, never fetched, and named `shipped-<sha1 of origin, size, mtime>.jpg`, so an
update that changes the file makes a new one. Without a sha it is `<sha1 of url>.jpg`; a favourite asked
before its repo was ever listed gets one of these, and the other once the repo is listed.
Asks for the same name share one download. Asking again touches the file's
mtime, which mars-cleanup's job `wallpaper-thumbnails` reads to bound the folder (7 days, 10 MB,
about 800 thumbs). At most eight downloads run at once, and two shrinks: `mars-recolour`
may decode a picture of up to `core/picture`'s cap, ~134 MP or ~536 MB as RGBA.
