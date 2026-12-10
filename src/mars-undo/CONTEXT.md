# mars-undo

Undo the last update. Before every system upgrade a snapshot of the system is kept with the
boot image it ran on, and the updated system then has three tries to start. If it fails three
times, systemd-boot starts "Undo the update of <date>" by itself and the snapshot becomes the
system again, with the kernel it was running. Update History (Settings > About) can also undo
every update since an older undo point (`undo-to`).

## Disk it expects (the installer's layout)

- LUKS2 opened as `/dev/mapper/root` by `sd-encrypt` (`rd.luks.name=<uuid>=root`).
- Btrfs, every subvolume at the top level: `@` (/), `@snapshots` (/.snapshots, snapper's
  `root` config, flat rather than nested in `@`), `@boot-state` (/var/lib/mars-boot), `@home`,
  `@log`, `@cache`, `@swap`. Only `@` is ever swapped.
- The ESP at `/efi` (automount). systemd-boot; the UKI at `EFI/mars/mars.efi` (mkinitcpio
  `default_uki`), signed by sbctl's post hook. Kept outside `EFI/Linux` so nothing is listed
  by itself.
- Boot entries are Type #1 files in `loader/entries` naming a UKI with `uki`:
  `mars.conf` (sort-key `mars-1`) and, while an undo point N exists, `mars-undo-N.conf`
  (sort-key `mars-2-undo`, `EFI/mars/undo-N.efi`). No `default` in `loader.conf`: systemd-boot
  takes the first entry and sorts one that is out of tries last, so the undo entry comes first
  exactly when the updated one has used its tries. A default set with `D` in the menu or
  `bootctl set-default` (`LoaderEntryDefault`) would start the main entry even out of tries, so
  arming and `undo-to` clear it and log that they did; the initrd can't (no bootctl there), so a
  default set after that still wins between a swap and `after`. `LoaderEntryPreferred` (`d`)
  skips entries out of tries and needs nothing. Under Secure Boot the UKI's own command line
  wins, so an entry file chooses only between signed images.
- mkinitcpio `HOOKS` has `mars-undo` after `sd-encrypt`.

## Files

- `@boot-state/images/N.efi`: the image undo point N ran on, kept for every point snapper still has,
  a hard link of `images/by-sum/SHA256.efi` (the sum as `prepare` read it from the ESP), so points
  of updates that didn't rebuild the image share one file (about 50 MB). With sbctl's keys on the
  machine (`/etc/sbctl/sbctl.conf`'s `keydir`, Mars's on `@boot-state/sbctl`) the stored file is
  signed in place (`sbctl sign -o` to `SUM.efi.signing`, the points linked to that, then renamed
  over it) and gets its signed sum as a second name, so a `mars.efi` an undo put back is found
  stored, not copied again. `prune_points` drops the images, changes and points of the snapshots
  snapper dropped, and every stored name (a half-signed one too) whose inode no point holds.
- `/usr/lib/systemd/boot/efi/systemd-bootx64.efi.signed`: systemd-boot signed with sbctl's keys,
  which `bootctl update` installs. It is in `@`, so an undo to before the keys were made takes it
  back; `after` signs it again (beside, then renamed) when the keys are there and it isn't signed.
- `@boot-state/points/N.changes`: what point N's transaction changes, from `targets` and one
  `pacman -Q`: `NAME<TAB>OLD` per package it writes (`-` when not installed), `-NAME` per removal.
- `@boot-state/points/N.to`: only for a point "Before you undid it": the point its undo went to.
- `@boot-state/history.json` (mode 644, the session reads it: `/.snapshots` is root's alone): Update
  History, `{"updated", "points": [{"n", "when", "kind", "changes", "kernel"[, "to"]}], "undoing"}`,
  written whole by `prepare`, `arm`, `after`, `undo-to`, every take-back and `uninstall` (no points
  when it keeps the state), under a flock of `/var/lib/mars-boot`. Times are Unix seconds; `updated`
  is the last finished transaction's (`finished` holds a time only when `arm` wrote it; `cut-off`
  when a cut-off was noted or a mark taken away). Points are newest first, only those stamped
  `undo-to` with an image and, under Secure Boot with this machine's keys, only those whose image
  they signed. `kind` is `update`/`install`/`remove` by what the transaction did, `undid` (with
  `to`) for a point Before you undid it; `kernel` is the image's `.uname` or null. `undoing` is
  `{"n", "before"}` while an undo is armed and not done, else null; B is left out while it is arming
  or armed. Values are checked against their shapes, so only the tab is escaped.
- `@boot-state/undoing`: `N B BOOT CLEANUP STATE ENTRY DEFAULT ID NEWEST`, tab-separated (`-`
  for none), by `undo-to`: B the point Before you undid it, BOOT the boot id it was armed in,
  CLEANUP N's cleanup before, STATE `arming` until N's entry is written, then `armed`, `done` once
  `after` finished all but removing it; ENTRY the undo entry's point the ESP had and DEFAULT the
  default entry it cleared (a take-back puts both back), ID the arming time (ns), NEWEST the
  newest point then (B aside): ENTRY comes back only while it still is, never when `-`.
