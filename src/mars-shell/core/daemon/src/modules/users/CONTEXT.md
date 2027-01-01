# users

Settings > Users (INTERFACE 3.25c). Facts the code can't show:

- Accounts are accounts-daemon's (`org.freedesktop.Accounts`, package `accountsservice`). It is
  D-Bus activated, so calls go without `NoAutoStart` and nothing needs enabling. Every call
  goes through `util::bus_call::answered` with `Call::may_ask_password`
  (`AllowInteractiveAuth`): polkit decides, and an ask is drawn by core's own agent
  (polkit/). Your own name and picture are `change-own-user-data` (no ask for the active
  session); the Administrator switch and someone else's password are
  `user-administration` (an admin password ask, every time: root/etc/polkit-1's
  50-mars-accounts.rules takes back accounts-daemon's five minutes). Adding and removing go through
  Mars's own root helper instead (`root_half.rs`, `/usr/lib/mars/root/people`), so one password covers making the
  account and setting its password. A refused or cancelled ask comes back as
  `PermissionDenied`, answered as `denied` (`CmdError::from(&CallError)`). Reads have 10 s; calls
  that may draw an ask have 5 minutes.
- For a non-admin, Settings shows adding and the Administrator switch disabled, with a line saying
  an administrator can, and leaves out setting a password and removing; polkit still decides if a command arrives anyway.
- Administrator is accountsservice's account type 1, which on Arch means membership of `wheel`.
- "me" is `FindUserById(getuid())`; `others` is `ListCachedUsers` without me and without
  system accounts. The whole listing is read again on any signal of the service (`Changed`,
  `UserAdded`, `UserDeleted`), after a 50 ms quiet gap, and only while a `users/*` topic is
  followed: no connection, match rule or read before the first open, and all of it is dropped
  with the last close. Acting commands run as tasks beside the loop, since a polkit ask can
  wait minutes. `users.remove` and `users.set_admin` take one shared turn (a mutex the listing
  owns), each reading the listing and checking the last administrator inside it, so two at
  once can't both pass the check.
- `SetIconFile` copies the file into `/var/lib/AccountsService/icons/NAME` (world-readable;
  the topic's `picture` is that copy, so the path never changes when the picture does). With none
  set it is `~/.face`, which nobody else can read: for the others that is told as no picture.
  accountsservice refuses a file over 1 MB, and nothing that shows the picture reads a photo's
  EXIF orientation, so a larger or turned one is decoded with `mars-picture`,
  shrunk to 480 px on its longest side, turned upright and saved in the runtime dir under a name of its own per
  call (PNG if it has alpha, else JPEG), then deleted. After it took the file, the file given
  to it is also copied to `~/.face`, which login screens and some apps read. Where that is a link
  to a picture of the person's, the copy takes the link's place and their picture stays. The lock screen
  shows pictures and names only with two or more people.
- Your own password is changed by running `passwd` (no arguments: the caller's account) with
  its stdin piped and stdout and stderr on one pipe, in the C locale, so PAM checks the current
  password and the system's password rules apply. Each answer is written only after its
  prompt shows (`Current`, `New`, `Retype`): PAM's text conversation reads one `read()` per
  answer, so lines sent ahead are lost. A prompt asked a second time means the last answer was
  refused (`BAD PASSWORD: …`, a mismatch): core stops `passwd` and answers with its last line,
  instead of retrying. A non-zero exit right after the current password whose last line is
  PAM's `Authentication failure` or `Authentication token manipulation error` is
  `wrong_password`; any other is `refused` with that line (`password unchanged` skipped).
  The PAM stack is root/etc/pam.d/passwd: system-auth plus `pam_gnome_keyring.so
  use_authtok`, so the login keyring's password follows only if it was the old login password.
- Passwords are taken out of the command's args (`Value::take`) into `Secret`, which zeroes its
  bytes when dropped; the line written to `passwd` and libcrypt's work area are `Secret`s too.
  The socket's read buffer and serde's parse are outside reach. cmdlog redacts `users.password`
  (`old`, `new`), `users.add` and `users.set_password` (`password`). No error message carries a password: they are
  `passwd`'s own lines or accounts-daemon's. cmdlog builds the logged args field by field and
  never copies a secret field.
- A new account's password goes to the root helper already hashed: yescrypt with libxcrypt's default cost, from `libcrypt.so.2` loaded at the call
  (`crypt_gensalt_rn` draws its own random bytes; `crypt_rn` gets a 16-byte aligned work area,
  and a hash not starting `$y$` is refused). It is hashed before the helper is asked, so a hashing
  failure leaves no account behind; the helper takes an account it can't finish away again.
- `users.set_password` hashes the same way and is for others only: your own goes through `passwd`,
  which asks for the old one and moves the login keyring along. Theirs stays locked by the old one.
- `last_sign_in` is accounts-daemon's `LoginTime`, which it reads from `/var/log/wtmp`: 0 (nobody
  signed in, or the log is newer than the last time) is null.
- `users/lock` is `users/all` for the lock screen: with one account that can sign in (`util/people.rs`
  reads /etc/passwd) it is empty and accounts-daemon isn't started for it.
- An account whose name can't be a systemd instance and a file name (`util/people.rs`,
  `names_a_desktop`; root's `mars_people.NAME` is the same rule) is listed in Settings but not on
  the lock screen: root would refuse to start its desktop.
- `users.show` and `users.set_first` go to `/usr/lib/mars/root/desktops`; `first` is read from its
  /var/lib/mars-desktops/first, and a name that is no account any more reads as null.
- The root helper makes accounts itself (`useradd`), under a uid nobody here had before: what
  someone removed left outside their home (logs, crash dumps, temporary files, other disks) keeps
  their uid. accounts-daemon can't be told one, and notices the account by itself.
- A home folder becomes root's, mode 700, before the account goes, kept or not. A removal cut off
  after that is undone when its person's desktop next starts, or finished by removing again. Adding
  the same user name gives a kept folder back. Any other folder
  already there refuses the new account.
- What the helper must remember (whose a kept folder was, the highest uid given, what is still
  being deleted) is in /home/.mars-people, beside the folders it is about: undoing an update puts
  /etc and /var back but not /home. An account such an undo took away leaves a home whose uid
  nobody has: adding the name gives it back, and that uid goes to nobody else. One change of the
  accounts runs at a time.
- Removing keeps the home folder unless `delete_files` is true; then the root helper deletes it
  once the account is gone (nothing they own elsewhere). What they left running is ended first,
  and `still-running` is its answer when something won't. Core refuses removing
  yourself, changing your own Administrator switch, and removing or demoting the last
  administrator (`refused`), reading the listing fresh for each.
- accounts-daemon runs `userdel -f`, which skips userdel's own refusals, so core makes them before
  it asks: nobody signed in (logind's user state `online` or `active`; `lingering` isn't) is
  removed, and a home folder goes only when they own it and no other account's is it or in it.
