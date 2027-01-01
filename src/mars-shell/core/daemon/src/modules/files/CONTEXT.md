# files

Browsing folders and the file picker's sessions (INTERFACE 3.1l). Facts the code can't show.

## Where the module task's work lives

`Serving` is one struct (one task, one `select!` loop); its methods are split by what they
serve, each child reading its fields directly. `serving.rs` keeps the loop, the verb and
`Done` dispatch, topics open/close and remembered choices; `serving/tables.rs` the MIME and
`picker.json` tables (load, save, drop when idle); `serving/archives.rs` archive browsing,
unpack and password prompts; `serving/picking.rs` a pick's start, answer and cancel;
`serving/recents.rs` the recents scans; and `serving/renamings.rs` the rename previews. A new verb goes in the child that owns its domain.

## Zero idle cost

- No inotify fd, thread, cache or file handle exists while no `files.*` topic is followed and
  no pick is open. A watch is created with the first topic on a folder (or on `files.places`,
  or `files.templates/all` on the templates folder) and closed with the last; two families on one
  path share one watch.
- The MIME tables and `picker.json` are loaded with the first user and dropped 30 s after the
  last one ends. A new user within the 30 s keeps them.
- Recents are read once per follow and never watched; a search stops when its
  topic is dropped and never publishes after that. A rename preview (`serving/renamings.rs`)
  holds its work and detail cache only while one of its two topics is followed. A
  `renaming_set` may come before its follow (the dialog sends as it opens), so an id set and not
  followed is kept a minute, then dropped at the next `renaming_set` or rename follow.
- `ui.shown` is followed only while a pick waits; with no ui for 10 s (1 s in a test profile)
  the pick answers `unavailable`.

## Why renames use RENAME_NOREPLACE

Check-then-rename races with another program creating the same name and overwrites its file.
`renameat2(RENAME_NOREPLACE)` makes the kernel refuse. A file system that doesn't support the
flag (some FUSE mounts) gets `failed`, not a racy fallback. The same flag undoes a trash
(`trash::restored`, used by `fileops` undo).
`files.rename` to the entry's own path makes no syscall but an `lstat` (gone: `failed`). An
`EEXIST` whose target has the source's dev+inode (a case-only change on vfat/exfat/casefold,
or a hard link) goes in two NOREPLACE steps through a free `.mars-rename-N` sibling: a plain
`rename` there is a kernel no-op. If the second step is refused (a real other entry, say a
hard link), the entry is renamed back and `exists` answers; if that rename back fails too,
`failed` names the hidden path the entry was left at. Tested on a casefold tmpfs in
`unshare -rm` (skipped where user namespaces or casefold are missing).

## Trash (Freedesktop Trash spec 1.0, by hand; no GIO in core)

- One classifier, `MountTable` (the mount table read once per command or job, never per file),
  decides for trashing, the Trash view, restore, purge and empty alike. A path is placed by
  its real folder (`MountTable::real_entry`: links in the parent followed, the last component
  kept), so a folder reached through a link goes to the trash of the drive it is really on.
  Resolving never touches a FUSE, gvfs, network or virtual mount: past such a mount's top
  the rest of the path is taken as written. `real_folder` (every link followed) is the same
  walk for a folder things go into. Every "which mount holds this" (trash places,
  `MountKind::of`, `stallable_top`, props details) goes through these two.
- Home trash `$XDG_DATA_HOME/Trash`, used when the file is on the mount that holds it.
- Otherwise the file's mount top (`/proc/self/mountinfo`, longest prefix): `$top/.Trash/$uid`
  when `$top/.Trash` is a real directory with the sticky bit (not a symlink), else
  `$top/.Trash-$uid` (made 0700 if missing).
