# storage

What fills the disk (Settings > Storage), removing what is safe to remove, and the two warnings about it.

## The count

**Who counts.** A helper process of core (`counting.rs`, `telling.rs`), started when the page opens and killed when it closes. It
can't hold core's loop up, and its memory is gone with it. Core (`page.rs`) only
passes on what it says, four times a second. A report asks which rows are finished before it reads their sizes, never after.

**The count somebody waits for** has its scope among the apps and ends when it is whole. A second helper then follows, in the
background slice, where builds and other programs come first.

**Kept true while it is open.** The second helper stays until the page closes. It looks at the free space every 5 s and counts again once 200 MB
moved, after a rest of ten times what the last count took (2 minutes at most). Core shows such a count only when it is whole, so the numbers never step back.

**One walk, one owner.** `places.rs` is a table: a folder, the row it belongs to, the programs that use it. `owners.rs` makes a tree of
it, and each file belongs to the nearest folder of the table above it. A folder named twice belongs to the line that comes first. So no
two rows count the same file, and a folder is read once. `util/shared_walk.rs` is the walk: several threads, one shared list of
folders, the newest first, so that the list stays short.

**As many reads at once as help.** The count hardly computes, it waits for the disk: on a busy SSD one small read takes milliseconds. So the count
somebody waits for has 16 threads. The one that follows has 4, or one while programs wait for the
processor (`/proc/pressure/cpu` over 20 % in the last 10 seconds). Either has one on a disk that turns (`queue/rotational`) or while a Steam game runs. It looks again four times a second, for a game every 5 seconds.
Only the count of an opened page or of Try Again is waited for. When a whole count shows already, the next one goes slowly; when the Trash changes
during a waited-for count, that one goes on and a slow one follows.

**What is read.** Home, the system's logs, crash reports and temporary folders, pacman's downloads, Steam's libraries: what is on
home's disk only. `/usr` isn't read; packages say their size themselves. Other btrfs subvolumes of the same disk are, `.snapshots` never.

**Somebody else's files** (root's, after a `sudo npm`) count in a row but are never called safe there. The remover may still take them, as the folder is the
user's, so the page says less than what goes, never more.

**Files with several names** (`slots.rs`) count once, for the first row in the table's order that stays when things are removed. A
safe row counts such a file as safe only when all its names are inside it: Bun and pnpm link their downloads into projects, and removing the
downloads then frees nothing.

**The rows always add up** (`fitted.rs`). What nobody could read is the rest (`rest`): undo points, Docker, locked folders. On btrfs the sum can be
too big, as files say their size before compression and copies share data. Then the rows that compress shrink by one factor. If that
needs less than a third, all rows shrink. When the sum isn't too big nothing shows how much was compressed, so on btrfs removing something can free
less than its size (`may_free_less`). The Explorer shows the size before that. What ext4 keeps back is a row of its own.

**Mars or Apps** (`packages.rs`). Mars is its own packages (`mars_pacman::OwnPackages`), the kernels, and all they need. The rest are apps.

**Nothing moves while it counts** (`row_order.rs`). The order of the rows is set when the page opens: what was biggest at the last count, or the
table's order at a first one, with the rows whose folder has something in it. Core reads the last count itself, so rows and numbers show before the helper has said
anything. While it counts, rows change their numbers and never their place. The first whole count sorts once and brings what only
the end knows (old builds, projects at a first count, what is worth a look). A swap file nothing uses waits for that sort even when the last count
saw it, as the page says it can be deleted. Later ones on an open page keep the order: a row
with nothing left goes, a new one comes last. The page (`StorageFacts.qml`) puts a new order off while the pointer or the keyboard is on a row, and while
it is scrolled down past the first one, as what the person reads would move; a row that is gone stands there empty until then. Why a row can't go, or
not all of it, is said once the count is whole, so no line grows or shrinks on the way.
What grew stands above the rows, so whether it is told is settled at the opening too, from the free space and the last counts. Which rows grew comes with the whole count, against the same earlier one; when that count no longer finds the growth, the line goes with the sort.

## What is safe

Three things, all needed: the table names the folder, what is in it can be made or fetched again, and nothing that uses it runs. A place that
is a link is left out, so what it points to stays where it really is. A test holds the table against browser profiles, Proton's folders and
`~/.cache` itself.

