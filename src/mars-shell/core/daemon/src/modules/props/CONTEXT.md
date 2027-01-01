# props: details, folder size, permissions

Interface: INTERFACE.md 3.1r. Names of users and groups come from `util::accounts` (passwd and
group files read per call; ids only in other NSS sources show as numbers).

## Size walk

- One state topic per set of paths (`props.size/PATHS`, wire paths NUL-joined in one segment; an
  empty part means the next one is a path that isn't UTF-8). A
  blocking thread walks and bumps atomic counters; an async task beside it publishes every
  250 ms and once at the end. `stalled` is "no new entry for 5 s", measured by that task, so a
  walk stuck in a syscall still reports it.
- Walked by `util::tree_walk` (fd-relative, `O_NOFOLLOW`, each opened folder checked against
  the stat that named it, other devices never entered). A link counts as itself. Other devices
  are counted in `other_mounts`. Hard links count once by (dev, ino) across all roots, only
  when `st_nlink > 1`. Folders deeper than 256 count as unreadable. `bytes` is `st_size` of
  non-folders; `on_disk` is `st_blocks * 512` of everything, folders included.
- Dropping the last follower stops the walk (the files search pattern: `StopOnDrop`). A walk
  that finished is kept 30 s after the last follower leaves, so reopening doesn't walk again.
- `props.folder_size/PATH` uses the same walk for rows on screen: 70 ms settle, two at once (the
  permit moves into the blocking closure, since aborting its task doesn't end the walk). Sizes are
  kept 5 min and always measured again, as a folder's mtime says nothing about files deep inside.
  What lies on another device (a btrfs subvolume too) makes the size `partial`.
- Mounts that may hang are skipped by name before the stat (`TreeVisitor::avoids`), as a stat of a
  dead FUSE mount's top never returns. Only Properties opened on a network or FUSE mount itself
  can still block; `stalled` tells the ui.

## Permissions

- A path is changed through an `O_PATH|O_NOFOLLOW` handle and `/proc/self/fd/N`, since Linux
  cannot `fchmod` an `O_PATH` fd. Ownership and type are read from that same handle, so a link
  swapped in later is never followed.
- Only the caller's own files (`denied` for the whole call otherwise). Special bits are read
  from the file and written back unchanged (chown clears setuid/setgid in the kernel, so the
  mode is always written after a group change).
- The ui never reads or builds mode bits. `access.rs` turns a mode into each class's level
  (`write|read|write_only|none`) and a level back into bits; `request.rs` derives every new
  mode from a level (`set`, `recursive`) or `runnable`, so the rules for folders (execute
  follows read) and for "Allow running as a program" (owner always, others where they read)
  live and are tested only here. `recursive` keeps running on files that already ran (any
  execute bit), by that same rule, so applying a folder's access never strips programs.
- `props.permissions` changes only the named items. A folder's contents change as a
  `fileops.permissions` job (fileops/changing_modes.rs), which uses `permissions::Handle`,
  `roots`, `changed` and `Request` from here, so both apply the same rules. Undo exists only
  for that job (a fileops token); a direct change has none.
