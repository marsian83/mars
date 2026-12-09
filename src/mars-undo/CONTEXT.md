# mars-undo

Undo the last update. Before every system upgrade a snapshot of the system is kept with the
boot image it ran on, and the updated system then has three tries to start. If it fails three
times, systemd-boot starts "Undo the update of <date>" by itself and the snapshot becomes the
system again, with the kernel it was running.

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
  arming clears it and logs that it did. `LoaderEntryPreferred` (`d`) skips entries out of tries
  and needs nothing. Under Secure Boot the UKI's own command line wins, so an entry file chooses
  only between signed images.
- mkinitcpio `HOOKS` has `mars-undo` after `sd-encrypt`.

## Files

- `@boot-state/images/N.efi`: the image the current undo point N ran on (only N's is kept: no
  other is read again).
- `@boot-state/cut-off.when`: the cut-off update's time (`started`'s, when the mark is made),
  for the notice: a later prepare rewrites `started`. Goes with the mark.
- `@boot-state/points/N`: `UUID<TAB>ISO date`, the UUID of `@snapshots/N/snapshot` as it was
  taken. The initrd checks it, so a snapshot snapper dropped, or a later one under a reused
  number, is never restored.
- `@boot-state/undone.new` / `undone`: `N<TAB>UUID<TAB>@undone-NAME<TAB>ISO date`, written by
  the initrd around the swap; `after` adds `<TAB>unmarked` once it has dropped the cut-off
  mark, and renames `undone` to `undone-handled` when it is done.
- `@boot-state/undo-missing`: `N<TAB>reason`, the undo entry was started but its snapshot was
  gone or not the recorded one.
- `@boot-state/held`: `NAME<TAB>VERSION` per line (mode 644, the session reads it): the packages
  the undone update brought, VERSION the undone one. Written by `after` before `undone-notice`,
  replaced by a later undo, shortened by `held-release`; absent when nothing is held.
- `/etc/pacman.d/mars-undo-held.conf` (in `@`, not the state folder): `[options]` and
  `IgnorePkg = NAMES` for the held packages that are installed, kept in step with `held`.
  Mars's `/etc/pacman.conf` includes it (`root/etc/mars/repos` makes it empty when missing:
  pacman refuses an `Include` of a file that isn't there, so it stays a file when empty, and
  `uninstall` empties it rather than deleting it).
- `@boot-state/undone-notice`: for the shell, after an undo, mode 644 (the user's session reads
  it): `{"updated": "<ISO date of the undone update>", "snapshot": N, "kept": "@undone-...",
  "waiting": N}`, `waiting` the held packages the restored system has installed (the ones the
  Store can show as skipped; one the system lacks is only kept from being installed again).
  mars-core's `undone` module posts it once per `kept` as a notification (it reads the file at
  start and on change, and remembers it in the user's state), with `waiting` (a notice written
  before it existed: the count of `held` lines); `held` is written before this one.

## The boot partition

vfat has no atomic rename. Every write there goes to `NAME.new`, is fsynced, the old file is
removed, the new one renamed, and the file and then the whole partition (`sync -f`) are
flushed. A UKI is never written over in place. Only the main entry is ever renamed; an entry
file found empty (a rename a power cut caught) is written again from what it always holds
(`title Mars Linux`, `sort-key mars-1`, `uki /EFI/mars/mars.efi`), never renamed as it is. An
empty undo entry is refused.

## The steps (`mars-undo` subcommands)