- `DriveTrash::of` a mount (kinds from `fileops::mounts::MountKind`): local and removable
  drives are `Usable`; FUSE (sshfs, rclone...) and network (nfs, cifs, smbfs, afs...) mounts
  are `LeftoverOnly` and read-only ones `ReadOnly`: nothing new goes there, but a
  `.Trash-$uid` already there
  (another program's, or one written before this rule) is listed, restored and emptied like
  any other. gvfs and virtual file systems are `Never`: no trash, not listed. This follows
  what desktops do with network shares (delete with a warning) while losing nothing already
  trashed there.
- Refusals (`usable_place` → `Untrashable`): `TrashPlace::NoTrashHere` (FUSE, network,
  gvfs, virtual: "network places have no Trash here"), and a drive with no Trash of this
  user's yet that refuses making one (EACCES/EPERM, e.g. a root-owned top), are code
  `no_trash_here`, the only one after which the ui offers to delete forever.
  `TrashPlace::Refused` (in a Trash, read-only drive, no mounted drive), holding the Trash
  and a trash folder that can't be made for another reason (home Trash, a folder not the
  user's own, EACCES inside an existing `.Trash-UID` or `.Trash/UID`, I/O errors) are
  `no_trash`: a plain refusal. This module only answers the question; trashing, deleting,
  new folders and undo are `fileops` jobs for the picker and the explorer alike (INTERFACE
  3.1s; the picker's own `files.trash/untrash/delete/mkdir` stack went 2026-11-27).
  `fileops.trash` leaves one problem per refused path and a `forever` token on the ended row
  (the prints taken at refusal); both windows ask through `ForeverOffer` and spend that token
  with `fileops.undo` (fileops/CONTEXT.md, Undo).
- `usable_place` resolves the path once and returns `Usable {place, recorded}`: `recorded`
  is the info file's `Path` (relative to the drive top for a drive trash, from the real
  path). `MountTable` resolves the home trash only when first asked (`OnceLock`), so
  `stallable_top`'s table read costs one mountinfo parse.
- Anything inside a trash (the home trash, and on a mount other than the home trash's,
  `$top/.Trash-$uid`, `$top/.Trash`, in any case on vfat/msdos/exfat; their `files/`
  and `info/`, or those folders themselves) is `no_trash` "it is already in the Trash": it
  would lose its own info file and restore into the Trash. `fileops.trash` and a replace's
  Trash step go through `usable_place`, so both refuse. A replaced file is placed by
  where it lived (`Swap::settled` asks about the target path, not the swap name), so a
  replace still sends the old file to the Trash.
- Every trash folder used (`$uid`, `.Trash-$uid`, `files/`, `info/`) must be a real directory
  (lstat, never a symlink) owned by the user; a failing `.Trash/$uid` falls back to
  `.Trash-$uid`, a failing `.Trash-$uid` is `no_trash`. A path that holds its own Trash
  (`~/.local/share`, a mount top) is `no_trash` before anything is made.
- Name: the file's name, cut on a character boundary so `NAME.trashinfo` fits 255 bytes,
  then "name.2", "name.3"... until `info/NAME.trashinfo` is created with
  `O_EXCL`; `Path=` percent-encoded from the path's raw bytes (absolute for home trash, relative to `$top` for a drive),
  `DeletionDate=` local time `YYYY-MM-DDThh:mm:ss`. Then `rename` into `files/NAME`, never a
  copy. A failed rename removes the info file. `directorysizes` is not kept (the spec allows a
  stale one).
- Durability: an item is never renamed in before its own info file is `fdatasync`ed
  (`Recorded::moved_in` syncs it itself unless its batch already did). `fileops.trash`
  and an undo go in batches of at most `TRASHED_TOGETHER` (128): `trash::recorded` writes each
  info file unsynced, `made_durable` starts writeback of all of them, then fdatasyncs them on up to
  64 threads side by side, all joined before any rename (syncs that wait together share one ext4
  journal commit: 10k items 3.3 s against 20 s for batches of 64 synced one after another; `syncfs`
  is faster when idle but waits on every other writer of the drive). Every item of a batch holds its
  info file open, jobs have no limit on how many run at once, and the core's soft fd limit is 1024
  with about 94 in use. So the jobs of one `Serving` share an `InfoFileRoom`: 256 open info files in
  all, or a quarter of the soft fd limit where that is less, each new batch taking at most half of
  what is free, so one job alone gets 128, many settle on even parts, and batches stuck on a slow
  drive never take it all. One item always goes through and nothing waits for room, so jobs can't
  hold each other up. Raising the fd limit
  instead would reach every program the core starts. A job in a helper process has a room of its
  own. Beside batches of 256, 10k items take about 13% longer with 128 and 40% longer with 64. With
  no thread to start, the syncs run one after another. Then the renames run in order, with cancel
  and pause checked before each, as they are while the batch is written and synced (128 syncs take
  seconds on a busy disk); either one drops the rest of the
  batch, so a paused job holds no file open, and Resume records them again. A batch ends early at an
  item whose info file can't be written, so earlier items still move before its error. A crash
  between the sync and the renames leaves info files without entries: not rows, removed by Empty
  (trash/CONTEXT.md). A `Recorded` dropped without moving (a halt, a failed sync or rename, the rest
  of a batch after a failure) removes its own info file. A name taken in `files/` moves under the
  next number, synced alone. Right before its rename an item checks that its info path is still the
  inode it wrote (an Empty sweeps entry-less info files older than 10 s; a waiting batch can be that
  old); if not, it writes a new one from the same number and syncs it alone, so it never moves in
  under none or another's. The replace path (`trashed_as` from `Swap::settled`) writes the info
  files of what it is about to replace in such batches ahead (fileops/CONTEXT.md), and moves them
  one at a time.
  Tests watch the order through `trash::steps` (test builds only).
- `trash::restored` (fileops undo) refuses a `files/NAME` that is not the `same_item` of the
  item it trashed (trash names and inode numbers are reused once the Trash is emptied; birth
  time too), then renames back with NOREPLACE and removes the info file.
- EINVAL from `renameat2` means "unsupported flag" only when the target isn't inside the source.

## Names

`naming::problem` is the one check for a new name (save, save_many, rename, check_name): not
empty, no `/` or NUL, not `.`/`..`, at most 255 bytes. `save_many` names come from apps (the
portal's `SaveFiles` `files`); a `..` or absolute name would otherwise escape the folder.
xdg-desktop-portal's source was not checked for its own filtering; core doesn't rely on it.

A save answer onto an existing entry (lstat, as `check_name` does) is refused `exists` unless it
says `replace: true`; onto a folder (`is_dir`, which follows a link) it is always refused. One
`check_overwrite` covers save's path and each of save_many's joined paths; `exists` carries
`detail.names` so the ui can name the clashes. The ui asks before setting the flag, so a stale
`check_name` (the name changed while the check was in flight) can't overwrite silently.
`check_name`'s `is_folder` follows a link too: a link to a folder is a folder, never "Replace?".
Every refusal of an answer has its own code (`folder_clash`, `read_only`, `filtered`, ...) and
`detail`; the ui words them, so `msg` is log text. `naming::folder_takes_files` is the one
writable test (`check_name`'s `writable` and the answer's `read_only`). `naming::extension`
treats `tar.gz`/`bz2`/`xz`/`zst` as one extension.

A name that isn't UTF-8 is carried as its bytes everywhere (`Entry::file_name`, listing keys,
inotify names, helper reads): rows give `id`/`path` in the wire form (`util::wire_path`) and
`name` lossy. The lossy name is only for showing, MIME by name, sorting and search matching;
nothing finds a file by it. A rename takes the old path from `path`, never from `name`.

## Nothing blocks the module task

A dead gvfs/fuse mount can hang a stat for minutes. File-system calls run in blocking jobs:
`files.place` facts (exists, access, trash place) come with each folder read; a pick's start
folder and the answer's checks run under `fileops::mounts::FILE_SYSTEM_LIMIT` (2 s, shared
with the explorer's last-folder check; `timeout` on expiry); recents scans (local and devices,
and listing the devices) under 3 s, after which the list is `partial`. Nothing slow is awaited
in the `select!` loop either: a pick's start (app name from `.desktop` files, start folder)
and its answer's checks are jobs that land as `Done::Pick`; a pick
starting is counted in `Picks` (`starting`), so `pick_cancel` by token reaches it. Memory
writes are one job at a time (`MemoryWrites`; a save during one writes again after it), and
the tables aren't dropped while one runs (a re-read would miss the write). The first
`MimeDb`/`Memory` load is still awaited inline (local files, once per use). A job that
panics is logged; a lost whole read lands as `failed` (`listed_or_lost`), never `loading`
forever; a lost name read keeps the listing and reads the whole folder again (`NamesLost`).
`files.page` renders are tracked per client (`pages::Renders`): a newer ask from the same
client kills the earlier `pdftoppm`. A page picture's mtime is when it was made (valid while
>= the PDF's mtime); a reuse bumps only its atime, which mars-cleanup's job `pdf-pages`
(the later of atime and mtime) counts as use, and it bounds the folder.
Local recents read at most 5,000 entries per folder and keep only the newest 240 while
reading. The scan keeps only the path and `Facts` (one `stat`); the MIME guess and thumbnail
lookup run for the 60 kept.

