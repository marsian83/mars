# secureboot

Turning Secure Boot on (INTERFACE 3.25g): the Welcome's first setup row and Settings >
Firewall's Secure Boot row. Facts the code can't show:

- It serves the installer's boot layout only: systemd-boot and the boot image at
  `/efi/EFI/mars/mars.efi`, re-signed after updates by sbctl's pacman hook with the machine's own
  keys: the installer makes them, and the helper makes them when it enrols on a machine that has
  none (never keys made once for every machine). Until then the image is unsigned, so the row
  applies wherever the image is there, not only where it is signed. sbctl stays out of packages.txt for that reason: only machines the installer
  made have the layout. The helper's status answers with or without sbctl (`sbctl` in it):
  without it and without our keys in, no row; with our keys in, the row stays and says updates
  won't be signed until sbctl is back (its pacman hook is what signs them), and only `enroll`
  is refused. BIOS boots and firmware without Secure Boot never ask the helper at all: no
  `SecureBoot` variable. Keys are enrolled after the first good boot, so the person turns it on
  from the running system rather than the installer risking a machine that won't start.
- `SecureBoot`, `SetupMode` and `OsIndicationsSupported` are read here, as the user: efivarfs
  lets anyone read a variable (4 attribute bytes, then the value; a u64 for the last, whose bit 0
  says the firmware can be asked to open its settings at the next start, which `systemctl reboot
  --firmware-setup` needs). That bit is published as `firmware_setup` from the last read. Whether the image is there, whether the
  firmware's platform key is sbctl's and whether Windows shares the ESP (`other_os`) need root
  (the keys folder is root's, and so is the ESP's vfat), so they come from `/usr/lib/mars/root/secureboot status`
  over `/run/mars/secureboot.sock` (`mars-secureboot.socket`, one process per connection,
  `util/root_socket.rs`), which answers anyone.
- Zero idle cost: at start only the variables are read, and only to know whether the helper can
  matter. A variable that can't be read, at start or later, is a failed read (`unavailable`),
  never "doesn't apply": the firmware stays unknown (`Tracked`'s firmware is `None`), so the next
  follow or `secureboot.read` reads it again with the state, and an enrolment reads it first.
  Only a firmware read without a `SecureBoot` variable stops further reads. The helper is asked when a client starts following the topic (Settings >
  Firewall) or with `secureboot.read`, which the Welcome's module sends while it follows its
  rows and sees the topic unread, and once more each time it opens while the topic shows a
  failed read (a first read that failed would otherwise hide its row all session); nothing
  polls. A machine whose Welcome is finished and whose
  Firewall page nobody opens never starts the helper. Reads asked while the first read runs are
  that read; one asked during a later read runs once after it. No read runs during an
  enrolment, which reads the state again when it ends; a read running when one starts is dropped,
  since the enrolment's own read comes after it. An enrolment that ended without an answer (its
  task stopped) says so in `message` and reads again. Turning on where the firmware has no
  `SecureBoot` variable is `unavailable` before the helper is asked.
- A failed read keeps the last state read (so a row once shown stays) and says why in
  `unavailable`, as the firewall module's `Known` does.
- Pending is told apart from off by the platform key and the boot: after enrolling, the firmware
  leaves Setup Mode (some keep `SetupMode` at 1 until the next start, so keys put in this boot
  win over Setup Mode), and until its Secure Boot switch is on (many firmwares turn it on by
  themselves at the next start) `SecureBoot` stays 0. The helper compares the `PK` variable with
  sbctl's own PK certificate, and keeps the boot id of a successful enrolment in
  `/var/lib/mars-secureboot/enrolled`: in that boot the keys are pending a restart; in a later
  boot with Secure Boot still off, the firmware didn't turn it on by itself (`switch_off`), so
  the row restarts into the firmware settings to turn it on there. On is on whoever's keys did
  it; only the image says it is Mars's layout.
- sbctl's keys, GUID and files_db live on the `@boot-state` subvolume
  (`/var/lib/mars-boot/sbctl`, named by Mars's `/etc/sbctl/sbctl.conf`, which
  `root/etc/mars/sbctl-home` installs only where that subvolume is, copying in any state sbctl
  kept in `/var/lib/sbctl` or `/usr/share/secureboot` first and leaving the old copy). A test VM
  found why: with them in `/var/lib/sbctl`, a mars-undo rollback of `@` brought back keys that
  no longer matched the firmware's PK. For the same reason the helper refuses to enrol while
  mars-undo keeps an undo point (`/var/lib/mars-boot/points/N`) whose snapshot
  (`/.snapshots/N/snapshot`) lacks the conf; apply.sh installs it before its own pacman runs,
  so the undo point a setup run's update takes already has it.
  `/var/lib/mars-secureboot/enrolled` stays on `@`: it holds a boot id, meaningless after the
  restart an undo needs.
- The helper never runs `sbctl verify`: sbctl fences itself in with landlock to the ESP, so it
  couldn't read systemd-boot's `.signed` copy or mars-undo's images and every enrol refused.
  It reads each PE file's certificate table and looks for this machine's db certificate there.
  Nor `sbctl sign -s`: on a file our key already signed it says "File has already been signed"
  and records nothing, so the hook would never re-sign `mars.efi` after a kernel update. The
  helper writes files_db itself (sbctl's format, other entries kept, beside and renamed).
- The helper refuses while pacman's lock exists (an update's hooks sign and replace the same
  files) and, once polkit allowed it, makes that lock itself and holds it until it answers. It
  refuses where another system's loader on the ESP carries no signature at all; it never
  signs those. `EFI/BOOT/BOOTX64.EFI` is Mars's to sign only when it is systemd-boot (its
  `.sdmagic` section). Once `enroll-keys` has put the keys in, every failure says the keys went
  in and not to restart. Whether that is still so comes from the helper's status
  (`finished`: with our PK in, every file signed by our db key and listed), so `unfinished`, the
  "Try again" and the missing Restart survive a core restart. Core keeps the failure's words
  ("failed: the keys went in, but …", `EnrollFailure::keys_in`) only for `message`: unlike
  other messages they outlast nobody following and a dismissed password, and go once the status
  says finished or an enrol succeeds. Without them the ui words it itself. An enrol with the keys already in (pending, switch_off, or on)
  finishes the signing and listing without enrolling again; it answers at once, without asking,
  only when nothing is left to do.
- `enroll` takes no arguments: the helper signs and checks only its fixed paths, and polkit's
  `com.marslinux.secureboot.enroll` asks an admin's password every time (`auth_admin`: it
  changes what the firmware trusts), giving up after 3 minutes. A dismissed password is
  `denied` and leaves no `message`; any other failure is the helper's words in a sentence, kept
  in `message` until the next try, the state moving, or nobody following.
- Revocations: sbctl never writes `dbx`, so the firmware keeps whatever revocation list it has
  after its keys were cleared. `--firmware-builtin` adds the firmware's own default `db` and
  `KEK` lists (`dbDefault`, `KEKDefault`) beside the `--microsoft` certificates, so its vendor's
  own signed tools keep starting; sbctl has no way to restore `dbxDefault`. sbctl refuses a
  default list kept in a non-volatile variable (anyone with root could have written it), so the
  helper passes only volatile ones.
- The restarts are session's (`session.reboot_firmware`, `session.reboot`): this module only
  reads and enrolls.
- Core's waits are the ones every root socket shares (`READ_WITHIN`, `PASSWORD_ASK_WITHIN`):
  `mars-secureboot.socket`'s PollLimitIntervalSec and `mars-secureboot@.service`'s
  TimeoutStartSec match the firewall's, and change with them.