- `prepare`: pacman PreTransaction on any Install, Upgrade or Remove (`00-mars-undo-prepare.hook`,
  never AbortOnFail: nothing it does may stop an update): a new driver or a removal can break a boot as an update can. It runs once
  pacman has downloaded and is about to change the system. Skipped while the main
  entry still has a counter: the running system hasn't proven itself, so the undo point stays
  the last good one (`unproven-update` then tells `arm` to count the entry again even if the
  boot was blessed while the update ran). Skipped, with the reason, when the disk isn't laid out as the initrd's
  undo takes for granted (`findmnt`: `/` is `@` of `/dev/mapper/root`, `/.snapshots` is
  `@snapshots`, `/var/lib/mars-boot` is `@boot-state`), or when the running UKI's initrd has no
  `mars-undo-initrd.service` (`lsinitcpio -l`): such an image couldn't undo anything. Skipped
  without snapper, which is no hook `Depends`: an unmet one would stop every transaction, the
  one bringing it back too. Each of these skips, and a failed undo point (a full boot
  partition), drops the older undo entries, as the cut-off one does, and gives their snapshots
  and one left half-made to the `number` cleanup, with their images: a partition that stays
  full would otherwise pin one more snapshot each update.
  Otherwise, in this order: older undo entries and their images are removed (entry first), so
  a boot partition with room for the main image and one undo image always takes the new one (a
  cut before it is whole leaves the main entry uncounted); snapper single snapshot N with no
  cleanup algorithm (number cleanup never takes the current point); `images/N.efi` (other
  images go) and `points/N`; `EFI/mars/undo-N.efi`; the entry `mars-undo-N.conf` last. Then
  every other "before update" snapshot still without a cleanup algorithm
  (older points, or one a failed or cut-short prepare left) goes back to the `number` cleanup.
  Then the main entry
  becomes `mars+3.conf` right away, so a transaction that dies midway (PostTransaction hooks
  only run after a successful commit) is counted too. Then snapper's `number` cleanup runs
  (its timer may be off), and images and points of snapshots snapper has dropped are deleted.
  Only the current undo point keeps a UKI-sized image in `@boot-state`. When the running UKI has no undo unit, older undo entries are dropped:
  one would start by itself if the change leaves no main image. Nothing in it stops the
  transaction, as every update failing would refuse the one that makes room too (every step of
  the point is checked by hand, not by `set -e`): a point that can't be made (a full disk or
  boot partition) says so, drops the undo entries as above, and the update goes ahead without
  one; a copy that fails removes its `.new`, and what is left half-made is the next prepare's
  to drop. Bookkeeping it can't write is said too, and a cut-off of that transaction goes
  unseen (`finished` stays, so it is never a false one).
  No undo point either while an update cut off isn't finished (the mark is there): its
  snapshot would hold the half-written packages, and an undo to it would drop the mark.