Folders on `fuse.*`, gvfs and network mounts (`fileops::mounts::stallable_top`: links on
local mounts followed, nothing on the mount itself touched) are read by a helper process (`folder_helpers.rs`, `util/helper.rs`), one per mount
top, living 15 s after its last read: their stat facts come back in batches of 500, and 2 s
without a line kills the helper and answers the read with `error: failed`. MIME, kind and
thumbnails are still worked out in the core from those facts. Such folders get no inotify
watch (adding one walks the path, which can hang the task itself). Pick checks, recents and
listing the devices still use blocking jobs under their limits.

## Reading a folder in parts (folder_read.rs)

- A local whole read lists the names first (one `read_dir`, up to `MOST_ROWS`), then reads
  their facts on 4 scoped threads in parts. A part ends at 150 ms or when it holds as many
  entries as are already read (at least 256), so parts double: a part past the 256 touched
  keys of `ShownRows` is a full `set_list`, and doubling keeps the rows sent over all parts
  under twice the folder. Each part is one blocking job; the next is spawned when it lands, so
  a lost or stale part never chains on. The first part carries the place facts.
- A first read (no listing, or an error) shows each part at once (`filling`; `loading` stays
  true until the last). A re-read of a listed folder gathers its parts aside and swaps them in
  whole at the end (`replace_listing`), so rows never vanish mid-read.
