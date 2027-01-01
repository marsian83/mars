# fileops

Copy, move, duplicate, link, trash, delete, restore, purge and recursive mode changes for the
explorer and the picker (INTERFACE 3.1s; the one acting engine since the picker's
`files.trash/untrash/delete/mkdir` went, 2026-11-27). Own module: a long copy never queues behind a folder read in `files`. The owner task, its
verbs, job states and rows: `serving/CONTEXT.md`.

## Threads, lanes, cancel

- Each running job has one `std::thread`; counters are atomics the tick reads. The thread checks
  `StopFlag` and `PauseGate` between 8 MiB (copy_file_range) or 1 MiB (read/write) steps and
  between entries, so cancel and pause act within one step.
- Problem, `left_in_both` and undoable notes are shown by the tick when armed (a merge sends one
  per entry). A panicking job thread still ends its job (`worker::EndsOnPanic`: `failed`
  problem, `Canceled`); its journal stays for the next start's sweep.
- A lane is (source `st_dev`, target `st_dev`) of the first source; delete and duplicate
  use (source, source). One job runs per lane, later ones show `waits_for`. `start_now` runs a
  queued job beside the lane's holder. A same-device move and a trash are renames only, no
  lane (a picker or explorer Delete never waits behind a long copy or an unanswered ask).
- Delete and trash act only on the item chosen: admission (`checked`) records each source's
  `Fingerprint` (`Request::print_the_chosen_items`, `prints`, journaled); `removing` reads the
  item through its folder fd right before and goes on only if `same_item`, else `changed` and
  kept (no print, as from an older journal: kept too). A trash checks before writing its info
  file and again right before every rename (`Recorded::moved_in_unless`; a taken name or a swept
  info file means a second sync and a second rename), so an item saved under the name during a
  sync stays. One with no Trash is checked again before it is offered for deleting for good.
  Retries and continues keep the prints. They skip a source only when it is not found or its
  folder is a file now: one that can't be looked at runs and gets its problem. The skip comes
  before `archive_edits::routed`, so a retry never edits an archive that took a folder's name;
  only an extract keeps such sources, since they are inside its archive.
- Jobs of a `picker-` window (`Job::shown_by_its_picker`) post no end note and aren't kept
  until dismissed: the picker shows their problems (ui `JobEnds.trouble`).
- Jobs of every kind (copy, move, duplicate, link, trash, delete, undo, restore, purge, empty,
  permissions) with a source or target on a `fuse.*`, gvfs or network mount
  (`mounts::stallable_top`: the mount of the path with links on local mounts followed, never
  touching the stallable mount itself; an undo also counts the paths in its plan) run in a
  helper process (`util/helper.rs`): one child per job, the whole `worker::run` inside it.
  `helped_job.rs` is the core side (start, bridge, cancel, `wants_helper`), `job_child.rs` the
  child side and the wire types (`JobOrder`, `ChildNote`, `Steer`, `PartsOrder`). Notes come back as lines, progress as a mirror of the counters sent only when
  changed (at most every 250 ms), so a stuck job goes silent and shows `stalled` by the usual 15
  s rule. Pause, resume, answers and cancel go down as tells; cancel kills the child at once
  when the job shows `stalled`, else after 3 s of silence. A killed or crashed child ends the
  job with a `failed` problem (canceled, or done with problems); its journal stays, so the next
  start offers `continue`/`discard`. Local disks keep the thread.
- The `fileops.job` wire is serde on the job's own types (`Request` whole, `UndoPlan`, `Note`,
  `Answer`): parent and child are the same binary, so there is no second schema to keep. Every
  closed set of names is one enum whose wire name is its serde name (`JobKind`, `Phase`,
  `ShownPhase`, `ClashAnswer`, `ProblemCode`; `Display`/`FromStr` come from it, `util/wire_name.rs`);
  `wire_names_tests.rs` pins each name. `JobKind::can_run_in_a_job_child` lists every kind:
  extract and archive edits never run in a child (no runtime for their archive tool child), so
  an archive edit with sources on such a mount stays in the core (a mount dying mid-edit
  stalls its job thread until it answers; cancel can't end it). New items never go to a trash on a `fuse.*` or network mount, but one left
  there earlier is listed (files/CONTEXT.md "Trash"), so restore and purge count their items'
  paths, an empty of one trash its path, and an empty of all every listed drive top: any of
  those on such a mount runs the job in the helper. The document portal has no trash.
## Safety rules the code follows

- Walking is by directory fds with `O_NOFOLLOW` and `AT_SYMLINK_NOFOLLOW`; full paths are never
  resolved again mid-walk. The scan's totals (with `Mounts::Cross`: a copy enters mounts inside
  a source) and mode changes (same device) use the shared `util::tree_walk`; copying, moving and
  removing walk their own way (each step acts on two folders or must undo itself). A source root
  that is a symlink is copied as a link. Fifos are recreated with `mknodat`, never opened.
  Sockets and devices are `special` problems. Hard links in a copied tree become separate files.