- `arm`: PostTransaction (`zzz-mars-undo-arm.hook`). Only for a main entry that is still
  counted, which prepare skipped: its counter starts again from three. Ctrl-C stops only the
  hook running then (mkinitcpio writing `mars.efi`, say): pacman runs the rest, `arm` too, and
  logs the transaction completed. So `arm` checks `mars.efi` is there and whole (every PE
  section and the signature inside the file: headers only, so every time, as vfat's 2 s times
  can't tell what this transaction wrote), and that the kernel it starts (its `.uname` section,
  which mkinitcpio always writes) still has `/usr/lib/modules/VERSION/pkgbase` and an installed
  package holds its `vmlinuz` (`pacman -Qqo`): mkinitcpio stopped before it wrote leaves the old
  image whole, starting a kernel the update took away, when the kernel's version didn't change;
  with a new version mkinitcpio's `60-mkinitcpio-remove` hook has already deleted `mars.efi`
  (before the transaction, after `prepare`), so the image is missing, and a start falls through
  to the undo entry. Its modules may still be there, as no
  package's files: kernel-modules-hook copies the running kernel's back after an upgrade. If not, the update is marked cut off (`mark_cut_off`), and Finish Update
  installs it again. An unsigned image (sbctl's hook stopped) isn't checked: under Secure Boot
  it fails to start, and its failed tries end in the undo.
- `check` (`mars-undo-check.service`, RequiredBy and Before `boot-complete.target`, no start
  timeout): passes once every watched unit that was up when `prepare` took the undo point
  (`/var/lib/mars-boot/watching`, written by `prepare` from the lists) has been up for 20 s at
  the same time. A unit that wasn't up then can't count against the update: one the user
  turned off, a session of another kind (no uwsm, a display manager's greeter), or a shell
  broken by something an undo can't put back (mars-core and mars-ui run from the user's home,
  which no snapshot holds). An update run with nothing up (from a TTY, over ssh) is judged by
  nothing. With no `watching` file every listed unit counts. The lists are
  read in this order: `/usr/lib/mars-undo/watch.d/*.conf`, `/etc/mars-undo/watch.d/*.conf`
  (each in name order; a file in `/etc` masks the `/usr/lib` one of the same name, as systemd's
  drop-ins do, so an empty one or a link to `/dev/null` takes it out), then the admin's
  `/etc/mars-undo/watch`; a unit listed twice counts once. Lines are `system UNIT` or
  `user UNIT`, `#` starts a comment, a bad line is logged and skipped, carriage returns are
  dropped, only regular files are read, and the last line needs no newline. A user unit counts in the manager of any user `loginctl list-users` names,
  lingering ones too (what counts is that the updated software stays up, not that someone is
  logged in); the check waits while there is none. That manager is asked as its user on its
  own socket (`setpriv` to the UID, `XDG_RUNTIME_DIR=/run/user/UID systemctl --user`), never
  with `--user -M USER@`: that opens a PAM login session per question, which starts the
  manager, and the watched unit with it, of a user who has just logged out. Time is counted in
  the check's own 2 s waits while the unit stays active under the same InvocationID, so a restart
  counts again; neither wall-clock time nor `/proc/uptime` is used, as both run on through a
  suspend, when no unit runs. There is no time limit: the try was used when the boot
  started, and a boot that never gets there is simply not blessed (until then
  `boot-complete.target` waits and the system reports `starting`); a slow machine is never
  taken for a broken one. Once the units stayed up, a pacman under way is waited for: an update
  started on a boot being tried takes no undo point and its `arm` counts the entry again, so
  when the entry `LoaderBootCountPath` names is gone, the update is tried from the next start
  and this boot stays unblessed; one stopped partway meanwhile (Ctrl-C, a failure: no `arm`)
  makes this boot cut off, even with the mark unwritten (a full disk) (its targets join the mark only then: a mark already there stays as
  it is, a finished update may have struck some since). systemd-bless-boot then drops the counter. A boot is never good, and
  the check notes why in `/run/mars-undo/trouble` (`KIND\tN\tWHEN\tSCOPE\tUNIT[\tSINCE]`, mode 644, for the
  session's notice and for `undo-now`; SINCE, a cut-off's only, is undo point N's time when the
  cut-off update took none (`unproven-update` still there: started on a boot still being tried,
  so the undo takes back that earlier update too, and the notice says so; arm keeps the flag when
  it marks a cut image), when:
  - pacman's `db.lck` is there and no process has it open, asked as the check starts: libalpm keeps the lock open for as long as it
    holds it, whatever the program (a name like `pacman` says nothing: `pacman -Q` holds no
    lock, another front end does), and leaves it only when killed or when the power goes, so
    the update was cut off (`cut-off`). That transaction's packages then join
    `/var/lib/mars-boot/cut-off`, a removal as `-NAME` (`prepare` keeps each transaction's in
    `targets` from its hook's `NeedsTargets`, in the mark's shape: those it removes as `-NAME`,
    noted by `00-mars-undo-note-removals.hook`, which runs before it, into `removals.next` under
    the lock's identity, and taken by `prepare` once it has noted the last transaction's cut-off,
    in the same write as the rest, so `started` is written with the removals in place and a
    stale list is never taken; when
    pacman's log says that hook ran in this transaction (it is the hook logged just before this
    `prepare`'s own line, within this command's `[PACMAN] Running` and the last `transaction
    ...` line: a pacman stopped in its PreTransaction hooks logs no transaction line, and its
    hooks' lines must not count for the next) and no `-NAME` came of it, `prepare` arms nothing, as a
    cut-off would take what the transaction removes for what it writes; passed on stdin with
    the argument `-`, so a hand run reads nothing). No packages, no mark: an empty one would
    hold every boot, and a lock of a transaction with none noted (a prepare run by hand) cut
    off nothing. Joined, not replaced: Finish Update's own upgrade can be cut off too. Written by
    `mars-undo-mark.service` early in sysinit (before `systemd-tmpfiles-setup`), before anything that takes the lock away (a
    repair, someone's `rm`) can start, and by the check; changed under a flock of
    `/var/lib/mars-boot` itself, as `arm` can run beside them. The check runs only on a boot being tried; on any other,
    `mark` writes the cut-off's note for the session itself (number `-`: no undo entry is that
    boot's, so the notice offers Finish Update alone; not on the undo's own boot, where `after`
    drops the mark) and removes a lock that cut off no update. Taking the mark away (`unmark`)
    takes a cut-off note in `/run/mars-undo/trouble` with it, so a later session start in the
    same boot doesn't offer it again.
    The note's time is the cut transaction's (`started`), not the undo point's. The mark keeps every later boot cut off, whatever becomes of
    the lock, until finished transactions have covered every package on it (`arm` strikes off
    those it wrote or removed, and removals that are gone), or `after` sees the snapshot back.
    Whatever takes the mark away writes `finished` first, or the log and the lock, unchanged,
    would tell the same cut-off again at the next boot.
    A package being written stays, whatever `pacman -Q` says: libalpm drops the old version's
    entry before it unpacks the new one into an entry whose `desc` and file list come last, so a
    cut there leaves half its files and an entry that knows none of them, and only a transaction
    that installs it whole makes it right. `arm` strikes
    after its own package list, before `finished`, so a cut between reads as a cut-off; and
    `prepare` writes `targets` first, so a cut-off never reads another's packages, and removes
    `finished` and writes `started` last of all, so a cut while it makes the undo point (nothing
    changed yet) still finds the last transaction finished. A `redo` with nothing
    left to install (only removals that are gone) runs no transaction, so it counts the tries
    again from three itself, as `arm` would.
    "Finish Update" takes the lock away first (`mars-undo
    unlock` as root, which also adds to the mark, a cut-off told by the log too), so an upgrade that then fails before it
    changes anything still leaves the boot cut off. `mars-update` does the same with `sudo -n`
    when mars-undo is installed: `unlock` before its upgrade and `redo` after it (`unlock`
    exits 3 when another package manager holds the lock, so it says that instead). So does the
    Store's repair (`root/etc/mars/store-helper`), as root: there a held lock stops it, and the
    Store's pacman hook (`store-lock-check`) lets through a pacman started, up to 16 generations
    down, by the program the Store started, which for these is mars-undo. A prepare that saw no lock (run by hand, another `--dbpath`) records none, and
    any lock then counts as the update's. Not a lock that cut off no update, which the check removes: one of a
    transaction `arm`, pacman's last hook, marked finished (`/var/lib/mars-boot/finished`,
    removed by `prepare`; a crash seconds after an update can leave a lock whose removal never
    reached the disk), or another lock than the one the last `prepare` saw
    (the first line of `/var/lib/mars-boot/started` holds its inode and birth time: pacman takes its lock before
    its hooks, so another is a later pacman's, cut off before it changed anything; not its
    mtime, as the clock may step in between). The look and the removal compare the file before
    and after, as one pacman ending while another starts swaps it. "Has it open" is a look
    through `/proc/*/fd` for the lock's real path (glob characters escaped for `-lname`);
  - the last transaction was stopped partway and pacman took its lock away after (Ctrl-C or a
    closed terminal interrupts it between packages; a failed commit stops it too): its
    PostTransaction hooks, `arm` among them, never ran. Killed in those hooks after
    `transaction completed`, its lock then removed by hand, it is the same: hooks such as
    mkinitcpio never ran, and finishing it runs them (not once the log shows arm's hook run
    after `completed`: arm then only failed to write `finished`, a full disk). Told by `finished` missing, a `targets`
    list, and a transaction line (`started`, `completed`, `interrupted`, `failed`) in pacman's
    log (`pacman-conf LogFile`) (one refused by a hook before it started logged none).
    Only the log past its size when `prepare` last ran (the second line of `started`, written
    with the lock's identity in one go; all of it once rotated) is read: the log lives outside the snapshot, so a cut-off undone since leaves
    it ending in a start that is no later transaction's.
    Not while a process holds the lock: a pacman started in this boot, in the middle of its
    transaction, leaves the same log. Noted by `mark`, the check, and the next `prepare` (before
    its own list replaces the last; there the lock held is its own pacman's);
  - a watched unit is `failed` (gave up: a start limit, or no `Restart=`) or has restarted 3
    times this boot (`NRestarts`) (`failed`). Hyprland's crashes count for its unit too:
    start-hyprland starts it again inside the same unit, which systemd never counts, and
    `mars-hyprland` notes each in `/run/user/UID/mars/desktop-crashes` (the last 5 minutes;
    the third there starts safe mode), read as that user; a new one there also starts its
    stay-up count again, as a new run of the unit would. A system unit leaves the session able to show the
    notice, so the check just waits. A user unit is the session itself (mars-ui draws the
    notices, mars-core serves them, Hyprland runs both), so nothing could show it: a warning
    goes to every user's Hyprland (`hyprctl -i 0 notify`, as that user) and to the consoles
    (`wall`), and 30 s later the machine restarts, using the try (after a pacman holding its
    lock is done: an update started from a console to mend it isn't cut off); three such boots
    undo the update by themselves.
- `undo-now` (`mars-undo-now.service`, "Undo Update" in the notice; polkit lets the user at the
  seat start it without a password, `50-mars-undo.rules`): `bootctl set-oneshot
  mars-undo-N.conf` and a restart. It takes no input and refuses unless `/run/mars-undo/trouble`
  exists (root wrote it) and `LoaderBootCountPath` is a counted main entry, so it can't take back
  an update that proved itself, and unless the unit that broke is a system one: the user's own
  programs can make a user unit fail, which alone mustn't roll back an update (security fixes
  with it) without an admin. That case shows no notice anyway; its restarts still undo it.
- `notice` (user unit `mars-undo-notice.service`, started by `mars-undo-notice.path` on
  `/run/mars-undo/trouble` in the graphical session; oneshot with `RemainAfterExit` so a
  dismissed notice doesn't come back): waits up to 60 s for `org.freedesktop.Notifications`,
  then a critical notification with actions. `cut-off`: "The last update didn't finish", Undo
  Update (only with an undo entry: the trouble's number isn't `-`; a `failed` notice without
  one just says what failed) / Finish Update (a terminal running `sudo mars-undo finish`, open until Enter: `unlock`,
  `pacman -Syu`, then `redo`). `unlock` also mends the database: a package the cut caught
  being written (a folder in `local/` that isn't whole: a `desc` without `%NAME%` and
  `%VERSION%`, no `files`, either not ending in the empty line that ends each section, an empty
  `mtree`, or `files` listing fewer paths than the `mtree`, written before both; pacman syncs
  none of them, so a power cut soon after leaves them empty or cut short;
  `pacman -Q` still lists it by the folder's name, though it knows none of its files) would be
  refused by any install as another's files,
  so its folder goes and it goes back in alone (`pacman -S --dbonly -dd` from a repository, else
  `pacman -U --dbonly -dd` of its file in pacman's cache at the folder's version; the folder is
  set aside in `DBPath/mars-undo-torn` meanwhile and put back if that fails (or, when a
  mend was cut off, by the next one, unless the package has an entry again): never a
  dependency the new version brings along, which would be registered with no files and on no
  mark, `redo`'s `-S` brings those in whole; with
  `MARS_UNDO_DBONLY=1` so `arm` strikes nothing: no files were written); it stays on the mark.
  With neither, its folder stays (it alone holds the version and claims the files) and it is
  named. `redo` writes again the packages still on the mark: an update cut
  off in its last hooks has every package in the database already, so the upgrade alone has
  nothing to do. One still installed goes back at its version: `pacman -S` when a repository
  offers that version, else `pacman -U` of its file in pacman's cache (`pacman-conf CacheDir`,
  or the `--config`/`--cachedir` given; root's, never a user's build folder, as root must not
  run user-writable code). One the cut took out of the database comes from a repository at
  whatever version it offers. Those installs answer a conflict's question yes (`--ask 4`) when a
  removal is pending, as the package being removed may be one they replace; a removal still
  installed after them is removed (`pacman -R`).
  One with nowhere to come from, a package built here (AUR), stays on the mark: `redo` names it
  (reinstall it where it came from, or undo), and Undo Update stays offered. With every one
  reinstalled and the mark back all the same, arm found the boot image as bad as before (a full
  ESP): `redo` says so instead of naming packages. `failed`
  (a system unit): "Something broke in the last update", naming the unit's Description, Undo
  Update / Keep Trying.
- `stuck` (`ExecStartPre=-` of `emergency.service`, a drop-in in the system and in the initrd):
  on a boot whose `LoaderBootCountPath` is a counted main entry, restarts instead of waiting at
  the emergency shell. There's no telling a broken update from a one-off there, and no need: a
  one-off costs a restart and the next try boots, three in a row undo the update. Not once
  the check passed (`/run/mars-undo/good`, also written when there was nothing to watch; the variable still names the counted entry then, and
  isolating emergency.target stops systemd-bless-boot.service), so a later `systemctl emergency`
  gets its shell. On an unproven counted boot even a deliberate `systemctl emergency` restarts. `systemctl --force reboot`: emergency.service starts
  irreversibly, so a reboot job would be refused as conflicting with it.
- `kernel.panic = 10` (`/usr/lib/sysctl.d/50-mars-undo.conf`, also in the initrd with
  `systemd-sysctl`): not on the UKI's command line, since a `/etc/cmdline.d` drop-in on a machine
  without `/etc/kernel/cmdline` would make mkinitcpio embed only that. The kernel's
  default is to wait forever after a panic, which a counted boot can't get past without
  someone at the power button. No hardware watchdog: most laptops' is off in firmware, and it
  fires only when the kernel or PID 1 freezes, not when the desktop crash-loops.
- `give-back` (initrd, `mars-undo-give-back.service`, before `cryptsetup-pre.target`):
  systemd-boot used a try before the kernel started, so a boot left at the passphrase prompt
  and switched off there would count as a failure. The try is given back while the prompt
  waits (`LoaderBootCountPath` names the entry; the ESP is found by `LoaderDevicePartUUID`),
  noted in `/run/mars-undo/given-back`. Only three per update (`loader/mars-undo-prompts` on the
  ESP counts them, written before the entry is renamed so a power cut costs a free prompt
  rather than a try; arming resets it, a boot whose try is taken again takes one off): past
  that, a boot that stops at the prompt counts, because an update that breaks the prompt itself
  (keyboard, dm-crypt) looks the same as someone walking away. An entry started with no tries
  left (picked by hand) gets nothing back. Nor does a resume from hibernation
  (`HibernateLocation-8cf2644b-…` set by systemd-sleep, as the swap can't be read before the
  passphrase): its kernel still has the ESP mounted, and a write under it can corrupt the vfat.
- `sleep-before` / `sleep-after` (`mars-undo-sleep.service`, wanted by `hibernate.target`,
  `hybrid-sleep.target` and `suspend-then-hibernate.target`, Before `sleep.target`,
  StopWhenUnneeded: ExecStart before the sleep, ExecStop after it). systemd-boot takes a try
  for every start of a counted entry, a resume from hibernation too (and each resume left at
  the passphrase prompt, where give-back stays off the ESP), so three nights of hibernation
  would undo an update never tried. `sleep-before` keeps the main entry's name in
  `/run/mars-undo/before-sleep` (part of the hibernated memory) and unmounts the ESP's vfat
  (the automount point stays): a kernel that hibernated with it mounted would see, and write
  back, the partition as it was before systemd-boot's rename and random seed. In use, it stays
  mounted and no name is kept (no give-back). `sleep-after` mounts it again (fstab, if no
  automount) and renames the entry
  back only when it is the same entry with the same total and fewer tries left, so a sleep with
  no start, or an arm or bless in between, changes nothing. A boot mid-check when it hibernated
  then finds `LoaderBootCountPath` (the resume's) gone and stays unblessed: the next start tries
  again. Three resumes in a row left at the prompt still start the undo entry, which undoes
  only when its kernel isn't the hibernated one's: with the same kernel the resume goes ahead.
- `initrd` (`mars-undo-initrd.service`, after `/dev/mapper/root` and hibernate resume,
  before `sysroot.mount`): takes the try again (if the ESP fails it there, `given-back`
  outlives the switch to the system and the check's good_boot takes it, unless `started` names
  this boot (its third line, the boot id): an update's arm has counted the entry since, and stays); mounts the top level and finishes any
  `undone.new` first, whichever entry was started; then, once `@` exists and no `undone.new`
  is left, deletes stale `@new-N` (an undo that stopped before writing `undone.new`; a name
  that isn't `@new-` and digits is someone else's). Then,
  only when `LoaderEntrySelected` is `mars-undo-N.conf`:
  - if `@`'s parent UUID is N's recorded UUID, `@` is that snapshot already: nothing is done
    again;
  - if `points/N` is missing, or `@snapshots/N/snapshot` is gone or has another UUID, the system
    starts as it is: `undo-missing` is written, and the undo entry and image are dropped and the
    main entry's counter removed on the ESP right there (this initrd can load vfat; the
    updated system has no modules for the old kernel the undo image holds), with `after`
    finishing it if that fails;
  - otherwise `@snapshots/N/snapshot` is snapshotted as `@new-N` and `undone.new` written; every
    subvolume nested in `@` (`/var/lib/machines`, `/var/lib/portables`, container storage) is
    moved to the same path in `@new-N`, replacing the empty folder the snapshot holds there (one
    that isn't empty stays in the kept `@undone-*`; if `@new-N` then doesn't become `@` (either
    way the swap can fail), they go back to `@` before anything deletes `@new-N` as a leftover); only root's, and only when no folder on its
    path in the snapshot is a link (a user could have linked a folder of theirs into `/etc`, then
    made a subvolume there for root to carry in): the rest stay in `@undone-*` too; pacman's `db.lck` (DBPath from the
    snapshot's `etc/pacman.conf`, default `/var/lib/pacman`) is removed, since the snapshot was
    taken inside pacman's transaction; `@` becomes `@undone-<date>`, `@new-N` becomes `@`, and
    `undone.new` becomes `undone`. Each step checks where it stands, so a power cut anywhere is
    finished by the next start. Everything else in `@` goes back to the snapshot, by design.
    A stale `@new-N` is deleted first. If any of it fails (a full disk, a failed `mv`), the
    undo is treated as `undo-missing`: otherwise every later boot would start the undo entry
    again on the old kernel.
- `after` (`mars-undo-after.service`, normal boot, when `undone` or `undo-missing` exists).
  Every step depends only on its own state, so it can stop anywhere and run again:
  - `undo-missing`: drops undo entry and image N, removes the main entry's counter if no undo
    entry is left; the undo image is never copied.
  - `undone`: the cut-off mark is dropped, once per undo (an `after` run again, after one that
    stopped, may find the mark of an update cut off since, still to finish); if that fails the
    rest still runs but `undone` stays, so the next boot tries again. `undo-N.efi` becomes
    `mars.efi` unless they match, as the restored `@` has that kernel's modules. The partition
    is only sure to hold two images, so while the undo entry is there the main entry is first
    put out of tries (`mars+0-3.conf`: an undo picked by hand leaves it some, or a blessed
    `mars.conf`, and the default entry is cleared) and the undone update's `mars.efi` removed, so a power cut meanwhile starts
    the undo entry, whose initrd finds the snapshot is `@` already. Then the undo entry goes;
    the main entry loses its counter; only then is `undo-N.efi` removed. Snapshot N gets its
    `number` cleanup back, every `@undone-<YYYYmmdd-HHMMSS>` but the one just kept is deleted
    with the subvolumes inside it (innermost first; other `@undone-*` names are someone
    else's), `undone-notice` is written and logged, and `undone` becomes `undone-handled`.
  - The held packages: while `$top` is mounted, the undone `@undone-*`'s pacman database
    (`packages_brought_by`) is compared with the restored system's: a package at a newer version
    there, or one the restored system lacks, goes in `held` (written before `undone-notice`,
    which the session reacts to). A later undo replaces the file. If the comparison fails no
    package is held and it says so.
  The "Undo the update" entry of a blessed update stays in the menu by design until the next
  update replaces it.
- `held-release [PACMAN_OPTION...]` (also `zzz-mars-undo-held.hook`, PostTransaction on any
  change): ends the hold on a package (drops its line, then rewrites the IgnorePkg file) once a
  sync database offers a version newer than the held one, offers none at all (an AUR package is
  never held for long: the repositories can't say when a newer one is out), or the system has it
  at the held version or later. A package is held while the repositories offer a version `vercmp`
  says is at most the held one. It runs where the databases were just refreshed: the Store's
  update (`store-helper`, after `-Sy`) and `mars-update` (after a `pacman -Sy`, only when `held`
  exists) call it before the upgrade, so a newer version is installed by that same update; the
  hook covers `pacman -Syu` typed by hand, where pacman has already read its IgnorePkg when it
  syncs, so the hold ends after that run and the next one brings the package. No timer: the hold
  does nothing between updates. A sync database that lists nothing ends no hold. The held
  package can still be upgraded when another upgrade
  needs a newer version of it: pacman asks, and --noconfirm says yes.
- `held-drop NAME...`: the Store's "Install Anyway" (`store-helper update --anyway NAME...`, as
  root, once the upgrade has succeeded, so a cancel or failure before keeps every hold): ends
  the hold on the named packages whatever the repositories offer, under the same lock of the
  state folder as `held-release`, and rewrites the IgnorePkg file. Anything but a package name
  exits 2 before the lock. It gives nothing the Store's `update NAME` didn't: pacman installs a
  named package even while IgnorePkg lists it (--noconfirm says yes). The hook already ends the
  hold when the version installed reaches the undone one; `held-drop` ends it too when the
  repositories offered only an older one.
- `uninstall`: the package's `pre_remove`. Drops every undo entry and image and the main
  entry's counter, gives the undo points' snapshots back to snapper's number cleanup and empties
  `/var/lib/mars-boot` (`held` with it, and `mars-undo-held.conf` is emptied), so the menu offers no undo once nothing would finish it and a later
  install starts clean. Not when an undo entry may be the only one that starts (an undo `after`
  hasn't finished, no main entry, or `image_trouble`), when the ESP can't be mounted (its
  entries would stay out of sight), or when one couldn't be dropped: then the state stays (and
  in the first two the ESP too), and it says how to delete the undo entries by hand once Mars
  starts from its own. It
  names what a cut-off mark still held (nothing finishes it after this), puts entries a `mend`
  set aside back into pacman's database, and says when `mars-undo` is still in mkinitcpio's
  `HOOKS`. `prepare` makes no undo point for the transaction that removes `mars-undo`
  (`-mars-undo` among its targets): its `arm` would never run. A package that replaces or
  conflicts with `mars-undo` goes through the same path. The `@undone-*` subvolume an undo kept
  stays.

## Installed files

`make install`: the script in `/usr/lib/mars-undo/`, the four pacman hooks, the seven system
units, enabled by links in `/usr/lib` (no `systemctl enable` needed: `mars-undo-mark` wanted by
`sysinit.target`, `mars-undo-check` required by `boot-complete.target`, `mars-undo-after`
wanted by `multi-user.target`, `mars-undo-sleep` wanted by `hibernate.target`,
`hybrid-sleep.target` and `suspend-then-hibernate.target`) and the `emergency.service` drop-in, the user `mars-undo-notice` path and service (wanted
by `graphical-session.target` in `/usr/lib`), the polkit rule, `/usr/lib/sysctl.d/50-mars-undo.conf`,
the mkinitcpio hook (which adds the drop-in and the sysctl to the initrd; with no `DESTDIR`,
`mkinitcpio -P` rebuilds the boot images with it), an `/etc/mars-undo/watch` holding only
comments (only when missing: it is the admin's), Mars's own list in
`/usr/lib/mars-undo/watch.d/mars.conf` (Hyprland under uwsm, mars-core and mars-ui as user
units of the session), and the empty `/etc/mars-undo/watch.d/` (the machine's, which masks a
`/usr/lib` file of the same name).

## Testing

`tests/undo/`: `make-disk` builds the layout into an image on an Arch machine (VM 120),
`load-vm` gives it to a Proxmox VM in Setup Mode, `console` answers the passphrase over the
serial socket, and `run` goes end to end with Secure Boot on. The check watches a stand-in
package's units in both scopes: `mars-standin.service` (system, in `/etc/mars-undo/watch`) and
`mars-standin-user.service` (enabled with `systemctl --global`, in the manager of user `mars`,
who lingers since nobody logs in; in `/etc/mars-undo/watch.d/test.conf`, which lists the system
one again). A good update is blessed, the check's first wait naming each unit once; `prepare`
alone (a transaction that died after the snapshot) counts the tries and replaces the undo point;
three abandoned passphrase prompts cost no tries; the good boot's check must exit 20 s or more
after each unit came up; a broken update (the user stand-in crashes every 8 s and restarts, with
`linux` reinstalled so the UKI is rebuilt and differs from the undo image) restarts by itself
after the third crash in each of three boots (their journals say so), the undo entry boots
`undo-N.efi`, whose hash is the one `mars.efi` had before the update; the fourth start is
`LoaderEntrySelected` = `mars-undo-N.conf` and undoes it, `mars.efi` is that image again,
`sbctl verify` exits 0 and signs `mars.efi`, the notice is there, and pacman runs on the
restored system. Then: a panic (`sysrq c`) comes back by itself on the second try; a system
unit made to fail (an `/etc` drop-in) keeps the boot waiting with no restart and the trouble
noted, the user can't start `mars-undo-now` over ssh (off the seat), and root starting it
boots the undo entry at once; a cut-off update (`db.lck` left) is noted and undone the same
way, without the lock; a failing fstab mount sends three boots to the emergency shell, each
restarting (counted on the serial log, since those boots never write their journal to disk),
and the fourth undoes it; on a plain boot `mars-undo-now` refuses. `console --count N --log`
waits through the restarts the VM does by itself.
`run` reinstalls the `linux` package pacstrap left in `/var/cache/pacman/pkg`. `check_result`
counts a check only if it ran in this boot, and "good" only once `boot-complete.target` is
reached.

Units that write the boot partition (check, after, sleep) run with `NoNewPrivileges=yes` only,
in the system's own mounts: a private copy would keep the partition mounted through a
hibernation, which `sleep-before` unmounts for. `mark` and `undo-now` add `ProtectSystem=strict`
and `ProtectHome=yes`; the initrd's units have no users to keep out. Every verb but `notice`
(the user's) runs with `PATH=/usr/bin`.

## Not yet

- Restoring an older snapshot from Settings (arms the same entry with that snapshot's number and
  saved image), and the ISO's Repair mode.
- The mkinitcpio hook goes into `HOOKS` only on the installer's layout: `mars-undo-initrd`
  needs `/dev/mapper/root`, and waits 90 s for it on any other.