- Each read owns a stop flag beside its task (`Reading`); releasing the folder's last
  follower drops it, which aborts the task and sets the flag. The flag is what stops a
  running part: aborting a `spawn_blocking` doesn't. The workers check it between entries.
- Helped folders (below) still read whole: their helper already sends 500-entry batches, but
  under one call; streaming them would need the helper reply split into parts.
- A folder followed less than 70 ms after the previous new folder waits 70 ms before its read
  starts (`ReadStart::AfterSettling`), and a release in that window aborts it unread. Holding
  an arrow key in columns follows one folder per key repeat; the first folder a window opens,
  and a folder opened on its own, read at once. Decided in core rather than in the columns
  view so every caller gets it; the cost is 70 ms on the later lanes of a columns view opening
  several at once.

## Going back to a folder (left_folders.rs)

- When the last follower of a local folder leaves, its finished listing (not one still filling,
  not inside an archive) is kept: at most 5 folders and 20,000 rows, oldest out first, each
  forgotten 120 s after it was left. Nothing watches a kept folder and nothing runs for it.
- Following it again shows the kept rows at once and reads it again as a re-read (parts
  gathered aside, swapped in whole), so a change made meanwhile lands as an edit, never as stale
  rows that stay. Memory is the only cost: a few hundred KB for a usual folder, and all of it
  goes 2 min after the explorer closes.

## Thumbnails

- mars-cleanup's job `thumbnails` bounds `~/.cache/thumbnails`.
- `thumb` is read from the shared cache other programs fill (`~/.cache/thumbnails`), never
  made here. The file manager most installs carry writes only `x-large` (512 px), so
  `large` and `normal` alone found none and every picture was decoded from the full file in
  the ui (48 screenshots: 1.5-2.8 s of CPU and ~25 MB more to open the folder).
- Sizes are tried `large`, `x-large`, `xx-large`, `normal`: the smallest one that is sharp in
  Quick Look and the preview pane first, a 1024 px one only before a blurry 128 px one.
