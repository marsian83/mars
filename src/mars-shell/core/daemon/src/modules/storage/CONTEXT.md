# storage

What is on the disk, and the two warnings about it. So far only the warnings.

## Warnings

**When it looks.** The module has no timer. Power wakes core every 30 s for the battery and says so through `util/beat.rs`; storage
looks at a beat, at most once a minute. A look at the space is one read of the mount table and one `statvfs` for each disk, which
the kernel answers from memory. The drives' health is read 5 minutes after start and then every 6 hours, on a connection to the
system bus that is closed again. udisks answers from what it read last, so this wakes no drive. `storage.look` looks at both now.

**A look can't hold the module up.** The space has 5 s (`space.rs`); while a look is stuck no second one starts, and what it says in the end is dropped as old. The
health has 10 s, connecting included. What can't be read is logged once, by its device and never by its folder's name.

**Which disks** (`disks.rs`)
- A disk is what the mount table names as its source, so btrfs subvolumes and bind mounts are one; a ZFS pool is one too.
- It goes by its file system's UUID, as `/dev/sda` and `/dev/sdb` can swap between two starts. Without one (ZFS, some btrfs
  over several drives), by its source.
- Left out: read-only ones (full by nature: installer sticks, discs, squashfs), network places, FUSE, Windows partitions, the
  start-up partition, a system that lives in memory (the live ISO). Also, unless the system or home is on it: drives that
  can be pulled out (USB, SD cards), disk images (loop), and what is mounted on demand, as a look would keep it mounted.
- A disk mounted below a network or FUSE place is left out, as reaching it can hang.
- The system's and home's disks are both watched when they differ, and the note names the one that is full.

**Nearly full** (`nearly_full.rs`)
- The limit is 5 % of the disk, at least 2 GB and at most 10 GB, and never over a tenth of a small disk.
- Told again when what is left has halved, down to 250 MB. Below that nothing new would be said.
- It ends, and its note goes, at one and a half times the limit, so a disk that hovers at the limit is told of once.
- Under 1 GB the note is critical: it shows in quiet times and stays. A disk's own name is not said on a shared screen.
- The free space is what a person can use (`f_bavail`), without what ext4 keeps for root.
- When its disk is unmounted the note goes and counts as dismissed, so mounting it again says nothing.
- A click goes where that disk gets room: the Trash when home is on it, the Store's installed apps for a system disk of its own (the
  Trash is on home's disk and frees nothing there), the disk itself in Files for any other.

**Failing** (`smart.rs` reads, `failing.rs` decides)
- One of: the drive's own critical warning (NVMe) or failing verdict (SATA), spare room at or under its limit, more bad places
  than at the last look. Errors it had when first seen only set the count.
- More bad places alone say "may be failing"; the other two say "is failing", and keep saying it while the drive is remembered. A SATA drive
  counts places it replaced in time too, so the note doesn't claim that something couldn't be read.
- Never for heat, wear or hours. NVMe lists heat among its critical warnings; it is left out, as a hot laptop is not a failing drive.
- A spare limit of 0 or 100, or 100 % spare left, is a drive that fills the field in wrong: it says nothing.
- A SATA drive's bad places are -1 when unknown, and can go down when it repairs them.
- Told once for each reason, and weekly while it lasts.
- Drives that share an id, or have none, go by their path in udisks: two drives with one memory would read as rising errors.

**Starting udisks** (`starting.rs`, one condition). udisks runs on demand and no part of the session is sure to need it, so a look
starts it when it isn't running, the machine has an NVMe or SATA drive, core has run for 5 minutes, nobody could read the drives for 24
hours, it wasn't tried in the last 24 hours, and the battery isn't low or below the level where Mars saves power. It then stays
running. One that runs is read on any machine, as a USB case can hold a SATA drive.

**Put back after a start.** Notifications keep no history over a restart of core. So a note that nobody dismissed goes back into the panel
once each time core starts, if it is still true at that look: no pop-up and no sound (`no_toast`), as it was seen before. `notify` tells `storage.note_closed` when a note goes, with its `answer` when that was a click.

**Remembered** in `$XDG_STATE_HOME/mars/storage-warnings.json`, only for the user (0600), as it has the drives' serial numbers. They
go in no log line either. For each disk the free space when told and whether it was dismissed; for each drive its error count,
the reasons told, when, and when it was last seen. A healthy drive is forgotten after 30 days. On a full disk the save can fail: it is
tried again at each look.

## Tests

`MARS_STORAGE_SETTLED` skips the 5 minutes before udisks may be started. `MARS_STORAGE_SPACE` names a file of `SOURCE TOTAL FREE` lines that is read instead of asking the kernel. The mount table, the
block devices and the UUIDs are read under `MARS_SYSROOT`. `tests/storage.rs` runs a whole core with a made-up udisks; one of its
tests waits for power's real 30 s, as nothing else shows that the wiring works.