**An old build** (`projects.rs`, `finding.rs`) needs all of these:
- what stands beside it says how to make it again: `target` with Cargo.toml and a tagged CACHEDIR.TAG inside, `node_modules` with package.json and a
  lock file, `.venv` with a lock file and no `var` folder in it, where Flask apps keep their data. A requirements.txt or pyproject.toml isn't enough: people add
  packages by hand, and versions left open come back as others. Any other tagged folder in a
  git project only with what Cargo leaves in it, or under the name of a known tool's cache: people tag folders by hand too, to keep them out of
  backups. A Meson folder isn't one, as it alone knows the options it was set up with, nor a `target` with Criterion's saved measurements
- no repository inside it: people edit in those
- no repository above it, the nearest or any other, tracks something in it
- nothing in the project or in the build changed for 30 days, nor the list, HEAD or log of the project's repositories. A repository inside
  another is part of the outer project. One above the project (a home kept in git) is only asked what it tracks
- none of its programs was read for 30 days, so nobody ran one, however it is started. The disk notes that itself (`atime`). A search
  through the whole folder reads everything, also what no program needs to run (`.md`, `.o` and the like): reads up to such a search say
  nothing. A search also hides an earlier run, so the build is kept for eight days after one: a program run every week has shown itself
  again by then. A disk mounted with `noatime`, as Mars's own installer does it, notes nothing. The next rule is then all there is, so Remove asks
  first and names every project that would lose its build (`asked_names`, made from the very list the removal gets; two of one name show their path). The yes carries what was asked about (`asked_about`), and core refuses it once that changed. What the question left out as in use is never handed to the removal. It goes by the disk each build is on. The count itself reads only the tag
  file, which is left out
- nothing starts a program from the project (`relied_on.rs`). A program you built and use every day changes no file, so its age says
  nothing. Commands, services, app entries, shell settings, Jupyter kernels, the settings of a few editors and assistants, git, ssh and linked node packages are searched for the project's path; a link counts
  with where it leads and with the text it leads to, as settings are often links into a folder of dotfiles. A user's
  crontab can't be read and isn't
- everything in the project and the build could be read, and nothing in the build belongs to somebody else: what is left after root's files
  stayed would look like a whole build to its tool
- no program of the user works in the project, has a file of it open, runs from it or was started with its `.venv` switched on (`VIRTUAL_ENV`; the shell that switched it on doesn't show it itself), and no container runs if the project has files for one

**No git is started** (`repository.rs`). The settings of a repository can name commands, and a project somebody unpacked is a stranger's. Git's list
of files is read here instead, versions 2 to 4, with every length checked. A split or sparse list, SHA-256, settings that may move the
files elsewhere, or anything that isn't a plain file: can't say, so kept. Each list is read once for all builds below it.

**Nothing far away is touched** (`SameDisk::real_path`). Links are followed one step at a time and each step is looked up in the mount table first, so a
link to a network drive that is gone can't hold the count up.

**Downloads that projects link into** (`projects_link_into`) are no downloads but the packages themselves: pnpm's `store/VERSION/links` (every global
tool since pnpm 11, projects when asked), Bun's `install/cache/links`, uv with `link-mode = "symlink"` in its settings or with `UV_LINK_MODE` in the environment or a shell's settings. The whole folder is then
a coding tool and never safe. Not seen: a setting in one project's own file (uv), and `bun install --backend symlink`.

**More than a cache.** `ccache` with its settings in it (`ccache.conf`) and `go-build` with inputs that fuzzing found (`fuzz`) are never safe. The folders of
yay and paru aren't in the table: they hold changes people made to build files, and yay's list of what to look at for updates.

**In use** (`in_use.rs`). A program goes by its name in `/proc`, the first word of it (npm puts its arguments there) and its file (node calls itself
MainThread); for node and Python the script they run counts as well, as pnpm shows only as node. At the end of a count also by what it
has open, mapped, was started with (a full path in its command line) or works in. Only this user's programs count, as the
folders of others can't be seen. If `/proc` can't be read, everything is in use.

## What grew

`last_counts.rs` keeps the newest count and one for each age (an hour, a day, a week, a month, three months) in
`$XDG_STATE_HOME/mars/storage-count.json`: ids of rows, sizes and how many things, no name of a folder or a game. Growth is told from 2 % of the disk or 5 GB,
whichever is less, but never under 1 GB, for the shortest time that explains it.

## The drive

`drive.rs` reads it when the page opens, not while it is open. From a mount it follows the layers below (LUKS, LVM, RAID) down to the partitions home is on.

