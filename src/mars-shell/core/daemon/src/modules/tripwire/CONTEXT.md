# tripwire

Asks the person about every group their account gains (INTERFACE 3.5b), so access is never given
in silence: an installer run with sudo that adds them to docker, input or wheel. The root half is
`/usr/lib/mars/root/tripwire` (`root/etc/mars/tripwire` in the checkout; its docstring is the
reference: what it watches, its state, its answers); the sheet is `ui/qml/tripwire`.

## Who does what

- Root watches. `mars-tripwire-scan.path` starts `/usr/lib/mars/root/tripwire scan` when
  `/etc/group` or `/etc/gshadow` change, and the scan service runs at boot too. A group gained
  becomes a change in `/var/lib/mars-tripwire/users/UID/pending`; the first scan records what is
  there and asks nothing, and a new account's groups are taken as made.
- Core only follows that file (`StateFileWatch`, which also picks up the folder when the first
  scan makes it after core started) and shows one prompt row per change. It never decides what counts as a change: a second
  core, the next login, a restarted module all show the same list, and an answer from any of
  them ends it for all.
- Answers go to `mars-tripwire.socket` (`/run/mars/tripwire.sock`, one root process per
  connection, `util/root_socket.rs`): `confirm GROUP` or `undo GROUP`. Root takes them only for
  the caller's own uid (SO_PEERCRED) and only for a change waiting in that account's file, so
  undo can only ever take this account out of a group it was just given. Root answers in fixed
  codes (`ok confirmed`, `refused not-pending`, `failed undo`...); `serving.rs` words each one,
  so root's English or gpasswd's stderr never reach the person.

## Why it looks like this

- A question, not a notification: it can't be swiped away. The rows stay in `prompts` until
  answered and put away, and the file stays until answered, so the sheet comes back at the next
  login and after the lock. Escape does nothing and Enter is bound to nothing, so no key held or
  typed into the wrong place answers it.
- "Can't be dismissed" holds only while root can take the answer. A row whose answer failed (no
  socket, no answer, a refusal or failure code) is in `failed`, and `prompt.cancel` on it sets it
  aside (the sheet's Later) instead of trapping the person. The rule is per row, so a row
  answered meanwhile changes nothing for it; a row still `asking` was never tried and stays. A
  set-aside row comes back once a change it hasn't seen is waiting, or at the next core start;
  the list shrinking as other rows are answered doesn't bring it back.
- After `refused not-pending` core reads the pending file again at once, so a change answered
  elsewhere goes instead of sitting in `failed`.
- An observing (dev) core publishes no rows at all and refuses every command: it can't take an
  answer, and a sheet it can't answer would hold every output.
- Undo needs no password: leaving a group only takes access away. The most a program running as
  the person can do with it is take back a group the account was just given.
- Notes say only what is certain. Whether this login already has a group can't be told from
  core's own groups (sg/newgrp use a listed group without a new login, a lingering user manager
  keeps old ones), so nothing says when it takes effect; after Undo the note says that anything
  already started with it keeps it until logout.
- Mars's own adds (root/apply.sh's input and network) are told to root first with
  `tripwire expect` (`added_on_purpose` in apply.sh), so they are not asked.
- Only member lists count (`/etc/group`, and `/etc/gshadow`'s, which newgrp reads). A changed
  primary group (`usermod -g`) is not followed: undoing it would mean `usermod -g` back, which
  rewrites the group of every file in the home folder as root.

## Limits (a tripwire, not a lock)

- Root can stop the watcher, or write the state files first.
- Any program running as the person can answer Confirm for them over the socket. Anything that
  could add the group already had root, so this is accepted, not closed.
- Who made the change isn't shown: the path unit runs after the process that wrote `/etc/group`
  is gone.

## Not covered yet

- The same watch on `/etc/sudoers.d`, polkit rules (`/etc/polkit-1/rules.d`,
  `/usr/share/polkit-1/rules.d`), udev rules and new setuid or setcap binaries.
- A primary group change, a new administrator account, and who did it (sudo's journal lines for
  the moment the file changed).
