# mars-cleanup

The one program that deletes what other programs leave behind. Producers only write; a daily user
timer runs this at idle priority (`$MARS_PREFIX/share/mars/cleanup.toml`, per-machine overrides in
settings.toml `[cleanup.<name>]`). Two kinds of job share one name space, one override table and
the same summary line:

- `[[job]]` brings a cache folder back within its limits (size, count, age since last use).
- `[[unused_file]]` deletes one file in `$XDG_STATE_HOME` once its owner has marked it unused for
  `max_age_days` (the only key an override may change). The owner keeps a marker file beside it,
  made when the file goes unused and removed when it is used again (the depth model: core's depth
  module). Without the marker nothing is deleted.
  - Why not a `[[job]]` with an age limit: the file's own times say nothing about whether its
    owner still wants it. A model unused for weeks is still needed the moment its feature is on,
    and only the owner knows that. Why config and not code: the program stays ignorant of who
    owns what, and the next model is one more table.
  - The file goes first, the marker last: a crash between them leaves a marker with nothing to
    delete, which the next run removes; never a model whose marker is gone, which nothing would
    delete.
  - Right before the file is deleted the marker is looked up again. Gone (switched on) or replaced
    (switched on and off again) keeps the file. A `.part` download or any other neighbour is the
    owner's business.
  - That re-check alone leaves a window: the owner can switch on between it and the unlink, see
    the file still there and start using it. An optional `lock` names a file beside them that
    both sides `flock` (std `File::try_lock` here): cleanup holds it across the re-check and both
    unlinks, the owner across its marker removal and its look at the file. Held elsewhere, the
    job keeps everything this run without failing. The lock file is never deleted: unlinking a
    file someone holds a lock on lets the next opener lock a new inode beside them. It is opened
    without following a symlink (created exclusively, or checked against its own lstat).
  - The marker's age is its mtime alone, "unused since" being when the owner made it. Its atime
    is ignored: a reader that bumps it every day would otherwise postpone the delete forever.
    The file's own last use (later of atime and mtime) still counts for the grace hour, in a dry
    run too, so `--dry-run` names what a run would delete; only a lock held at that moment can
    differ, since a dry run never takes it.
  - The file or marker as a symlink (or anything but a plain file) is never followed or removed:
    such a file keeps its marker, and such a marker counts as none.
  - The timer runs daily, so a one-day limit deletes the file 24 to 48 hours after it went
    unused.

- Each kind names its own root in one place, `JobKind::run`: `$XDG_CACHE_HOME` for `[[job]]`,
  `$XDG_STATE_HOME` for `[[unused_file]]`. A job's folder must be relative to that root, with no
  `..`: that check is the boundary that keeps a bad config line from deleting anything outside
  them. An unused file's names (file, marker, lock) are single file names inside that folder,
  all different. The job's own folder must be a real folder (a symlink there is an error, not
  followed); the path above it is taken as the user set it up.
- Last used is the later of atime and mtime. `/` is mounted relatime, so a read moves atime at
  most once a day, and producers mark a reuse by touching either time. mtime alone would evict a
  thumbnail shown every day; atime alone would evict everything on a noatime mount.
- Sizes are allocated blocks (`st_blocks` x 512), not lengths: the limits are about disk space,
  and a folder of small files takes several times its total length.
- A file used within the grace hour is never removed (a file still being written, one a producer
  just handed out), but it still counts, so a job can end a run over its limits.
- Right before each delete the file is looked up again and kept if it was used or replaced since
  the survey. Paths are unlinked by path, not through folder descriptors, so a process of the
  same user swapping a sub-folder for a symlink mid-run could redirect a delete; accepted, since
  only the user's own processes can do that.
- A sub-folder that can't be read fails the job but not the run: the rest is still pruned, and
  leaving it out only undercounts, which deletes less, never more.
- Only folders this run emptied are removed, compared against the mtime seen in the survey (the
  run's own deletes bump it). An empty folder a producer made stays.
- A broken settings.toml stops the whole run instead of running the defaults: an override may
  have raised a limit, and the defaults would delete what the user chose to keep. An override
  naming no job only warns: a renamed job must not fail the timer every day.