- `into_itself` compares dev+inode of `into` and every folder above it (by opening `..`), so a
  symlinked or bind-mounted `into` can't hide it.
- A file lands under `.NAME.mars-part-JOB` (created `O_EXCL`, 0600), then data, then metadata,
  then `renameat2(RENAME_NOREPLACE)` to NAME: a final name is always complete. A new folder is
  built under its temp name and renamed once its contents are in; inside it, entries take their
  final names directly. Merging into an existing folder places every file by temp name and
  NOREPLACE. A file whose data, metadata or sync step fails is unlinked at once (under either
  name), so a retry copies it again. A new folder inside a new folder that fails after `mkdirat`
  (listing, stat, sync) is removed with whatever of it got in (`removing::remove_tree`). If a
  removal fails, every new folder around it is held back; the outermost (the job's temp-named
  folder, holding no user file) is removed with its contents at the item's end, and one `failed`
  row names it (saying whether its copy is gone or still there).
- Replace is `Placer::replaced_by` (copy, move, restore; the archive edit uses its two steps
  `swapped` + `Swap::settled`): the new item is first renamed to `.NAME.mars-swap-JOB` in the
  target folder (journaled first), then `renameat2(RENAME_EXCHANGE)` with NAME, so the old file
  only ever sits there, never in a temp or staging tree a cleanup removes. The old file then
  goes to the Trash under the target path (`files::trash::trashed_as`; the place is asked about
  the target path, not the swap name) → `Swapped::Trashed`. A place with no Trash at all
  (`Untrashable::NoTrashHere`) removes it: problem `replaced_for_good` → `InPlace`. Any other
  Trash refusal (a file already inside a Trash, a read-only drive) or failure exchanges back and
  returns the new item to where it came from (a copy's temp, a move's source, a restore's Trash
  or staging): problem `not_replaced` → `NotReplaced`, which callers count as a Skip
  (`copier.skips`): a cross-device move keeps its source, a restore its Trash item. If a swap
  back or return fails, the stranded file is renamed visible beside the target (its own name if
  free, else `NAME 2`; problem `kept_both`, msg says which) or, if even that fails, the problem
  names the hidden path. A failed swap back leaves the new item at NAME: `InPlace` (counted as
  landed). Never delete-then-create.
- A copy or move that replaces many writes their info files ahead, a batch at a time
  (`info_ahead.rs`, from the clash list in scan order), while each old file still is at its
  name; the swap and the move into the Trash stay one file at a time, so the journal and the
  start sweep are as before. A cut leaves at most info files without entries. One written ahead
  is used only if a fresh `usable_trash` names the same Trash and path, and one whose replace never
  happened is removed before the next batch is written. `DeletionDate` is the time the file was written, so a batch older than 2 s
  (slow copies, sleep) is removed and the rest of the job goes one by one. So it does when the
  drive may not hold all that is left to copy (its bytes, and a few blocks and two inodes an item),
  or an info file can't be written, so that a batch never takes the last space of a nearly full
  drive from the files being copied. It takes its size from the `InfoFileRoom` the jobs share, and
  gives that room back once the last of it is used. Each `Work::checkpoint` drops a batch that got
  too old, and any batch before it waits for a Resume or stops at a cancel, so a paused job holds
  no info file; Resume writes the rest ahead again.
- Without EXCHANGE (FUSE, gvfs, exFAT, NFS: EINVAL/ENOSYS/EOPNOTSUPP),
  `Placer::replaced_without_exchange`: the journal first records `replacing` NAME; where the
  place has a Trash, the old NAME goes to the Trash first, then the new one is renamed in
  (NOREPLACE) → `Trashed`; if that rename fails, the old one comes back from the Trash
  (`not_replaced`, or `failed` naming where it sits in the Trash). Only a place with no Trash
  (`NoTrashHere`) renames over (`replaced_for_good`); a refused one is `not_replaced`.
- A job reads one `MountTable` (`Work::with_mount_table`: copy matching, restore targets). A
  replace's Trash (`Work::usable_trash`) always reads a fresh one, so a mount gone since the job
  started never turns a Trash into a delete for good; an unreadable one makes the replace
  `not_replaced`. Tests pin a place with `Work::trashing_into` (a `Drive` whose top doesn't
  exist refuses), a stale table with `Work::with_cached_mounts`, the trash step is watched with
  `Work::calling_at_trash_step`.
- Every job's placer runs `clean_up` at the end however it ends, so a per-item failure never
  leaves a `.NAME.mars-part-JOB` behind. Cancel and every other halt (disk full, read-only)
  remove the temp names this job created and has not placed (tracked per job; never a walk of
  the shared target); finished items stay.