- `@boot-state/swapped-from`: `N<TAB>UUID`, the point the initrd last swapped in (written before
  `undone`), removed by every `prepare`. `@`'s parent UUID stays N's through later updates.
- `@boot-state/cut-off.when`: the cut-off update's time (`started`'s, when the mark is made),
  for the notice: a later prepare rewrites `started`. Goes with the mark.
- `@boot-state/points/N`: `UUID<TAB>ISO date[<TAB>undo-to C]`, the UUID of `@snapshots/N/snapshot`
  as taken. The initrd checks it, so a snapshot snapper dropped, or a later one under a reused
  number, is never restored. The third field, the contract stamp, says an undo to N can be finished
  under undo-to contract C by its image's initrd and its snapshot's `after` (the point's own
  mars-undo, never the running one): `prepare` writes the smaller of its own `undo_to` and the
  image's (initcpio-install marks the initrd with `usr/lib/mars-undo/undo-to-C`, seen in `lsinitcpio
  -l`), none when that is 0. Contract 1 is what this script's initrd and `after` do for `undo-to`.
  Readers take the date with `read -r uuid when _`.
- `@boot-state/undone.new` / `undone`: `N<TAB>UUID<TAB>@undone-NAME<TAB>ISO date`, written by
  the initrd around the swap; `after` adds `<TAB>unmarked` once it has dropped the cut-off
  mark, and renames `undone` to `undone-handled` when it is done.
- `@boot-state/undo-missing`: `N<TAB>reason`, the undo entry was started but its snapshot was
  gone or not the recorded one.
- `@boot-state/held`: `NAME<TAB>VERSION` per line (mode 644, the session reads it): the packages
  the undone update brought, VERSION the undone one. Written by `after` before `undone-notice`,
  replaced by a later undo, shortened by `held-release`; absent when nothing is held.
- `/etc/pacman.d/mars-undo-held.conf` (in `@`): `[options]` and `IgnorePkg = NAMES` for the held
  packages that are installed. Mars's `/etc/pacman.conf` includes it (`root/etc/mars/repos` makes
  it empty when missing: pacman refuses an `Include` of a missing file, so `uninstall` empties
  it rather than deleting it).
- `@boot-state/undone-notice` (mode 644): `{"updated": "<ISO date of the undone update>",
  "snapshot": N, "kept": "@undone-...", "waiting": N}`, `waiting` the held packages the restored
  system has installed. After an `undo-to` it adds `"kind": "undid"`, `"count"` (updates undone:
  the points from N up to B, less undid points and those they had undone already), `"before": B`
  and `"redo": true` when N was itself a point Before you undid it. An undo armed that didn't
  happen writes `"kind": "not-undone"`, `"before": B` and a `kept` of `not-undone-B-ID`, one per
  arming. mars-core's `undone` module posts it once per `kept` (read at start and on change,
  remembered in the user's state); `held` is written before it.

## The boot partition

vfat has no atomic rename. Every write there goes to `NAME.new`, is fsynced, the old file is
removed, the new one renamed, and the file and then the whole partition (`sync -f`) are
flushed. A UKI is never written over in place. Only the main entry is ever renamed; an entry
file found empty (a rename a power cut caught) is written again from what it always holds
(`title Mars Linux`, `sort-key mars-1`, `uki /EFI/mars/mars.efi`). An empty undo entry is
refused. The partition is only sure to hold two images: the main one and one undo image.

## The steps (`mars-undo` subcommands)

- `prepare`: pacman PreTransaction on any Install, Upgrade or Remove (`00-mars-undo-prepare.hook`,
  never AbortOnFail: nothing it does may stop an update, the one that makes room included; each step
  is checked by hand, not by `set -e`). It runs once pacman has downloaded. First an undo armed by
  `undo-to` is taken back under undo-to's lock (it would undo this change too), with the not-undone
  notice, and `swapped-from` goes. One whose one-shot can't be cleared is said and stays armed for
  `after` at the next start, which keeps the update (its entry goes now), with ENTRY `-` (written
  only while the record is the same arming). No undo point while the main entry still has a counter (the running system is unproven: the point stays the last good
  one, and `unproven-update` tells `arm` to count again even if the boot was blessed meanwhile),
  while a cut-off isn't finished (the mark is there: the snapshot would hold half-written packages),
  without snapper (no hook `Depends`: an unmet one would stop every transaction), when the disk
  isn't the installer's layout (`findmnt`), or when the running UKI's initrd has no
  `mars-undo-initrd.service`. These skips, and a failed point (a full boot partition), drop the undo
  entries and give their snapshots to the `number` cleanup, or a full partition would pin one more
  each update. Otherwise, in order: older undo entries and images go (entry first), so room for two
  images always takes the new one; snapper single snapshot N, no cleanup algorithm; `images/N.efi`,
  `points/N.changes`, `points/N` with its stamp, `watching`; `undo-N.efi`; the entry last. Other
  "before update" / "before undo" snapshots without a cleanup go back to `number`; the main entry
  becomes `mars+3.conf` at once (PostTransaction hooks only run after a successful commit);
  snapper's `number` cleanup runs (its timer may be off) and `prune_points`; `history.json` last,
  with `finished` still the last transaction's. No point for the transaction that removes
  `mars-undo` (`-mars-undo` in its targets): its `arm` never runs.
- `arm`: PostTransaction (`zzz-mars-undo-arm.hook`). Ctrl-C stops only the hook running then
  (mkinitcpio writing `mars.efi`, say); pacman runs the rest, `arm` too, and logs the transaction
  completed. So `arm` checks `mars.efi` is whole (every PE section and the signature inside the
  file: headers only, as vfat's 2 s times can't tell what this transaction wrote) and that its
  `.uname` kernel still has `/usr/lib/modules/VERSION/pkgbase` and a package holding its
  `vmlinuz`: mkinitcpio stopped before it wrote leaves the old image whole, starting a kernel the
  update took away when the version didn't change; with a new version mkinitcpio's
  `60-mkinitcpio-remove` hook has already deleted `mars.efi`. Its modules may still be there as
  no package's files (kernel-modules-hook copies the running kernel's back). If not, the update
  is marked cut off and Finish Update installs it again. An unsigned image (sbctl's hook stopped)
  isn't checked: under Secure Boot its failed tries end in the undo. A main entry still counted
  (which prepare skipped) starts again from three. Then `finished` and `history.json`.
- `check` (`mars-undo-check.service`, RequiredBy and Before `boot-complete.target`, no start
  timeout), only on a boot being tried: passes once every watched unit that was up when the undo
  point was taken (`watching`, written by `prepare` and `undo-to`) has been up 20 s at the same
  time. A unit that wasn't up then can't count against the update: one the user turned off, a
  session of another kind, or a shell broken by something an undo can't put back (mars-core and
  mars-ui run from home, which no snapshot holds). An update run with nothing up (a TTY, ssh) is
  judged by nothing; with no `watching` every listed unit counts. Lists, in order:
  `/usr/lib/mars-undo/watch.d/*.conf`, `/etc/mars-undo/watch.d/*.conf` (name order; one in `/etc`
  masks the `/usr/lib` one of the same name, as systemd drop-ins do), then `/etc/mars-undo/watch`.
  Lines are `system UNIT` or `user UNIT`, `#` comments; a unit listed twice counts once. A user
  unit counts in the manager of any user `loginctl list-users` names, lingering ones too, asked
  as that user on its own socket (`setpriv`, `XDG_RUNTIME_DIR=/run/user/UID systemctl --user`),
  never `--user -M USER@`: that opens a PAM session per question, which starts the manager, and
  the watched unit, of a user who just logged out. Time is counted in the check's own 2 s waits
  while the unit keeps the same InvocationID (a restart counts again); neither wall-clock time
  nor `/proc/uptime`, which run on through a suspend. No time limit: the try was used when the
  boot started, and a slow machine is never taken for a broken one. Once the units stayed up, a
  pacman under way is waited for: an update started on a boot being tried takes no undo point
  and its `arm` counts the entry again, so when the entry `LoaderBootCountPath` names is gone this
  boot stays unblessed; one stopped partway meanwhile (no `arm`) makes it cut off.
  systemd-bless-boot then drops the counter. A boot is never good, noted in
  `/run/mars-undo/trouble` (`KIND\tN\tWHEN\tSCOPE\tUNIT[\tSINCE]`, mode 644, for the session's
  notice and `undo-now`; SINCE, a cut-off's only, is point N's time when the cut-off update took
  none (`unproven-update` still there), so the notice says the undo takes back that earlier
  update too), when:
  - pacman's `db.lck` is there and no process has it open: libalpm keeps the lock open as long
    as it holds it, whatever the program (`pacman -Q` holds none, another front end does), and
    leaves it only when killed or when the power goes (`cut-off`). That transaction's packages
    join the mark, `/var/lib/mars-boot/cut-off`, a removal as `-NAME` (`prepare` keeps each
    transaction's in `targets` from `NeedsTargets`; removals come from
    `00-mars-undo-note-removals.hook`, which runs first, into `removals.next` under the lock's
    identity; when pacman's log says that hook ran in this command and no `-NAME` came of it,
    `prepare` notes nothing, as a cut-off would take what it removes for what it writes). No
    packages, no mark: an empty one would hold every boot. Joined, not replaced: Finish Update's
    own upgrade can be cut off too. Written by `mars-undo-mark.service` early in sysinit (before
    a repair or someone's `rm` can take the lock away) and by the check, under a flock of
    `/var/lib/mars-boot`. On a boot not being tried `mark` writes the session's note itself
    (number `-`: Finish Update only; not on the undo's own boot) and removes a lock that cut off
    nothing. The mark keeps every later boot cut off until finished transactions covered each
    package (`arm` strikes those it wrote or removed, and removals that are gone) or `after` sees
    the snapshot back; whatever takes it away writes `finished` first, or the log and the lock
    would tell it again. A package being written stays, whatever `pacman -Q` says: libalpm drops
    the old entry before it unpacks the new one into an entry whose `desc` and file list come
    last. `prepare` writes `targets` first and `started` last (removing `finished`), so a cut
    while it makes the point still finds the last transaction finished. Not a cut-off: a lock
    of a transaction `arm` marked finished, or another lock than the one the last `prepare` saw
    (the first line of `started`: its inode and birth time, not mtime, as the clock may step),
    which a later pacman cut off before it changed anything. "Has it open" is a look through
    `/proc/*/fd` for the lock's real path (glob characters escaped for `-lname`), compared
    before and after, as one pacman ending while another starts swaps the file. Finish Update
    (`mars-undo unlock` as root), `mars-update` (`sudo -n unlock` before its upgrade, `redo`
    after; `unlock` exits 3 when another package manager holds the lock) and the Store's repair
    (`store-helper`, whose `store-lock-check` hook lets through a pacman its job started, up to 16
    generations down) take the lock away first, adding to the mark;
  - the last transaction stopped partway and pacman took its lock away (Ctrl-C between packages,
    a failed commit, or killed in its hooks after `transaction completed` with the lock removed
    by hand, unless the log shows arm's hook run): no `arm`. Told by `finished` missing, a
    `targets` list, and a transaction line in pacman's log (`pacman-conf LogFile`) past its size
    when `prepare` ran (`started`'s second line; all of it once rotated), as the log lives
    outside the snapshot. Not while a process holds the lock. Noted by `mark`, the check and the
    next `prepare`;
  - a watched unit is `failed` or has restarted 3 times this boot (`NRestarts`). Hyprland's
    crashes count too: start-hyprland restarts it inside the same unit, and `mars-hyprland`
    notes each in `/run/user/UID/mars/desktop-crashes` (the third in 5 minutes starts safe
    mode); a new one starts its stay-up count again. A system unit leaves the session able to
    show the notice, so the check waits. A user unit is the session itself (mars-ui draws the
    notices, mars-core serves them, Hyprland runs both): a warning goes to every user's Hyprland
    (`hyprctl -i 0 notify`, as that user) and to the consoles (`wall`), and 30 s later (after a
    pacman holding its lock is done) the machine restarts, using the try; three such boots undo
    the update.
- `undo-now` (`mars-undo-now.service`, "Undo Update" in the notice; the user at the seat may
  start it without a password, `50-mars-undo.rules`): `bootctl set-oneshot mars-undo-N.conf` and a
  restart. No input; it refuses unless `trouble` exists and `LoaderBootCountPath` is a counted
  main entry (it can't take back an update that proved itself), and unless the broken unit is a
  system one: the user's own programs can make a user unit fail, which alone mustn't roll back
  security fixes without an admin.
- `undo-to N` (pkexec, an admin's password every time; "Undo N Updates…" / "Redo Updates…" in
  Update History): the next start undoes every update since point N. N must match
  `^[1-9][0-9]{0,8}$`, be listed in `points/` and stamped; anything else is refused with one line
  and exit 3. It takes `/run/mars-undo/undo-to.lock` (every take-back waits on it), the Store's
  `/run/mars-store/job.lock` and pacman's `db.lck` itself (O_EXCL, held open as libalpm holds
  it, so no update starts meanwhile and no repair takes it for stale; both locks 0600: anyone who
  could open one could hold it against root), then refuses while the main entry is counted,
  while `trouble`, `undone`, `undone.new`, `undo-missing` or an armed `undoing` exist (one left
  `arming` is taken back first), or while a lock is held. A cut-off mark is allowed (`after` drops
  it). It checks snapshot N's UUID, that `@` isn't N already (`swapped-from` names N and `@`'s
  parent is N's: then the initrd would swap nothing), that `images/N.efi` is whole with the undo
  unit, that its `.uname` kernel's `vmlinuz` is in snapshot N, and, only when Secure Boot is
  enrolled with this machine's keys (the firmware's `PK` holds sbctl's PK certificate, as
  `root/etc/mars/secureboot` tells it), that sbctl's db certificate signed the image (keys made
  again since would leave it dead); on a machine without Secure Boot an unsigned image arms.
  Then, in order: (1) `undoing`, `arming`, before anything changes; (2) point B, a snapper single
  snapshot "before undo" with userdata `arming=ID` and no cleanup, named in `undoing` at once (a
  take-back of `arming` with B `-` deletes the "before undo" snapshot marked with its ID), then its
  image, empty changes, `points/B.to` = N, `points/B` stamped with the running image's contract,
  and `watching` (the older system's tries are judged by what is up now); under enrolled keys B's
  image must carry the db signature too, as it is the way back; (3) N's cleanup algorithm off;
  (4) every undo entry and image dropped; (5) `undo-N.efi` and `mars-undo-N.conf` ("Undo updates
  since <date>", sort-key `mars-2-undo`: the main entry has no tries to use, so it starts only by
  the one-shot); (6) `undoing` `armed`, `history.json`, a default entry cleared; (7) `bootctl
  set-oneshot` last, unless a hibernation is coming (a job for a hibernating target in `systemctl
  list-jobs`, queued until the resume; a plain suspend arms): then taken back, exit 3. A
  failure takes it back as `undo-cancel` does, says one line and exits 1. No new initrd step: an
  ordinary undo entry, finished by N's own image and `after`.
- `undo-cancel` (`mars-undo-cancel.service`, "Don't Undo"; no input): waits for undo-to's lock and
  takes the armed undo back: the one-shot first (only if it names N's entry), so no start from
  then on undoes; N's entry and image; N's cleanup as it was; entry ENTRY written again from
  `images/ENTRY.efi` as prepare (or `after`, for a point Before you undid it) wrote it, and the
  cleared default set again unless another was set since (neither once an undo ran); B deleted
  (only a snapshot described "before undo"); `undoing` last; `history.json`. Each step looks where
  it stands, so the next take-back finishes what a cut leaves; with no `undoing` it says "nothing
  is waiting to be undone" and exits 3 (a success to the unit); once the undo has started, exit 4.
  `prepare` (with the not-undone notice, written first, one `kept` per arming) and `uninstall` do
  the same under the same lock; so does `after` on a start that wasn't the undo. One left
  `arming` goes quietly.
- `notice` (user unit `mars-undo-notice.service`, started by `mars-undo-notice.path` on
  `trouble` in the graphical session; oneshot with `RemainAfterExit` so a dismissed notice
  doesn't come back): waits up to 60 s for `org.freedesktop.Notifications`, then a critical
  notification. `cut-off`: "The last update didn't finish", Undo Update (only with an undo
  entry) / Finish Update (a terminal running `sudo mars-undo finish`, open until Enter: `unlock`,
  `pacman -Syu`, then `redo`). `failed` (a system unit): "Something broke in the last update",
  naming the unit's Description, Undo Update / Keep Trying.
  - `unlock` also mends the database: a package the cut caught being written (a folder in
    `local/` that isn't whole: a `desc` without `%NAME%` and `%VERSION%`, no `files`, either not
    ending in the section's empty line, an empty `mtree`, or `files` listing fewer paths than
    the `mtree`; pacman syncs none of them) would be refused by any install as another's files,
    so its folder goes and it goes back in alone (`pacman -S --dbonly -dd` from a repository,
    else `pacman -U --dbonly -dd` of its file in pacman's cache at the folder's version; set
    aside in `DBPath/mars-undo-torn` meanwhile and put back if that fails, or by the next mend;
    never a dependency the new version brings, which would be registered with no files;
    `MARS_UNDO_DBONLY=1` so `arm` strikes nothing). With neither, its folder stays and it is
    named.
  - `redo` writes again the packages still on the mark (one cut in its last hooks has every
    package in the database already, so the upgrade alone does nothing): one installed goes back
    at its version (`pacman -S` when a repository offers it, else `pacman -U` from root's cache,
    `pacman-conf CacheDir` or the `--config`/`--cachedir` given, never a user's build folder);
    one the cut took out of the database comes from a repository at whatever version. Those
    installs answer a conflict yes (`--ask 4`) when a removal is pending; a removal still
    installed after them is removed. One built here (AUR) stays on the mark and is named, with
    Undo Update still offered. Every one reinstalled and the mark back means arm found the image
    bad again (a full ESP): `redo` says so. With nothing left to install, no transaction runs, so
    it counts the tries again itself.
- `stuck` (`ExecStartPre=-` of `emergency.service`, a drop-in in the system and the initrd): on a
  boot whose `LoaderBootCountPath` is a counted main entry, restarts instead of waiting at the
  emergency shell (a one-off costs a restart, three in a row the undo). Not once the check passed
  (`/run/mars-undo/good`; isolating emergency.target stops systemd-bless-boot.service), so a
  later `systemctl emergency` gets its shell. `systemctl --force reboot`: emergency.service
  starts irreversibly, so a reboot job would be refused as conflicting with it.
- `kernel.panic = 10` (`/usr/lib/sysctl.d/50-mars-undo.conf`, also in the initrd with
  `systemd-sysctl`): not on the UKI's command line, since a `/etc/cmdline.d` drop-in on a machine
  without `/etc/kernel/cmdline` would make mkinitcpio embed only that. The kernel's default waits
  forever after a panic. No hardware watchdog: most laptops' is off in firmware, and it fires only
  when the kernel or PID 1 freezes, not when the desktop crash-loops.
- `give-back` (initrd, `mars-undo-give-back.service`, before `cryptsetup-pre.target`): systemd-boot
  used a try before the kernel started, so a boot left at the passphrase prompt would count. The try
  is given back while the prompt waits (the ESP found by `LoaderDevicePartUUID`), noted in
  `/run/mars-undo/given-back`. Only three per update (`loader/mars-undo-prompts` on the ESP, written
  before the rename so a cut costs a free prompt rather than a try; arming resets it): past that a
  boot that stops at the prompt counts, as an update that breaks the prompt itself looks the same as
  someone walking away. Nothing back for an entry started with no tries left, nor for a resume from
  hibernation (`HibernateLocation-8cf2644b-…`): its kernel still has the ESP mounted.
- `sleep-before` / `sleep-after` (`mars-undo-sleep.service`, wanted by `hibernate.target`,
  `hybrid-sleep.target` and `suspend-then-hibernate.target`, Before `sleep.target`,
  StopWhenUnneeded: ExecStart before the sleep, ExecStop after). systemd-boot takes a try for
  every start of a counted entry, a resume too, so three nights of hibernation would undo an
  update never tried. `sleep-before` keeps the main entry's name in `/run/mars-undo/before-sleep`
  (part of the hibernated memory) and unmounts the ESP's vfat (in use, it stays mounted and no
  name is kept): a kernel that hibernated with it mounted would write back the partition as it
  was before systemd-boot's rename and random seed. `sleep-after` mounts it again and renames
  the entry back only when it is the same entry with the same total and fewer tries left. While
  an `undo-to` is armed, `sleep-before` clears its one-shot (noted in `/run/mars-undo/oneshot-off`)
  and `sleep-after` sets it again while `undoing` is still `armed`: a resume must never start the
  older kernel. Both take undo-to's lock (5 s), and `sleep-before` reads the one-shot only after
  the wait; without the lock `sleep-before` clears any undo entry's one-shot, and `sleep-after` sets
  none. Three resumes in a row left at the prompt still start the undo entry, which undoes only
  when its kernel isn't the hibernated one's.
- `initrd` (`mars-undo-initrd.service`, after `/dev/mapper/root` and hibernate resume, before
  `sysroot.mount`): takes the try again (if the ESP fails it there, `given-back` outlives the
  switch and the check takes it, unless `started`'s third line names this boot: an update's arm
  counted the entry since); mounts the top level and finishes any `undone.new` first, whichever
  entry was started; then, with `@` there and no `undone.new`, deletes stale `@new-N` (another
  name is someone else's). Then, only when `LoaderEntrySelected` is `mars-undo-N.conf`:
  - if `@` is N already (`swapped-from` or an unhandled `undone` names N with its recorded UUID,
    and `@`'s parent UUID is that): nothing is done;
  - if `points/N` is missing, or `@snapshots/N/snapshot` is gone or has another UUID, the system
    starts as it is: `undo-missing` is written, and the undo entry and image are dropped and the
    main entry's counter removed right there (the updated system has no modules for the old
    kernel the undo image holds);
  - otherwise `@snapshots/N/snapshot` is snapshotted as `@new-N` and `undone.new` written; every
    subvolume nested in `@` (`/var/lib/machines`, `/var/lib/portables`, container storage) moves
    to the same path in `@new-N`, replacing the empty folder the snapshot holds (one not empty
    stays in `@undone-*`, and they go back to `@` if `@new-N` doesn't become `@`): only root's,
    and only when no folder on its path in the snapshot is a link (a user could have linked a
    folder of theirs into `/etc` and made a subvolume there for root to carry in); pacman's
    `db.lck` (DBPath from the snapshot's `etc/pacman.conf`) is removed, as the snapshot was taken
    inside pacman's transaction; `@` becomes `@undone-<date>`, `@new-N` becomes `@`,
    `swapped-from` is written, `undone.new` becomes `undone`. Each step checks where it stands, so a cut is finished by the next start.
    A failure (a full disk, a failed `mv`) is treated as `undo-missing`, or every later boot would
    start the undo entry again on the old kernel;
  - right after a swap that worked, the main entry goes out of tries (`mars+0-3.conf`): the
    restored `@` has no modules for the kernel `mars.efi` starts, and an undo started at once
    (`undo-now`, `undo-to`, an entry picked by hand) leaves the main entry with tries, so a cut
    before `after` would start it. The next start is then the undo entry again, whose initrd
    finds the snapshot is `@` already. Only images made since have this. A partition that won't
    unmount is said and stops nothing.
- `after` (`mars-undo-after.service`, normal boot, when `undone`, `undo-missing` or `undoing`
  exists, under undo-to's lock). Every step depends only on its own state, so it can stop anywhere
  and run again:
  - `undo-missing`: drops undo entry and image N, removes the main entry's counter if no undo
    entry is left, and N's records in `@boot-state`.
  - `undoing` with no `undone`, armed in another boot: the undo didn't happen (a cut before the
    one-shot, the main entry picked by hand, an image the firmware refused; the one-shot is spent
    whatever starts): taken back as `undo-cancel` does, with the not-undone notice; `arming`, in
    any boot, without it. A failed take-back is said and tried again at the next start.
  - `undone`: the cut-off mark is dropped, once per undo; if that fails the rest still runs but
    `undone` stays. `undo-N.efi` becomes `mars.efi` unless they match: while the undo entry is
    there the main entry is first put out of tries (and the default cleared) and the undone
    update's `mars.efi` removed, so a cut meanwhile starts the undo entry. Then the undo entry
    goes, the main entry loses its counter, `undo-N.efi` goes; N gets its `number` cleanup back;
    every `@undone-<YYYYmmdd-HHMMSS>` but the one just kept is deleted with the subvolumes inside
    it; `held`, `undone-notice` and `history.json` are written; `undone` becomes
    `undone-handled`. The held packages are those at a newer version in the undone system's
    pacman database than the restored one's, or missing from it; if the comparison fails none is
    held.
  - when `undoing` names this undo (contract 1): the hold is only the packages `points/N.changes`
    names, at their undone versions, so security fixes in later updates aren't kept out; the
    main entry is counted (`mars+3.conf`), so the check judges the older system, and only then
    are `undo-B.efi` and `mars-undo-B.conf` ("Redo updates of <date>") written (with the main
    entry out of tries B's would start by default), so three failed tries start B's entry; any
    other `undoing` not done is taken back with nothing put back; the notice says `kind: undid`; `undoing` gets `done` before `undone-handled` and
    goes after it, so a cut between is never taken for an undo that didn't happen.
  The undo entry of a blessed update stays in the menu by design until the next update.
- `held-release [PACMAN_OPTION...]` (also `zzz-mars-undo-held.hook`, PostTransaction on any
  change): ends the hold on a package once a sync database offers a newer version than the held
  one, offers none at all (an AUR package: the repositories can't say when a newer one is out),
  or the system has it at the held version or later. Run where the databases were just
  refreshed: the Store's update (`store-helper`, after `-Sy`) and `mars-update` (after `pacman
  -Sy`, only when `held` exists) call it before the upgrade; the hook covers `pacman -Syu` by
  hand, where pacman read its IgnorePkg already, so the next run brings the package. No timer.
  A sync database that lists nothing ends no hold. Another upgrade that needs a newer version
  still gets it: pacman asks, and --noconfirm says yes.
- `held-drop NAME...`: the Store's "Install Anyway" (`store-helper update --anyway NAME...`, as
  root, once the upgrade succeeded): ends the hold on the named packages whatever the
  repositories offer, under the same lock, and rewrites the IgnorePkg file. Anything but a
  package name exits 2 before the lock. pacman installs a named package even while IgnorePkg
  lists it; `held-drop` ends the hold when the repositories offered only an older one.
- `uninstall`: the package's `pre_remove`. Takes back an armed undo, drops every undo entry and
  image and the main entry's counter, gives the points' snapshots back to snapper's number cleanup
  and empties `/var/lib/mars-boot` (`mars-undo-held.conf` is emptied) but for `sbctl/`: sbctl's keys
  live there, and the firmware trusts them. Not when an undo entry may be the only one that starts
  (an undo `after` hasn't finished, no main entry, or `image_trouble`), when the ESP can't be
  mounted, or when one couldn't be dropped: then the state stays (`history.json` lists no points)
  and it says how to delete the undo entries by hand. It names what a cut-off mark still held, puts
  entries a mend set aside back, and says when `mars-undo` is still in mkinitcpio's `HOOKS`. A
  package that replaces or conflicts with `mars-undo` goes the same way. The kept `@undone-*` stays.
- `sign-images` (root only, no polkit action: `root/etc/mars/secureboot` runs it when it enrols
  or finishes, instead of signing `images/` itself, whose renames would break the links): under
  the flock of `/var/lib/mars-boot`, an `images/N.efi` that is no link (made before images were
  stored by sum) is stored first; then every stored image not carrying sbctl's db certificate
  (its DER bytes in the certificate table, as the helper tells it) is signed in place as
  `prepare` signs one. A run after a cut finishes it; one with nothing to sign changes nothing.
  Exits 1 without sbctl or its keys, or when a file couldn't be signed. The undo entry's copy on
  the ESP stays the helper's to sign.

## Installed files

`make install`: the script in `/usr/lib/mars-undo/`, the four pacman hooks, the eight system
units (`mars-undo-now` and `mars-undo-cancel` started on request; the rest enabled by links in
`/usr/lib`, no `systemctl enable`: `mars-undo-mark` by `sysinit.target`, `mars-undo-check` by
`boot-complete.target`, `mars-undo-after` by `multi-user.target`, `mars-undo-sleep` by the
three sleep targets), the `emergency.service` drop-in, the user `mars-undo-notice` path and
service (wanted by `graphical-session.target`), the polkit rule (the seat may start
`mars-undo-now` and `mars-undo-cancel`, nothing else), the polkit action
`com.marslinux.undo.undo-to` (`pkexec /usr/lib/mars-undo/mars-undo undo-to N`, an admin's
password every time; no rule says yes to it), the sysctl file, the mkinitcpio
hook (adding the drop-in, the sysctl and the undo-to marker to the initrd; with no `DESTDIR`,
`mkinitcpio -P` rebuilds the images with it), an `/etc/mars-undo/watch` of comments only when
missing (the admin's), Mars's list in `/usr/lib/mars-undo/watch.d/mars.conf` (Hyprland under
uwsm, mars-core and mars-ui as user units) and the empty `/etc/mars-undo/watch.d/`.

A boot image holds its own copy of the script, so a change to it must rebuild the images, or a
point's initrd would not be the mars-undo its stamp names. As a package, its
`usr/lib/initcpio/install/mars-undo` matches mkinitcpio's own `90-mkinitcpio-install.hook` (Path
trigger `usr/lib/initcpio/*`) on every install or upgrade, which rebuilds every preset. An image
that missed it carries an older marker, and the stamp follows the marker.

Units that write the boot partition (check, after, cancel, sleep) run with `NoNewPrivileges=yes`
only, in the system's own mounts: a private copy would keep the partition mounted through a
hibernation. `mark` and `undo-now` add `ProtectSystem=strict` and `ProtectHome=yes`. Every verb
but `notice` (the user's) runs with `PATH=/usr/bin`.

## Undo points and disk space

Each kept point pins the old extents of the system it was taken of, plus one image in
`@boot-state`. `root/apply.sh` (check and apply) sets three of snapper's root config values
once, only where that config exists, with `snapper set-config`, so the rest of it stays the
machine's. It goes through snapperd over D-Bus, so a running snapperd's copy of the config is the
one changed; `--no-dbus` writes the file only where there is no system bus (a chroot) and no
snapperd. A world-readable marker, `/var/lib/mars/snapper-limits-1`, notes it is done: check
(as the user, who can't read snapper's root-only config) is pending exactly while the config
exists and the marker doesn't, and an admin's later values stay. New values take a new marker
name, so they are set once more. The marker is in `@` with the config, so an undo past it sets
them again.

- `NUMBER_LIMIT="2-10"`: snapper's `number` cleanup keeps at most 10 points, and drops them down
  to 2 (the newest and one before it) while a space limit below is broken. 10 covers a few weeks
  of updates; 2 still leaves the update before last to go back past.
- `FREE_LIMIT="0.2"`: points go, oldest first, while less than a fifth of the filesystem is free:
  the limit that acts on the installer's layout (no Btrfs quota). Btrfs slows and fails writes
  before it is full, and the next update needs room for downloads, new files and an image.
- `SPACE_LIMIT="0.3"`: points go while they take over three tenths of the filesystem; only with
  Btrfs quota on (`snapper setup-quota`), below snapper's 0.5, which leaves a small disk too little.

Snapper applies them whenever its `number` cleanup runs (its timer, and `prepare` after an undo
point). The current undo point has no cleanup algorithm, so it is never dropped.

## Testing

`tests/undo/`: `make-disk` builds the layout into an image on an Arch machine (VM 120),
`load-vm` gives it to a Proxmox VM in Setup Mode, `console` answers the passphrase over the
serial socket (`--count N --log` waits through restarts the VM does by itself), and `run` goes
end to end with Secure Boot on; `parallel` spreads its sections over VMs. The check watches a
stand-in package's units in both scopes: `mars-standin.service` (system, in
`/etc/mars-undo/watch`) and `mars-standin-user.service` (enabled with `systemctl --global`, in
the manager of user `mars`, who lingers; in `/etc/mars-undo/watch.d/test.conf`, which lists the
system one again). The sections are listed at the top of `run`. `run` reinstalls the `linux`
package pacstrap left in `/var/cache/pacman/pkg`; `check_result` counts a check only if it ran
in this boot, and "good" only once `boot-complete.target` is reached. `undo-to` is armed there
as root: pkexec needs the seat.

`tests/undo/container` runs unlock, redo, mend, what prepare keeps of a point, and `undo-to`'s
refusals, take-backs, cuts while arming and the sleep lock in a throwaway Arch container, with
stand-ins for snapper, btrfs, lsinitcpio, sbctl, bootctl, systemctl and the layout; no VM. Cases
on the one-shot run a copy reading the loader's variables in `/srv/efivars`; Secure Boot's are
the VM's.

## Not yet

- The polkit action `com.marslinux.undo.undo-to` and the seat rule for `mars-undo-cancel.service`
  (until then only root arms or takes back an undo), the core `history` module and the Update
  History page.
- The ISO's Repair mode.
- The mkinitcpio hook goes into `HOOKS` only on the installer's layout: `mars-undo-initrd`
  needs `/dev/mapper/root`, and waits 90 s for it on any other.
