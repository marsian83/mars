# mars-undo

Takes back the last system update: a snapshot is kept before every update, the updated system
gets three tries to start, and if they all fail the snapshot becomes the system again.

## The point and its boot entry

**Undo point**:
The snapshot of the system taken just before an update, an install or a removal, with the boot
image the system ran on. The newest has the undo entry; older ones stay (as many as snapper
keeps) for Update History.
_Avoid_: restore point, backup, rollback point, checkpoint

**Contract stamp**:
The `undo-to C` field of an undo point's record: an undo to that point can be finished under
contract C by the point's own boot image and snapshot. Only stamped points are offered in Update
History.
_Avoid_: version, compatibility flag

**Update History**:
Settings > About's list of the undo points, newest first, each with what its update changed. A
row undoes its update, or every update since it; the system as it was just before is kept as
**Before you undid it**. Its file is `history.json`.
_Avoid_: restore, rollback, revert, go back, snapshots (people read updates, not snapshots)

**Before you undid it**:
The undo point taken of the system just before an undo from Update History, offered with Redo
once the undo is done. Its boot entry, "Redo updates of <date>", is the older system's undo
entry: three failed tries of the older system bring this one back. **Redo** there is not the
`redo` step of Finish Update.
_Avoid_: restore, rollback, revert, go back

**Armed**:
An undo from Update History set up for the next start (`undo-to`): its undo entry is the one-shot
boot entry, and nothing has changed in the system yet. It stays armed until the restart, Don't
Undo, or a package change takes it back. Before that it is **arming** (`undoing` says so before
anything changes): one a cut stops there is taken back quietly by whatever finds it next.
_Avoid_: scheduled, pending, queued

**Don't Undo**:
Taking back an armed undo before the restart (`undo-cancel`): the system stays as it is. An undo
taken back by anything else (a package change, a start that wasn't the undo) is said as "not
undone".
_Avoid_: cancel (in text for people), abort

**Undo entry**:
The boot-menu line "Undo the update of <date>" that starts an undo point's boot image. It sorts
last while the updated system still has tries, so it comes first exactly when they are used up.
_Avoid_: rollback entry, recovery entry, fallback entry

**Main entry**:
The boot-menu line for the system as it is now. It carries the tries counter after an update.
_Avoid_: default entry (a "default" set by hand would defeat the counting)

**Try**:
One of the three starts an updated system gets to prove itself before the undo entry takes over.
A start left at the disk passphrase prompt is given back, not counted.
_Avoid_: attempt, boot count (that is systemd's counter; a try is what a person sees)

**Blessed**:
An updated system that passed the check: systemd drops its tries counter, so the update stands
and it is no longer unproven.
_Avoid_: confirmed, committed, marked good

**Unproven**:
A running system whose own start has not been blessed yet, because it was updated again before
it passed. Its undo point stays the last good one instead of being replaced.
_Avoid_: untested, unverified

## Judging the update

**Check**:
The boot-time pass that decides a start was good: every watched unit that was up when the undo
point was taken has stayed up for 20 s together. Passing it blesses the system.
_Avoid_: health check, boot test, probe

**Watched unit**:
A system or user unit named in a watch list (Hyprland, mars-core, mars-ui for Mars itself)
that the check requires to stay up. A unit that was not up when the undo point was taken is
never held against the update.
_Avoid_: monitored service, critical unit

**Watch list**:
The units the check watches: Mars's own, and any the machine adds or masks under
`/etc/mars-undo`.
_Avoid_: whitelist, service list

**Trouble**:
The note in `/run/mars-undo/trouble` that the current boot is in trouble (a watched unit
failed, or an update was cut off). It is what the Notification shows and what lets Undo Update run.
_Avoid_: error file, failure flag

## An update that never finished

**Cut-off**:
An update that stopped part way (power, Ctrl-C, a crash) so some packages are half written.
The system boots, but it is not what any transaction made.
_Avoid_: interrupted update, partial update, torn update (a "torn" package is one half-written
entry in the database, inside a cut-off)

**Mark**:
The record of the packages a cut-off update left unfinished. It keeps every later boot
counted as cut off until finished transactions cover every package on it, or the snapshot
comes back.
_Avoid_: lock, flag, dirty bit (pacman's lock is only one of the things the mark is read from)

**Finish Update**:
The Notification's action for a cut-off: a terminal that clears pacman's lock, mends the database,
upgrades, and writes again the packages still on the mark.
_Avoid_: repair, resume, redo (redo is only its last step)

## Taking it back

**Undo Update**:
The Notification's action, and the automatic result of three failed tries: the snapshot becomes the
system again, with the kernel it was running. Not the Files "Undo" of a file change.
_Avoid_: rollback, revert, restore

**Undone**:
What the swapped-out system is called afterwards: kept as a subvolume `@undone-NAME`, with a
note for the shell. Only the newest is kept.
_Avoid_: old root, backup system

**Notification** (undo's):
The critical Notification (see **Notification** in [mars-shell](../mars-shell/GLOSSARY.md))
the shell shows after an update went wrong, with Undo Update and Finish Update (or Keep Trying)
as actions. The Inbox's Notice (mars-inbox) is something else.
_Avoid_: notice, alert, popup, toast

**System update**:
Here, one pacman transaction that changes the system's packages, the thing an undo point is
taken before. In mars-shell it is the Store's **Update all**, or **Update** (`mars-update`),
which runs one first.
_Avoid_: upgrade

**Boot state**:
The small subvolume `@boot-state`, mounted at `/var/lib/mars-boot`, that holds the undo
point's boot image and every note the undo steps leave one another. Snapshots never swap it.
_Avoid_: state dir, cache

**Boot image**:
The single signed file (kernel, initramfs and command line) the machine starts from. The
main one is `EFI/mars/mars.efi`; an undo point keeps a copy of the one it ran on, stored once
per distinct image (by its sum) however many points share it.
_Avoid_: kernel image, UKI (in text for people; fine for the file format), initrd (that is
only the part inside it)

## After an undo

**Held package**:
A package the undone update brought, kept out of every update (pacman skips it) until the
repositories offer a version newer than the one that was undone, or the person installs it
anyway from the Store. "Held" is the code's word; people read **Skipped** (the Store's
Installed page: "Firefox 146.0 is skipped").
_Avoid_: pinned, frozen, blocked

**Install Anyway**:
The Store's way to end the hold on one held package (and the held packages it needs) and
update it now, after a confirm that says the last start with that version failed. If it fails again, the undo takes the computer
back as for any update.
_Avoid_: force install, override