- gvfsd-fuse answers `RENAME_NOREPLACE` with EINVAL/ENOSYS, so only on `fuse.gvfsd-fuse` the
  placer `stat`s the name, then plain-`rename`s when free (a program making that name in between
  loses its file; accepted for gvfs only). Other file systems lacking NOREPLACE get `failed`.

## Clashes and answers

- The scan lists every clash before anything is written. Folders always merge, so a folder
  meeting a folder is never a clash; the files inside it are. One ask per job: phase `asking`
  with `ask {kind: clashes, count}`, answered by `fileops.answer {job, all}` or per row with
  `each`; `on_clash` answers in advance. File vs folder can't be replaced: both are kept.
- The worker builds the rows (MIME table loaded only then) and hands them over with the ask;
  serving keeps them only while the job asks and publishes `fileops.clashes/JOB` only while
  followed. Per-row answers are looked up by the existing entry's path for `exists` rows and by
  the source path for `bad_name` rows (`clash_list::Answers`). An answer for all (`all` or
  `on_clash`) is the same table with every listed row ticked, so a name that appears after the
  scan (or is taken by an earlier item on a case-folding stick) is never overwritten: it keeps
  both with a `kept_both` problem, even under "Replace all".
- The answers go in the journal and stay in `Request.answered`, one `AnsweredScan` per folder or
  archive asked about: each listed item's path, size and time with its answer. A rerun asks
  nothing it was told: an item still as it was gets its answer again; one of the source's kind and
  size is taken for ours and skipped; anything else keeps both. Without an `AnsweredScan` (cut off
  before the answer, a whole-archive extract) it asks, leaving out what looks like our own copy.
- What an answer or a FAT name did is kept too, never guessed: `Request.settled_clashes` (and a
  journal line) says where each source landed when it replaced, was numbered or renamed (inside a new folder:
  noted when that lands). A rerun skips such a file while it is there and finishes such a folder in
  place (`fill_in`). Not listed: plain landings, moves on one device but Extract's (staged again).

## FAT targets

- `Fat::of` reads `fstatfs` of `into` (vfat 0x4d44, exfat 0x2011bab0). exfat-fuse shows as plain
  FUSE and gets no name rules (the kernel driver is the one in use).
- Names with `" * : < > ? \ |`, control characters, or a trailing dot or space are `bad_name`
  clashes found by the scan over the whole source tree. The copy lands them under the proposed
  name with keep-both (a renamed folder never merges), or skips them.
- FAT32 files over 4 GiB - 1: `too_big` problem before the temp file is created; the rest of the
  item goes on, and a cross-device move keeps that file in the source (`left_in_both`).
- A source that is the target (same dev+inode) is a duplicate; a move onto itself is a no-op, and
  one onto another name of the same file in another folder leaves both (`left_in_both`).
- Duplicate names: "NAME 2.ext", 3, ...; `.tar.gz/.xz/.zst/.bz2` stay whole; a leading dot is
  not an extension.  Names stay within 255 bytes, cut at a UTF-8 character
  (`trash::cut_to_fit`); an extension too long goes into the stem.

## Moves

