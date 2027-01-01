# drives

Drives, card readers, internal data partitions and connected network shares (INTERFACE 3.1p).
Facts the code can't show.

## Two lists of the same thing

`files.places` builds its own Devices section from `/run/media/$USER` and the gvfs folder
names. Both lists must name gvfs mounts the same way, which is why shares reuse
`files::places::gvfs_device`.

## URIs to paths

`uri_path` gives the path behind a `file://`, `smb://` or `sftp://` URI for whoever was handed
URIs instead of paths: the folder handler (`explorer`, whose CONTEXT.md has the matching
rules), a paste of copied share URIs (`fileops`) and the viewer. It is here because a share's
path is its gvfs mount, and so that `fileops` needs nothing from `explorer`, which sits above
it.

## Zero idle cost

Nothing exists while no `drives.list/*` topic is followed: the first follower opens the
system-bus connection (the UDisks2 mirror) and a session-bus match on gvfs's
`org.gtk.vfs.MountTracker` signals; the last unfollow closes the system connection
explicitly (`Connection::close`), because the mirror's task only notices a dropped receiver
on the next UDisks2 signal, which on a quiet system may never come. Commands open their own
short-lived system connection, so they work whether or not the list is followed.

The list is first published once UDisks2's first answer is in (or there is no UDisks2), so a
new follower's first rows are never an empty stand-in; gvfs shares join when `gio` answers.

Writing files changes no UDisks2 property, so free space is also read when a `fileops` job ends
(`job_news`, a `util::news::News`; no list followed, nothing to read). What another program
writes shows at the next of those: polling for it would keep an idle window awake.

## UDisks2

- Its ObjectManager lives at `/org/freedesktop/UDisks2`, not `/` (`objmgr::mirror_at`).
- The mirror reads with `NO_AUTO_START`: if nothing has activated udisksd yet, the list has
  no UDisks2 rows until something does. Every desktop session starts it through gvfs's
  volume monitor; commands do auto-start it.
- `HintSystem` is true for every non-removable drive's partitions, so it can't tell a data
  partition from the root. System partitions are recognised instead by being mounted outside
  `/run/media`, `/media`, `/mnt` (root, `/boot`, `/home`, swap has no Filesystem), or by
  partition type (EFI system, BIOS boot, Windows recovery and reserved). An unmounted
  internal partition shows, and mounting it asks for admin through polkit (the shell's own
  polkit agent shows the sheet). A non-live profile passes `auth.no_user_interaction`, so a
  test can never start a polkit or PAM conversation (failed ones lock the account).
- An unlocked LUKS partition shows as its cleartext device (whose `Block.Drive` is `/`; the
  drive comes through `CryptoBackingDevice`). A locked one shows with `locked` and no verbs:
  unlocking is not supported.
- Safely remove: unmount cleartext devices before the partitions under them, lock unlocked
  LUKS partitions, then `Drive.Eject` when `Ejectable`, then `Drive.PowerOff` when
  `CanPowerOff`; PowerOff refuses while any block of the drive is in use. The first failed
  step stops the rest.
- `DeviceBusy` comes back as `busy` with `detail.apps`: command names of the user's own
  processes whose cwd or an open fd is under one of the mounts (`/proc`, 200 ms budget;
  `readlink` only, never a stat on the target).

## Network shares: a helper in a child

Connecting runs `mars-mount` (src/mars-mount, installed into
`$MARS_PREFIX/lib/mars/libexec`) as a short-lived child: no GIO in core's address space, nothing
resident after it exits. gvfsd's own D-Bus API (`org.gtk.vfs.*` mount operations) is private
and moves with gvfs releases; the MountTracker signals used for the list are the one stable part.

- Not `gio mount`: it never sets a mount operation's password-save, so gvfs could never keep a
  password, and gvfs's keyring entries differ per backend (sftp adds `authtype`, dav a realm),
  so writing them ourselves would be guessing. `mars-mount` passes the choice on and gvfs saves
  and later looks up the password itself, as for any other GIO app. It also gives the address's
  local folder (`g_file_get_path`), whether the mount is new or was there already.
- One line each way, tab-separated fields with `\\`, `\t` and `\n` escaped: it says `password`,
  `question`, `mounted` or `failed`; core answers `login`, `anonymous`, `choice` or `cancel`.
  Plain lines, not the JSON of `util/helper.rs`: the helper links GIO alone, and a JSON library
  in C for six kinds of line would be a second dependency for nothing. The
  address is its first stdin line, so nothing a user typed lands in `/proc/PID/cmdline`, and a
  password only ever goes to its stdin (`cmdlog.rs` redacts `drives.answer`).
- The helper answers asks later, from stdin, so it stops each ask signal's emission:
  `GMountOperation`'s own handler would otherwise reply "unhandled" from an idle first, and
  gvfs takes that as the dialog canceled.
- A question waits in `drives.connecting` until someone answers (the explorer window named in
  `window` shows the sheet). gvfs blocks the mount on the answer, so the connection has two
  limits: 2 min for each step gvfs takes, 5 min for a person. A step is that long because gvfs
  saving a password into a locked login keyring waits on the keyring's unlock prompt (the
  shell's sheet names gvfsd-sftp) before the mount answers. `drives.connect` gets no reply
  timer from the mailbox for the same reason: those two limits are its bound.
- Canceling writes `cancel`: the helper aborts a question that is up and cancels the mount
  (`GCancellable`), so a slow server doesn't connect after all; core waits 5 s for its last
  line, then drops it (`kill_on_drop`). Its stdin closing does the same.
- Recent servers are only what connected, so a typo never lands there.
- Lists read only the names under the gvfs folder (that folder is gvfsd-fuse's own root and
  answers from memory); nothing inside a share is ever stat'ed. A dead server would hang a
  stat for minutes in uninterruptible sleep. Free space is probed for UDisks mounts only, off
  the module task, one probe per mount; a probe past 2 s marks the row `busy` until it returns.
- Disconnect: `gio mount -u`, 10 s, then `gio mount -u -f`, 10 s, then `stalled`.