- A folder read (and a helped whole read) lists the four size folders' names once, when its
  first picture, video or PDF row needs a thumbnail (`ThumbnailCache::shared_listed_once`), and
  stats only a thumbnail that is there for its date: probing cost up to four failed stats per
  picture. Name reads, recents, search and details still probe (a few files each). The name
  sets live only as long as that read.

## MIME types

- Suffixes are lowercased on their own (`name[at + 1..].to_lowercase()`), never sliced out of
  the lowercased name: `İ` and the Kelvin sign change byte length when lowercased.
- Lookup reads `mime/globs2`, `aliases` and `subclasses` from the user's data dir first, then
  each `XDG_DATA_DIRS` entry. The user's own types win: the user's `*.ts` is `video/mpeg`,
  which differs from what gio answers.
- `MimeDb::installed()` is the read that per-request users share (handlers, explorer streams,
  fileops, archive paths): it reads again only when a data dir's `mime` folder changes mtime,
  as update-mime-database's renames make it do. The serving tables and trash keep the read
  they made at start.
- gio (what Nautilus and the old pickers use) sniffs file contents when globs tie or none
  match. Core doesn't sniff for listings; the golden table (`daemon/tests/fixtures/files/
  gio_content_types.tsv`) records gio's answers, `mime/globs2` beside it the globs of
  shared-mime-info 2.5.1 that fit those names, and the test lists the names where gio's
  sniff differs and is accepted: `noext`, `.bashrc`, `libx.so.1`.
- Only `files.details` sniffs, and only for one file: a `textual` name whose first 32 KiB
  aren't text, or a name of no known type (`sniff.rs` reads each folder's `magic` file then
  and drops it; nothing is kept). Found in the wild: a 110 MB Matroska video named `.log`.
  `magic` only knows `application/x-matroska`, which `Kind` counts as video.
- `files.details` reads EXIF (`photo.rs`, kamadak-exif) only for the one file asked about,
  never for listings: the reader stops at the EXIF block, which sits at the start of a JPEG.
  `taken` is the camera's own clock with no zone, shown as is: converting it would move a
  photo taken abroad to the hour it was here.
- `files.peek` renders markdown to HTML itself (`markdown.rs`) and leaves raw HTML and pictures
  out. Qt's own markdown fetched every picture from the network while laying the text out, and
  mars-ui crashed (SIGSEGV in `QQuickText::resourceRequestFinished`) when a fetch ended after
  the preview had moved on; it also ignored raw HTML badly (after a `</details>` only code spans
  showed) and gave paragraphs no spacing. Raw HTML is dropped rather than sanitized (the user's
  pick, 2026-11-28): a sanitizer crate brought ~50 dependencies.
- Row `textual` is by name (`MimeDb::is_textual`: a `text/*` lineage, not image, video, audio,
  PDF or folder). `Kind` stays one word per row; CSV is `spreadsheet` and still `textual`.
- Unit tests that load MIME must use `/usr/share/mime` only (`system_types()`), not the
  user's data dir.

## Watching

- inotify events on a busy folder (a download, a build) arrive in bursts; a folder's changes
  are coalesced for 150 ms, then each touched name is re-stat'd once. One read (whole or
  names) runs per folder at a time (`Folder::reading`); a flush during it adds to
  `dirtied_while_reading`, which is flushed as soon as the read lands. Restarting a running
  whole read instead never finished on a folder busier than its read time, and a whole read
  landing after a name read put back a file the name read had seen. An `ATTRIB` event is
  needed too: `dir_changes()` alone misses size and time changes of files written in place.
- A followed path that is missing (deleted, not made yet, `/run/media/$USER` before the first
  mount) waits on its nearest existing parent with `IN_MASK_ADD` (the parent may be watched as a
  folder too; a plain add would replace its mask). A create of a name on the path re-arms it
  and re-reads; `MOVE_SELF` drops the old watch, which still follows the moved folder.
- An add refused for any reason but a missing path (`ENOSPC`: the watch limit; `EACCES`)
  is a warning once and `live: false` in the place state, not a wait on the parent. A re-arm
  that flips `refused` counts as a change of the whole folder, so the state is republished.
  Helped folders (no watch) are `live: false` too.
- A second topic on an already-read folder must be published on open from the cached read,
  not waited for.

## Publishing a view (shown_rows.rs)

- A view keeps only its listing keys in shown order (`ShownRows`), not rows. A change names
  the touched keys (`Folder::touched`: a name read's names, the entries a whole re-read
  changed, the names and part names of arrivals that came or went), and each view turns them
  into `RowEdit`s (`hub.edit_list`): remove what is no longer shown, move and replace what
  changed, insert what is new, found by binary search with the view's comparator. Cost scales
  with what changed, not with the folder; no whole-list diff runs. A view with no keys yet,
  another filter (a pick ended), an error, or over 256 touched keys gets a full build and
  `set_list` instead. Measured (opt-level 3, in-process): one new file into 40k
  rows 931 ms before, 14 ms after; 60 new 945 ms before, 50 ms after.
- The order is total: the order's own rule, then a file before an arriving copy of the same
  name, then the listing key, so a fresh build and an edited view agree row for row (the fuzz
  in `folders_tests.rs` checks that over random changes, arrivals and orders). The Home rule (standard folders first, default order only)
  is decided once per view, not per comparison.
- When only fractions move (`only_fractions_moved`), each arriving row gets a `Replace` at its
  shown place (`Shaping::arriving_edits`), so a copy over a file of the same name updates the
  copy's row, not the first row with that id.
- Closing a view of 2,000 rows or more calls `malloc_trim` (`util/heap.rs`): glibc kept 90-310
  MB after a big folder closed.

## Search

- URIs (thumbnail keys, portal results) are `file_uri::uri_of_path`,
  byte for byte GLib's `g_filename_to_uri` (`;` is `%3B`; raw non-UTF-8 bytes kept).
- A folder is walked once, by the `ignore` crate's threads, however many queries are typed: the
  walk keeps every name below it (`names.rs`) and each query reads those, in milliseconds. The
  names go 30 s after the walk starts (a file made since would never be found) or 2 s after the
  last search closes; a query after that walks again. A topic with no query only starts the walk.
- Caches (`node_modules`, a folder holding `CACHEDIR.TAG`) are set aside and walked last, and
  their files list after all others and lose first when more than 1,000 match. Git's ignore rules
  aren't used: `ignore` never says what they left out, so finding it would take a second walk of
  everything.
- It follows no symlinked folders and stops when the names take an eighth of the memory that was
  free when it started, 1 GiB at most (`open.rs`). It stays on the root's mount and
  the local disks mounted below it (a separate `/home` is searched from `/`), never onto removable
  media (a sleeping drive or disc blocks for seconds), a mount that may stall or a virtual one
  (`MountKind::Local` only; `RootMount`, from the mount table, so a dead mount below is never
  stat'd).

## Standard folders

`special.rs` reads `user-dirs.dirs` and marks folder rows whose path equals a configured dir
(folder, recents, search; never trash rows). Folder rows read it once per load of the MIME
tables (dropped with them; an edit shows after the module's next idle drop, so a shown view never
changes order under its kept keys); recents and search read it once per batch. The Home listing
puts them first only for the default order (`name`, ascending), in name order among themselves.

## Test traps

- `picker.json` holds the picker's `order`, the explorer's `explorer_order` and `preview`, and the
  shared `hidden`. One that doesn't parse becomes `picker.json.broken`; one that can't be read is
  never written over, and the choices then stay in memory, past the 30 s, until core ends.
- Only `files.view`/`order` (per `by`)/`hidden`/`preview` are latest-wins (`latest_key`); acting and pick verbs
  sent without an id must never replace a queued one.
- The test Mirror caches: wait for `prompts` to empty before reading the next pick's row.
- Test outputs under `daemon/tests/common/files.rs`; the dev profile answers every acting verb
  `denied`.

## Renaming many

`renaming/` (its own CONTEXT.md) names many items at once for the preview topics here and for
`fileops.rename_many`, which runs them.

## Archives

Paths may continue below an archive file; `archive/` (its own CONTEXT.md) splits them, keeps
one index per archive built from a helper child's notes, and fills folder listings from it.