Same device: `renameat2(NOREPLACE)` per top item; a clash with a folder merges child by child.
The scan doesn't walk an item whose `st_dev` is `into`'s (`Measure::TopOnly`: one item, no bytes);
the clash scan still walks where folders merge. If the rename then says `EXDEV`, `moved_across`
walks that item first (`LateWalk`, set only by `every_item`) before it copies: the walk
replaces the top item's one-item count, or adds to it for a child inside a merged folder
(`walked_late`). Undo, restore merges and extract placement never walk late (`LateWalk::Off`):
their progress stays in items.
`EXDEV` (another file system, a bind mount, a Btrfs subvolume) turns that item into copy, then
`Durable` makes it lasting: each written file is fsynced as it is closed, each folder it made or
renamed into is held (dup'd fd) and fsynced at the item's end; past 64 files or folders it
switches to one `syncfs` of the target. Only then is the source removed; a sync error keeps it
(`left_in_both`). The copy records each source entry it landed whole (`Copied`); the removal
walks the source again, unlinks only recorded, unchanged entries, then `rmdir`s folders
(`ENOENT` counts as gone). Anything else stays: entries that arrived or changed during the copy
(`ENOTEMPTY` keeps their folders), skipped clashes, entries with a problem (`metadata`,
`too_big`, a failed file), and entries on another `st_dev` than the item (a mount, a subvolume).
`left_in_both` names the item when something it copied stayed (a top entry replaced during the
copy too) or its top entry was placed but not whole; a skipped, too-big or held-back item
(nothing reached the target) isn't.
- A checked file is renamed (NOREPLACE) to `.NAME.mars-swap-JOB` (`Placer::aside_name`),
  `statx`ed there through an `O_PATH` fd and compared again (inode by identity; type, size,
  mtime), then unlinked or renamed back (taken name: kept both as `NAME 2`; the msg names the
  step that failed). A taken private name keeps the entry; mounts refusing NOREPLACE (NFS,
  sshfs) unlink by name. Its folder is journaled first (unsynced), so the start sweep renames it
  back (see Journal); a power cut can lose that line and leave the file under its private name.
- Matching (`copied::Source::on`): on local file systems, nfs/nfs4/ceph and cifs/smb3 mounted
  `serverino`, an entry is its exact dev+inode and its version is type, size, mtime and ctime
  (ns). Unlinking one name of a hard-linked file changes its ctime, so that name is held open
  (`O_PATH`) across the unlink and the inode's new ctime becomes the expected one for its other
  names. Elsewhere (vfat, exfat, FUSE without `use_ino` such as sshfs and gvfs, cifs
  `noserverino`) inode numbers can change after eviction and ctime isn't real, so an entry is
  its path below the moved item and its version is type, size and mtime. Folders carry only
  their type. By identity, a hard-linked file with a skipped or failed name keeps all its names.
- The removal reads each entry with `statx`; on network, FUSE and gvfs sources with
  `AT_STATX_FORCE_SYNC`, so the kernel's attribute cache can't hide another client's edit  A
  FUSE server's own cache (sshfs keeps about 20 s) is still beyond reach.
- Known risk on path-matched sources: a file replaced during the copy by other bytes of the same
  size and the same mtime (cp -p, rsync -t, tar x; FAT's 2 s mtime makes a quick same-size
  rewrite look the same) is removed, and the target holds the old bytes.
- Cost: one list, reserved from the scan's entry count (or the late walk's) and sorted before
  the removal: 64 B per entry by identity, plus its path by place (~100 B more at 50-byte
  paths); freed with the item.

## Data and metadata

- `FICLONE` first (Btrfs/XFS reflink; fails fast elsewhere), then `copy_file_range` with explicit
  offsets, then pread/pwrite to EOF when copy_file_range says EXDEV/EINVAL/ENOSYS/EOPNOTSUPP or
  returns 0 early (procfs-like sizes lie). Writes loop to the full buffer; bytes count written.
- Holes via `SEEK_DATA`/`SEEK_HOLE` only on local file systems and only when `st_blocks * 512 <
  st_size`; the target is extended with `ftruncate`.
- Removable, FUSE and network targets get `fdatasync` every 256 MiB (so `rate` is the device's
  speed) and one `syncfs` at the end (phase `flushing`).
- Kept: permission bits without setuid/setgid, atime+mtime in ns, `user.*` and
  `system.posix_acl_*` xattrs. Not kept: owner, `security.*`, `trusted.*`. A source that can't
  list or read xattrs (EOPNOTSUPP from gvfsd-fuse, sshfs, NFS without xattrs; ENODATA for one
  removed meanwhile) has none to copy. Failing to set one on the target, EOPNOTSUPP/EPERM, is
  silent off local mounts, a `metadata` problem on local ones. Folders get mode and times last.
- `MountKind` comes from `files::trash::MountTable` (one parser, longest prefix of
  `real_folder`, files/CONTEXT.md "Trash"). It is the one list of file-system kinds (network,
  removable, FUSE, gvfs, virtual); `files::trash::DriveTrash` builds the trash rules on it.

## Restore, purge, empty

- Items come as the trash rows' `trash`, `trash_name`, `device`, `inode`, `born`. Trash names and
  inodes are reused once a trash is emptied, so the item's `Fingerprint::item` (dev, inode, birth
  time) is checked at admission and again right before each item is touched; a mismatch is
  `changed`. `trash` must be a trash the `trash` module would list (`trash::lookup`), so purge
  can't be aimed elsewhere.