**Its parts** are told only when Windows is on the same drive: that is when people ask where the rest of their disk went. A partition with
NTFS alone says nothing, as people keep files on those; it takes one that only Windows makes (reserved, recovery, BitLocker). What a partition is
for comes from udev's records (`/run/udev/data`), which need no rights: its type first, then its file system. A partition the system
or home is on is Mars, swap too. Several of a kind are one, and a gigabyte or more in no partition is unused. Home on two drives: no parts. btrfs names all its drives in `/sys/fs/btrfs`.

**Its health** is what udisks says now, judged with what the warnings remember, so the page and the notes never disagree. The page doesn't start udisks and
saves nothing. Of several drives the worst is told.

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
- A click goes where that disk gets room: Settings > Storage when home is on it, the Store's installed apps for a system disk of its own (the
  page is about home's disk and frees nothing there), the disk itself in Files for any other.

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

## Removing (`removing.rs` in core, `taking.rs` in a helper process)

The count tells core which folders it saw (`counting/removable.rs`: path, device, inode, birth time). `storage.remove` gives a helper the row and that
list, and the helper believes neither:

1. It works the rule out again (`Candidate::worked_out_again`): the table for fixed folders, a walk of just those projects for old builds. A folder
   must be in both, still be the same one, and hold no folder that belongs to another row, such as a Videos folder somebody put in there.
2. It looks for programs that use it, by name, open files, mapped files and full paths they were started with. If `/proc` can't be read within 10 s (a program stuck on a dead
   network drive can hold that up), everything is in use. The helper leaves itself out, as it has the folders open.
3. Then one folder at a time, so an interruption leaves at most one out of its place. It writes down what it is about to rename
   (`$XDG_STATE_HOME/mars/storage/set-aside.json`, 0600), then renames it to `.mars-removing-INODE` beside itself. A program that starts now makes a
   fresh folder and never sees half of one.
4. It looks for programs again. If one started, the folder gets its name back. If that program already made a fresh one, the old one
   goes: only a program that had it open could still reach it.
5. It deletes through the open folder (`deleting.rs`), one name at a time, with `openat2`: no link, no mount (a bind mount has the same
   device number) and no other device is entered. The user's own locked folders are unlocked first, as Go's downloads are. The file that says what the
   folder is (`CACHEDIR.TAG`, `pyvenv.cfg`) goes last, so half of one is still known for what it is.
6. What stayed gets its old name back, so it is counted where it belongs. The record keeps only what is still set aside.

A record that can't be written (a full disk), or a folder that can't be renamed (a mount of its own), means it is emptied in place, after the same
checks. What a power cut left is known by the record, never by its name, and goes at the next Remove unless a program has it open. It is compared by
inode and birth time: btrfs can give the disk another device number after a restart. A core that only observes (the
rig, a dev core) refuses to remove anything, as it reads the real home.

The page takes the row away at once only when everything went (`took_everything`), else it waits for the new count.

**App downloads** (`app_downloads.rs`, `counting/app_downloads.rs`) are root's. `pkexec store-helper clear-downloads` removes them, with nothing from us in the
call: the helper works out by itself what can go (DOWNLOADS in its text), and the count uses the same rule to say how much that is. It is what every update ends with:
of an installed package the version in use, the one before it and the two newest stay, as they are the way back after a bad update, and the rest goes. "The one before it" matters when an update downloaded a newer version and then failed. "A repository still offers it" is
no reason to delete one: the lists are as old as the last update, and the next update may be the bad one. Nothing goes while a job of the Store (seen by its
scope) or pacman runs, or while a cut-off one waits for its repair, which installs from these files. A lock without a pacman is either held by
a program with another name or left by a cut-off one. Only root can tell, so the page says both (`locked`). The two rules must change
together: `to_spare` here, `swept` there. Waiting for the password doesn't hold up a count.

Counting stops while something is removed, and starts again after. The Trash is emptied by `fileops`; `trash_news` then asks for new numbers, for a closed page when it opens again.

## Tests

`MARS_STORAGE_SETTLED` skips the 5 minutes before udisks may be started. `MARS_STORAGE_SPACE` names a file of `SOURCE TOTAL FREE` lines that is read instead of asking the kernel. The mount table, the
block devices and the UUIDs are read under `MARS_SYSROOT`. `tests/storage.rs` runs a whole core with a made-up udisks; one of its
tests waits for power's real 30 s, as nothing else shows that the wiring works.