- The info file is read again when the job runs; its path rules (drive paths stay under their
  top) are the `trash` module's. A drive item's folder is then resolved from an fd of the top
  (`Folder::beneath`): each part is `openat2(top, path so far, RESOLVE_BENEATH |
  RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV)` (EAGAIN from a racing rename is retried) and a
  missing part is `mkdirat` in the folder before it (default permissions, silently). Relative
  links that stay under the top are followed; an absolute or escaping link, or a part on another
  mount, makes the item stay in the Trash as `linked`. Without openat2 (ENOSYS) every link part
  is refused and each part's `st_dev` must be the top's. A home-trash item's folder is resolved
  normally (links there are the user's own; a link loop is a plain error); a missing folder
  there is made again the same way, silently.
- Each trash a job names is looked up and opened once per job (`OpenTrashes`), so thousands of
  items hold a few fds under the default 1024 soft RLIMIT_NOFILE. A failed open is `gone` for
  ENOENT, else `job::problem_code_of`. Both enter Scanning first (a stuck trash shows a phase).
- The trash name can differ from the original's (`a.txt.2`), so restore places the top item
  itself (NOREPLACE to the original name, EXCHANGE for replace, numbered keep-both) and hands
  the children of a merging folder to the move code. Across devices the item is copied into a
  temp folder beside the target first, then renamed to its name, synced, and only then removed
  from the Trash through the copy's `Copied` record, as a move does: an entry changed since it
  was copied stays (`left_in_both`). The job's temp names are cleaned after every item, placed
  or not. A replace puts the old file in the Trash it came from
  (under the restored item's trash name for a moment, before getting its own).
- An info file goes only after its entry has left `files/`: a skipped or partly merged item
  keeps its row. Emptying also removes info files left without an entry and `directorysizes`, but
  not one dated after 10 s before the job (writers make it first; a server clock may run fast).
- Purge and empty remove the user's own read-only folders inside the Trash too (Go's module
  cache is all 0555): on EACCES a folder owned by the user that lacks `u+rwx` gets it (via
  `/proc/self/fd` of an `O_PATH | O_NOFOLLOW` fd, never a link's target) and the removal is
  retried. Folders of other users stay `denied`. `fileops.delete` doesn't do this.
- Emptying goes trash by trash, each listed and emptied before the next is opened: home, then
  drives, then leftover trashes (FUSE, network, read-only). A leftover trash is first looked up
  in a thread under 2 s; one that doesn't answer is skipped with an `unavailable` problem (in
  the helper), so a dead mount never blocks the home Trash. Totals grow as each trash is listed.
- Restore clashes go through the same clash list and answers as a copy; a top row is named by
  its trash name. Restore, purge and empty leave no undo token; a restart shows an `interrupted`
  row (`continue` refuses it: no trash rows in the journal) and still removes their temp pieces.

## Errors

Per-item failures (`denied`, `gone`, `special`, `too_big`, `failed`, `metadata`) go to
`problems` and the job goes on. ENOSPC/EDQUOT stops the job (`failed`, problem `no_space`), EROFS too
(`read_only`); `Halt::Told` ends it `failed` after a problem of its own. Reruns: `serving/CONTEXT.md`.

## Mode changes (changing_modes.rs)

- Recursive `fileops.permissions` jobs: the rules (own files only, special bits kept, the
  `O_PATH` handle written through `/proc/self/fd/N`) are the `props` module's. No lane.
- Children change before their folder (`TreeVisitor::left`). Each entry's handle is opened by
  name beside the walk's fd and must match the dev+inode the walk saw, else `changed`.
- Undo records path, `Fingerprint`, mode and gid of each changed entry, sent reversed (a folder
  goes back before its contents). Over 100 000 changes the job keeps no undo (memory). Undo sets
  an entry back only while it is the `same_item` (the move rule; chmod always moves ctime).

## Undo

- Every entry a job puts in place under a name of its own is recorded with its
  `util::fingerprint::Fingerprint` as it landed (statx after the final rename): a fresh top item
  once, and inside a merged folder each new entry. Moves record each rename, trash `Trashed`.
- When a job ends its records become one token (`UndoBook`, memory only, 20 newest, 10 min).
  Using it starts an `undo` job with no lane. Move, mode, new-folder and trash undo need
  `same_item` (dev, inode, birth time; a moved file may be edited); copy and new-file undo need
  `unchanged` (size and mtime too), so an edited copy is never trashed. Birth time is there
  because ext4 and tmpfs reuse a just-freed inode number. Trash undo is
  `files::trash::restored`, which checks `same_item` itself.
- What the job made and the undo sends to the Trash goes in the Trash job's batches
  (`putting_aside.rs`): info files written ahead and synced together, each item checked
  `unchanged` once before and again right before its rename. Every other kind of undo item waits
  for the made ones before it, so order is kept; pause and cancel still act between two items.
- Move back is `renameat2(NOREPLACE)` to the recorded path; `EXDEV` goes back through
  `tree_move` (only when it kept its name on arrival). The kernel answers `EXDEV` before it looks at the
  target name, so a taken old name is checked first (`exists`). Only the very folder the move copied
  from (`copied_from`, its `ItemId`, `is_surely`: without a birth time the name counts as taken) takes
  the rest back; names taken in it stay (`exists`). What a retry added to a moved folder goes back with
  that folder, so finding it gone is no problem. A source folder that merged and was removed is
  recorded (`Emptied`, with mode and group) and made again before anything goes back, unless it
  comes back inside one. Copies that can't go to the Trash stay; only the delete-for-good token
  removes them. Undo asks for the Trash through `Work::usable_trash_in` (read once per undo job).
- A Replace answer sends the old file to the Trash (`Swapped::Trashed`); copy and move jobs
  record that as a `Trashed` item. An undo does every other item first and the `Trashed` ones
  last, so the new file is out of the way before the old one is restored; if the new file was
  left as `changed`, the restore meets the taken name (`exists`) and the old one stays in Trash.
  An undo whose folder is gone leaves the item in the Trash too (`failed`, worded so; a Trash
  view restore makes the folder again).
  Restore jobs that replace record nothing.
- `fileops.new_folder` and `new_file` are not jobs: the blocking answer (Threads) returns a
  `commands::Made`; `Serving` keeps its `Undoable::Made` as a standalone token (no job id). A
  folder is rmdir'd only if it is the `same_item` and empty (else `changed`); a file goes
  through the same Trash step as a copy (`unchanged`).
- Tokens carry the job's `window`; `fileops.undo {window}` takes the newest live one
  (`UndoBook::latest_of`); undo jobs' own tokens keep no window for it.
- Manifest (manifest.rs): a copy, duplicate, link or extract job whose target can't take a Trash
  (`MountTable::takes_no_trash_inside`: `NoTrashHere`, or a drive with no Trash whose top the
  user can't write) lists what it made. Before each folder takes its name (under its temp name,
  or still in an extract's staging folder), `Contents::listed` walks it (`util::tree_walk`, same
  device only, never following links) and keeps relative path -> `Fingerprint` per entry
  (`StoredPath`, so any name crosses the helper wire). A job's `Room` holds 20,000 entries and 8
  MiB of them as encoded (JSON of path and print, so a non-UTF-8 name counts at its escaped
  size, `%XX` a byte; a helper line is at most 16 MiB): a folder that would go past it gets
  `Contents::TooMany` and uses none of the room; an item that isn't placed gives its room back.
  Moves have no room and list nothing (their undo never deletes). An entry added once the folder
  has its name is never counted as made.
- Trash and undo go in batches (`trash_batches.rs`, files/CONTEXT.md "Durability"): one
  `checkpoint` per batch; renames, problems and undo items keep source order; a halt removes the
  unmoved items' info files. Its place comes from `Work::usable_trash_in` (`trashing_into`).
- One way to delete what couldn't go to the Trash: `removing::refused_trash` makes the problem
  (`Untrashable::code()`) and, for `no_trash_here` only, records `Undoable::Forever {path,
  removal}`; a plain `no_trash` records nothing. A trash job's refusal records
  `Removal::Whole(print)`. Undo's put-aside of a copy or new file records
  `Removal::AsMade(Manifest)` (the top at `""`, plus the listing for a folder); a folder without
  a listing (`TooMany`, or its place seemed to have a Trash when it landed) is an `unlisted`
  problem instead, and stays. `keep_undo` splits a job's undoables: the Forever ones become a
  plan of their own (the `forever` token; `trashless` = its item count), the rest the usual
  `undo` token, so Ctrl+Z of a trash job never deletes. `no_trash_here` also covers a drive
  whose Trash the user isn't allowed to make (`files/CONTEXT.md`); other failures to make a
  Trash stay `no_trash`.
- A forever plan (`UndoPlan::deletes_for_good`) is kept only with the job's window, is never
  `latest_of`, and `take` gives it only to that same window, once (10 min, like every token).
  The ui asks before spending it.  `Whole` removes the item with `removing::remove_tree` while
  its print is `untouched`, else `changed`. `AsMade` runs `removing::removed_unless_kept` (the
  same fd-relative walk as `remove_tree`, one statx per entry, links never followed) with
  `AsMade` as keeper: only listed entries still as made go (a file `untouched`: dev, inode,
  birth, size, mtime, ctime; a folder the `same_item` and empty once its listed entries are
  gone). Anything unlisted, changed or on another device stays `changed`, not entered; a folder
  that can't be opened or read stays with its error and the walk goes on; a folder holding kept
  entries stays without an extra report. No timestamp ordering is trusted: gvfs sets ctime to
  mtime and keeps source mtimes. Test seams: `Work::trashing_into` (a 0555 drive top),
  `refused_trash`, `as_made` (undo_tests).
- Unit tests never touch the user's Trash: under `cfg(test)` `files::trash::home_trash` is
  `$TMPDIR/mars-test-data-PID/Trash` on the scratch's device; the first use removes the folders
  of ended test processes. `tests::Scratch` drops its entries from it (`forget_trashed_from`, by
  the info file's `Path` under the scratch root) even on an early return or a panic. Integration
  tests get the same from `tests/common/files.rs` (`Tree` sets `XDG_DATA_HOME`).

## Journal (restart)

- Every job (undo jobs too, `Work::for_job`) keeps `$XDG_STATE_HOME/mars/fileops/ID.KIND.jsonl`
  (journal.rs), one JSON value per line. Line 1 (kind, sources, into, window, start,
  `partly_landed`, `prints`) is unsynced, before the job touches anything. Then one line per folder where
  it first makes a temp name (copies, merges, swaps, extract, archive edits, cross-device
  restores, undo copy-backs), fsynced before the name is made (the first such sync also fsyncs
  line 1 and the folder); a cross-device move's source folder line (`aside_folder`) is unsynced.
  Two sets keep repeats out (written, synced), so a folder first written unsynced is still synced
  before a temp name goes in it (F folders: F lines and fdatasyncs). Lines per finished top item
  ride along, synced at most every 2 s once a sync happened; a power cut can lose the last ones,
  which only makes those sources show as `cut_off`; a job with no temp name never fsyncs. The
  file goes when the job ends (a panic or killed helper keeps it); a `retry` then first sweeps
  its folders like the start sweep (`journal::earlier_run_swept`, problems on the row; then a
  `replaced` line if a `replacing` NAME is off stallable mounts, so no later cut names it twice)
  and appends (a torn tail gets a "\n" first), so a later cut still finds every run's folders.
- At start the module reads that folder once (no folder, no work) and the mount table once. The
  id comes from the file name; every first-line field has a default and unparsable lines are
  skipped, so a torn last line, a newer build's line or an older build's whole `ID.json` still
  names its folders. Per journal it removes that id's `.NAME.mars-part-ID` entries in the
  recorded folders and `into` (top level only, no links followed), renames each
  `.NAME.mars-swap-ID` (a replace cut off mid-swap; a cross-device move's source mid-removal)
  back to NAME if free, else to a free `NAME 2` (`kept_both`); an aside within 3 bytes of 255
  may hold a cut name (`placing::may_be_cut`), so it comes back under that name with a
  `cut_off` naming where it went. Only then it deletes the journal (a
  crash mid-sweep repeats it), and shows an `interrupted` row naming the unfinished sources. A
  `replacing` line (synced before a no-EXCHANGE replace trashes NAME; a `replaced` line drops it
  once the new one lands, the Trash refuses, or the old one is back) whose NAME is gone adds
  `cut_off`: the old one is in the Trash (on a stallable mount, "if it is missing"). A journal
  whose first line can't be read takes its kind from the file name and gets a `cut_off` naming
  the journal; only an older build's torn `ID.json` has no kind and no row (its folders are
  still swept). Every kind gets a row; `continue` refuses undo, restore, purge, empty,
  permissions and archive edits (their plan or trash rows are not journaled); `retry` refuses
  every `interrupted` row. Job ids start above the highest journal id still on disk (readable or
  not), so no new job shares a temp-name suffix with a sweep still owed (a piece a finished
  sweep couldn't remove can meet a later suffix).
- Recorded folders on a stallable mount: `serving/CONTEXT.md` "Reruns".
- `continue` reruns (`Job::rerun`) the sources with no `finished` line under the job's id.

## Renaming many (renaming.rs, folder_renames.rs)

The names come from `files/renaming` (its CONTEXT.md has the ordering, temp names and undo).

## Clipboard (clip.rs)

Core only turns paths into clipboard bytes and back. The ui owns the Wayland selection through
Qt (one `QMimeData` offers every type at once; `wl-copy` offers one per run). The offer lives in
the explorer process; the resident shell keeps it after that process leaves (explorer CONTEXT,
"Leaving with a copy").

Formats: GTK file managers and GTK/Qt apps take `x-special/gnome-copied-files`; Qt file managers
read `text/uri-list` and treat `application/x-kde-cutselection` = `1` as a cut; terminals and
editors get plain paths. A paste prefers the copied-files list (it alone carries copy-or-cut
with the names). Plain text pastes as files only when every line is a path (a sentence starting
with `/` never becomes a copy job). Share URIs reuse the explorer's gvfs matching (2 s probe).

## Extract (extracting.rs)

Entries come out of an archive through libarchive in a helper child (files/archive/CONTEXT.md)
into `.NAME.mars-part-JOB` (0700 while it fills) inside `into` (same device, journaled like any
temp), then leave it by the move code: renames with NOREPLACE, the clash scan of
`clashes_on_return`, merge, so an extract has the same clash sheet, keep-both and undo as a
copy. The job thread waits on the child through the core's runtime handle (`Work::runtime`),
checking cancel every 250 ms; cancel SIGKILLs the child. Pause stops placing but not the child's
unpacking. Progress: share of the archive read. A whole archive with several top items lands in
a folder named after it, given the mode `new_folder` gets (0777 less the umask) just before its
rename. An archive whose identity can't be read is `unreadable` (it has no bomb limit to give).

- A single compressed file (`notes.txt.gz`, files/archive/CONTEXT.md, "Single compressed files")
  is a source like an archive, taken whole: its one output lands directly in `into` (never in a
  folder named after it) by the same move code, so a name already there asks or follows
  `on_clash`, and keep-both numbers it. The file is kept.
- An extract is never a helped job (`JobKind::can_run_in_a_job_child`): the job child has no runtime to start the
  archive child and doesn't carry password prompts. Instead, sources on FUSE and network mounts
  are split into archive + entry by an `archives.split` helper call (2 s quiet limit), which
  also returns the archive's identity and size, so the job thread never stats it there.
- Password: first the one the files module keeps for this archive (`files/archive/unlocked.rs`,
  matched by dev, inode, size, mtime), then a `files.archive_password` prompt (job's `window`).

## Compress (compressing.rs)

- A job like a duplicate (no `into`; the sources' folder, which admission requires to be one
  and writable). `bsdtar` writes the zip in a helper child (files/archive/CONTEXT.md,
  "Compress") into `.NAME.zip.mars-part-JOB` beside the items (journaled, cleaned like any
  temp); the zip leaves it by a NOREPLACE rename, numbered when the name is taken, then the
  folder is fsynced (and `syncfs`ed where the mount needs a flush). The undo token is the zip
  (`Placed`, trashed only while unchanged).
- An item the tool left out is `special` when it is a pipe, socket or device, else `failed`.
  Once a zip has landed the job has nothing to rerun (`retry` refuses, as after an archive
  edit): a rerun would only make a numbered second zip.
- Never a helped job, as extract: the job thread waits on the child through the runtime,
  checking cancel every 250 ms; cancel kills the helper, and the tool dies with it. Pause
  doesn't stop the tool (nor extract's). Staging, numbered landing and undo are
  `staging.rs`, shared with extract; the helper call and its answer are `archive_calls.rs`,
  shared with extract and archive edits.

## Archive edits (archive_edits.rs, archive_editing.rs)

- Verbs become `archive_edit` jobs in the admission check (`archive_edits::routed`): copy and
  move into an archive add, trash and delete of entries remove; `fileops.rename` and
  `fileops.new_folder` inside one build the edit directly. Every name in an edit is the
  archive's name as listed before the job (`Edit::touched`). A rename to the entry's own name is
  a no-op if listed, else `gone`.
- The lane is the archive's dev + inode. A new edit joins the job already queued for that
  archive (`Serving::coalesced`) unless the two touch the same name or one lies inside the
  other, or differ in `on_clash` or `window` (the joined job answers clashes and asks in one
  window): those wait for their own rebuild. One rebuild, exchange and token for all.
- Admission doesn't judge the archive's kind: the job's own listing says which tool can rewrite
  it (files/archive/CONTEXT.md, "Edits"), else problem `read_only`.
- The job lists the archive again in a helper (the index may be stale), checks free space
  (archive plus twice what is added; 7z once more the archive for its working copy), makes
  `.NAME.mars-part-JOB` beside the archive (journaled, removed however the job ends), copies the
  added items into `.mars-staged` inside it with the normal copy code, then compares the staged
  tree with the listing: the clash sheet is the copy's. Skip deletes the staged item, keep both
  renames it to a free number, replace leaves it (7z replaces by name; tar gets a remove rule).
- The tools run in a helper child (files/archive/CONTEXT.md, "Edits"). Afterwards the job copies
  mode, times and xattrs of the old file onto the new one, fsyncs it, `renameat2(EXCHANGE)`s it
  in, and checks the file that came out is still the one read (`Fingerprint::unchanged`): if
  not, exchanges back and fails `changed`. The old archive goes to the Trash (`Swap::settled`;
  if the Trash refuses it, the archive is exchanged back and the edit fails with
  `not_replaced`); a failed folder fsync swaps back too. The undo token is the new archive
  (`Placed`, trashed only while unchanged) plus the old one (`Trashed`, restored last).
- A move into an archive sends to the Trash only what went in, and only once the new archive is
  in place (`went_in.rs`). Before staging, every entry of a moving source is recorded by its
  source path with its `Fingerprint`; a clash answered Skip or one that failed drops its source
  path (raw bytes) and everything under it. A staged copy renamed by Keep both (or a
  folder-vs-file Replace) keeps its source path. A source still `untouched` all the way down
  goes whole; otherwise entry by entry: an unchanged entry goes, one changed since is kept
  (`left_in_both`, "it changed after it went in"), one gone or arrived since is no matter. A
  source whose copy hit a problem is `left_in_both`.
- Passwords: the shared unlocked store first, then the job's prompt. A zip edit that only
  removes or renames copies entries raw and needs none. Adding to an encrypted zip, or any
  change to an encrypted 7z (solid blocks are repacked), checks the password by unpacking the
  smallest encrypted entry before the rebuild. The password is kept for the new archive's inode.
- Not built: arriving rows for added entries, moving entries between folders of one archive or
  between archives (both answer `read_only`), edits on FUSE and network mounts, the space ask,
  and offering paths inside archives on the clipboard.
