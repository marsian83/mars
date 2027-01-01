# mars-installer

The installer's engine (`engine/`, binary `mars-installd`) and its wire types (`proto/`). The
graphical front end will be a host in `src/mars-shell/ui` drawn by the shared design system; the
text front end will be a crate here. Rust rules: `src/mars-shell/core/RUST-RULES.md`; the lint
set and `rustfmt.toml` here are copies of that workspace's.

## Rules the code is held to

- Nothing writes before Confirm. Scanning and planning only read: `lsblk`, `blkid -p`, and the
  engine's own read of partition tables.
- Fail closed: a tool that fails, output that doesn't parse, a partition that can't be read all
  mean "can't tell", and "can't tell" refuses the disk (`Refusal::CantTell`).
- Refusals are codes, never sentences; the front ends own the words.
- Every external tool goes through `runner::Runner`: `RealRunner` on a machine, `FakeRunner` in
  tests with replies keyed by the exact command line.

## Facts the code can't show

- `blkid -p` exits 2 both for "no signature" and for a device it could not open (permission
  denied), and 8 for several signatures at once. Only exit 2 with nothing on stderr is unknown
  data; everything else is "can't tell". The raw disk is probed too: firmware RAID metadata (isw,
  ddf) sits at the end of the disk, outside every partition.
- In use is asked several ways: `lsblk`'s tree (it lists dm, md and LVM devices under every device
  they sit on, so it names the holder), `/proc/self/mountinfo` matched by device number or by
  source (Btrfs mounts carry an anonymous `0:N`), `/proc/swaps`, loop backing files; and last the
  kernel's own answer, an `O_EXCL` open (`devices::Devices`), which fails with `EBUSY` for a mount
  or holder in any mount namespace and is checked to be the scanned device. A disk's own check
  covers only what sits on the raw disk; each partition is checked and named by itself.
- `Disk.model` is never empty, since both front ends put it in sentences ("Erase the …?"): a disk
  that reports no model (virtio disks never do) is "Virtual disk" or "Unnamed disk".
- `Disk.whole` keeps one refusal, the first found, so beside plans never read it. `scan_for_beside`
  also returns a `BesideView`: per disk the refusals that are not about one partition being in use
  (a size under the whole-disk minimum is ignored), and every partition's own in-use refusal
  (mount, swap, holder, `O_EXCL`; the raw disk's own `EBUSY` only counts when no partition explains
  it). The plan gates and `scanned_disk_now` ask the same `BesideView::refusal`: a busy neighbour
  is no obstacle, a busy shrink target is. Two disks sharing a disk GUID, or any two partitions
  sharing a PARTUUID, are `Refusal::SharedId`. Every "find the planned disk again" goes through
  `Scan::find_again` (id, disk sequence number and, once planned, the path).
- A tool that mounts under `work_dir` first unmounts what an earlier try left at that place
  (`scan::unmount_if_mounted`, read from mountinfo). An unmount that fails after a neighbour was
  read leaves its Linux root "can't tell"; one that fails after an error is added to that error's
  `stderr_tail` (`noting_cleanup`), never dropped.
- A Btrfs neighbour with no system at its mount root is read from every top-level folder that has
  an os-release (`@`, `root`, `@rootfs`): the first names it, and the facts of all count.
- A neighbour's swap file is looked up through the fstab line that mounts the file's folder: on
  its root filesystem, or in a Btrfs subvolume beside it (`subvol=`). On any other mount it is
  "can't tell"; a file that is gone isn't hibernated.
- The live medium is found by whichever the boot left: the device mounted at `/run/archiso/bootmnt`
  (the ISO 9660 volume, or a file-copy stick's FAT partition; also behind a dm mapping, as the tree
  shows it under the stick), the one mounted at `/run/archiso/img_dev` (the partition holding the
  ISO file when a Ventoy stick started Mars: see src/mars-iso CONTEXT.md), or the kernel arguments
  `archisosearchuuid=`, `archisolabel=`, `archisodevice=` and `img_dev=` (the disk holding an ISO
  file), which still name it after `copytoram`.
- A plan is always made from a scan taken that moment (`plan_whole_disk_now`), never from one the
  front end looked at earlier; the request names the disk by id and by the disk sequence number the
  person saw, so a disk replugged since (same name, new sequence) is refused. The plan carries the
  disk's path, model and size for Review to show, and from a fingerprint measured on the device
  opened `O_EXCL`: `fstat` gives the device number, `/sys/dev/block/M:m/diskseq` the disk sequence
  number (the kernel gives every newly attached disk a new one, so an identical disk replugged
  under the same name and number still differs), the `BLKSSZGET`/`BLKPBSZGET` ioctls the sector
  sizes, the end of the device its size. All of it must equal the scan. Clean cached pages are
  dropped first (`fadvise DONTNEED`), so the table is read from the disk.
- The table hash covers the first and last MiB and the GPT entry arrays where the headers put them,
  so a table change or a new signature at either end changes it. The parsed table is compared with
  the kernel's partitions (number, start, size); on MBR only the primaries, since logical
  partitions sit in a chain the reader doesn't walk. If they differ the kernel hasn't read the
  table, its in-use answers are about something else, and no plan is made. A damaged GPT can't be
  compared and is still offered for erasing: that is the disk people most need to wipe, and the
  scan of that moment is what Review shows.
- Tables are classified the way the kernel reads them: no `55AA` or a boot flag other than
  `00`/`80` means no MBR (a filesystem written over the whole disk), a slot is used when it has
  sectors, a protective `EE` slot sends it to the GPT, and a hybrid MBR still yields its GPT
  (marked `hybrid_mbr`, which beside plans refuse).
- Every firmware RAID type libblkid knows (`*_raid_member` other than Linux md) and any unknown
  type with `USAGE=raid` is firmware RAID and refused.
- Disk ids come from the WWN, else the serial, else the kernel name. Some drives share a WWN or
  serial, so two disks with one id are both refused (`Refusal::SharedId`).
- Tools are run by absolute path with a cleared environment (`PATH=/usr/bin`, `LC_ALL=C`).
- A whole-disk plan: GPT, a 2 GiB ESP at 1 MiB (`mars-efi`), the rest a "Linux root (x86-64)"
  partition named `mars-installing` until the install's last step, with GPT attribute 63 (no-auto)
  so no other system's gpt-auto generator mounts it. The root ends on a MiB boundary before the
  backup GPT. mars-undo expects this layout.

## The socket and its sessions (`engine/src/server`, `state/sessions.rs`)

- One JSON object per line, at most `MAX_REQUEST_BYTES` (64 KiB); a longer line, a line cut off by
  a hangup, or a line that isn't JSON with an `id` hangs up that connection only. A line with an
  `id` the engine can't read gets `reply{refused: bad_message}`. Blank lines are skipped.
  `server/line.rs` reads lines into one zeroed buffer and wipes each line once handled, so a
  passphrase never lingers in a reader's copy.
- `ClientMsg::from_line` reads a request that carries a secret (`check_passphrase`, a `user` or
  `disk_passphrase` answer, `repair` `unlock`) by its `t` and kind first, then its body straight
  from the line, so serde's buffering of tagged enums never copies it. `Secret` itself takes the
  JSON text of its string (serde_json's raw value) and undoes the escapes into its own zeroed
  buffer, so serde_json's scratch never holds an escaped secret either.
- At most 32 connections, 8 per uid; more are closed at once. A failed `accept` is logged and
  retried after 200 ms, never ends the server.
- Peers are checked with `SO_PEERCRED`: root or the `mars-live` group (`serve`), the own uid
  (fixture mode, socket 0600). `mars-installd serve` takes its socket from systemd (`LISTEN_PID`
  must be ours, `LISTEN_FDS=1`, fd 3, checked to be a socket).
- `hello{proto, role}` first (`hello_first` otherwise), with `proto` = `PROTO` = 2. The role is
  `gui` or `text`, or `test` in a build with `test-hooks` (`unknown_role` otherwise). The first
  connection to say hello is the **controller**; later ones watch until they send `take_control`,
  which moves control at once (the old controller gets `control{yours: false}`). Only the
  controller's commands run (`not_controller`); `check_passphrase` answers only the asker.
- A welcome is: the reply, `control`, the full `state`, then the facts a newcomer missed:
  `catalog{keyboards, zones, locales}` (always, first), then the scan, the current plan, the
  unfinished install and `log_targets{targets}` once known. After that state changes go out as RFC
  7396 `state_patch`es computed with `mars_core_proto::patch::diff`, so everything that changes
  while nobody asks lives in `state`: `failure` (absent when none), `busy` (what the engine waits
  on: `unlock`, `lock`, `rollback`, `unfinished_action`, `scan`, `shrink_check`, `power`), `medium`
  (`checking`, `passed`, `failed`), `shrink_checks` (keyed `"<disk>/<partition number>"`, each
  `running{progress?}`, `done{min_keep_bytes, max_keep_bytes}` or `failed{why}`) and
  `passphrase_same_as_login`. An `Option` field is left out when empty, never `null`, because a
  merge patch reads `null` as "remove".
- `catalog` holds `{layout, variant, name, console_keymap}` keyboards and
  `{id, country_code, names}` zones, most people first. `names` is what a search finds a zone by, in
  plain form (`plain_name`), in the order matches rank: `countries`, `codes` (IST; only typed whole),
  `states`, `partial_states` (mostly in another zone), `cities`. They come from the shell's city
  list (`src/mars-shell/core/places`, its CONTEXT.md) and tzdata's links, which hold former names such as Asia/Calcutta. The GUI ranks with its
  own copy of `ZoneNames::rank` in `InstallZone.qml`; a `keyboard` or `timezone` answer must be one of them (the keymap must be that keyboard's
  `console_keymap`). `log_targets` is sent to everyone again each time the list is made: after each
  scan and whenever the disks in use change (the plan's disk, an unlocked Mars, the unfinished
  install); a list that can't be read offers nothing.
- `suggest_names{full_name}` answers only the asker with `suggested_names{id, username, hostname}`
  (NFKD, accents dropped, lowercase `[a-z0-9-]`, from the first letter; an invalid or reserved
  result is `""` and the hostname `mars`, otherwise `<username>-mars`), then the reply. `try_mars`
  (booting, scanning, reviewing) leaves the installer for the live session.
- `log_report` (every phase, never `busy`) answers only the asker with
  `log_report{id, text, link}`, then the reply; an unreadable log refuses it `step_failed`. `text`:
  the install log, times as UTC `HH:MM:SS`. `link`: `https://getmars.dev/r#1.` + unpadded base64url
  of raw DEFLATE of the summary (`log_report/summary.rs`: title, version, DMI machine, failure,
  tool, indented stderr tail, `--- log`, newest log lines without times), at most `LINK_BUDGET` =
  600 bytes: the oldest log lines go first (down to one), then the oldest stderr lines, the last
  log line, then the text's end. Both are redacted (`mars-redaction`,
  src/mars-shell/core/redaction, shared with Settings' reports; `log_report/wire_words.rs` is what
  the engine keeps): every user name, full name, hostname and Wi-Fi name the install was given (an
  answer changed later still counts), and each Wi-Fi name's iwd file stem (`=hex` when not
  plain), as whole words (kept inside an engine wire name such as `machine_packages`) become
  `<user>`, `<name>`, `<host>`, `<wifi>` (never `mars`), `/home/X` `/home/<user>`. MAC and IP
  addresses, e-mail addresses, UUIDs, serial numbers and disk names go the same way, by their
  shape.
- A failure is `{code, step, disk_effect, detail, actions}`. `detail` carries a `reason` code or
  the failed `check`, the `tool` it ran, `exit_code` and `stderr_tail`; never prose. Actions are
  `retry`, `cancel` and `save_log`.
- A slow reader (1024 queued lines, or a write stuck 10 s) is dropped, never waited for.
- The recovery key goes only to the controller. Until it is marked saved the engine keeps it and
  sends it again to each new controller (a hello that gets control, a `take_control`). Its line is
  built in a zeroed buffer (`Outgoing::Secret`) and wiped once written.

## The install state machine (`engine/src/state`)

- Sans-IO: `Install::handle(requester, command)` and `Install::on_event(event)` return `Effect`s;
  `run_engine` sends lines and runs `Job`s through the `InstallSteps` trait. The fixture implements
  it in `fixture/`; the real adapter over `steps/` implements the same trait.
- `validity::accepts` is the one table of which command each phase accepts; everything else is
  `wrong_state`. While the engine waits on a job of its own (`state.busy`: a rollback, an
  unfinished-install action, an unlock or lock, a power action, a restart that waits for a log
  save) all but `log_report` get `busy`.
- `start` runs the medium check (`InstallSteps::medium_check`) beside the first scan; its result is
  `state.medium`. Confirm refuses `medium_unchecked` while it runs and `medium_failed` after it
  failed, so no phase waits on it.
- Shrink checks are tracked per partition: one at a time each (a second ask while one runs is
  answered at once), a result from an older run is dropped, and Confirm stops them all and forgets
  them. Confirm also refuses `busy` while a plan or a scan is being made.
- Confirm checks, in order: plan id (`stale_plan`), digest, the exact typed word, the BitLocker
  tick (`bitlocker_ack_missing` / `bitlocker_ack_not_asked`). A rescan that changes the planned
  disk drops the plan, only while scanning or reviewing.
- Entering Booting with no scan (leaving an unfinished install or repair after a failed scan)
  starts a scan, so Booting always has one on the way.
- After Partition the phase is Asking and the **copy track** (Format, WriteImage, Keys) runs beside
  the questions. Keys are enrolled once Format is done and a valid passphrase is known (typed, or
  the login password with `disk_passphrase_same_as_login`), and replaced when the passphrase
  changes. A keyboard whose keymap is still loading is `checking`, and so is the passphrase until
  it loads. Finish needs every answer valid and, when encrypting, the recovery key marked saved;
  Finish while the copy runs is phase Writing. Applying starts only when Finish was pressed,
  WriteImage is done and no key change runs.
- Each failure says how it resumes (`state/resume.rs`): a failed boot scan retries; a copy-track
  failure retries the whole track or cancels with a rollback; a failed key change keeps the copy
  running and retries only the keys (or cancels with a rollback); a failure from Apply on retries
  from that step and can't be cancelled; a failure before the copy track can only be left. Each
  failure and each rollback gives the work a new run, so the older run's events (`RunId`), such as
  a late recovery key, are ignored; no key or finish job starts while a rollback runs.
- `answer_values` is what the engine recorded, never a secret. `wifi{copy_profile: true}` is
  answered only once iwd was asked which network is connected: its name becomes `wifi_ssid`, or the
  answer is refused `not_connected`; apply copies that named network's iwd profile and fails with
  `wifi_profile_not_found` when it is gone. `copilot` is `skipped`, `dictation` or `right_ctrl`.
- A tick holds only for what it was given for: `accept_untypable` for the keymap it was given under
  (another keymap asks again), the same-as-login `accept_weak` for the login password it was given
  with (a changed password asks again). `disk_passphrase_same_as_login` is refused `untypable` when
  the keymap can't type the login password.
- A failed unfinished-install action (remove, finish) refuses the request with `step_failed`, puts
  the failure in `state.failure` and stays on the unfinished install with its offers. No unfinished
  action runs while repair holds a Mars unlocked. Install again and leave on a record a shrink left
  (`shrink_interrupted`, `shrunk_only`), and `forget` or leave on an unreadable `MarsInstall`
  variable (`unreadable_record`), run through the steps too, which forget the record; until it is
  forgotten the offer stays.
- Restart and power off are refused `busy` while install work runs or a log is being saved. Once
  the phase is Done the finished work no longer counts, so a Restart right after Done is taken
  while the job's end is still on its way.
- The shrink is the critical section (`critical`, no cancel). Retry is a request of its own
  (`retry`).

## Installing into the target (`engine/src/steps`: apply, machine_packages, boot_setup, checks, finalize, done; `steps/target/`)

- `mount_target` mounts the written volume at `WORK/target` as its fstab says (every subvolume with
  `noatime,compress=zstd:1,subvol=`, the ESP at `/efi` with `umask=0077`), after unmounting what an
  earlier try left there. Tools inside it run through `arch-chroot`, which binds the host's `/run`
  without its submounts: `InstallRun`'s files in `/run/mars-install` (pacman.conf, the hook masks,
  the initrd copy) are seen inside, a mount under `/run` is not. So the offline store
  (`/run/archiso/bootmnt/mars/store`, repo `mars-machine`) is bound read-only on the target's empty
  `/mnt` instead, and S11 refuses an image whose `/mnt` isn't empty.
- Files go in through `TargetEntry` (`target/entries.rs`): opened below the target root with
  `RESOLVE_BENEATH | NO_SYMLINKS`, written beside, fsynced, renamed, read back with mode and owner
  checked. An absent entry under a folder that doesn't exist is already absent.
  `Directory` sets its access only on folders it creates; a folder already there whose access must
  change (`/.snapshots`, a mounted subvolume) is an `ExistingDirectory`.
- S10 removes the image's live user `mars` (`userdel --remove`, its home in `@home` with it) before
  making the account, so the account gets uid 1000, then checks that passwd, group and the home are
  gone. The account gets `wheel` (it covers iwd's network group too) and zsh. Its password reaches
  `chpasswd` on fd 3 (`sh -c 'exec chpasswd <&3'` in the chroot), never argv or stdin; root is
  locked. `/var/lib/mars-tripwire/known.json` is deleted, so the tripwire's first scan on the new
  system records the account's groups instead of asking about them.
- The desktop starts at boot as the account:
  `graphical.target.wants/mars-session@<account>.service` links to the image's unit and
  `/var/lib/mars/session-at-boot` is left empty, as `root/apply.sh` leaves it.
- The account gets `~/.zshrc` from `/usr/share/mars/zsh/user-zshrc` unless useradd's skeleton
  already gave it one, so zsh's new-user wizard never opens.
- First-login files, byte for byte: `~/.local/state/mars/welcome.json` = `{"stage":"first"}` and a
  newline, or `{"stage":"first","hidden":["secureboot"]}` when the person said no to Secure Boot
  after the first start (the Welcome's own format: a hidden row keeps its Undo);
  `~/.config/mars/settings.toml` = the `[theme]` table when a scheme was picked, then `[features]`
  / `off = ["dictation"]` (a new machine's default: dictation downloads nothing until it is on);
  `~/.local/state/mars/copilot-key.json` only for a pressed key, `{"version":1,...}` in the field
  order hypr/.config/hypr/copilot-key.lua reads (a device name with `"` or `\` is refused: that
  reader can't take it).
- The state seed: every file under the medium's `mars/state-seed/` (the manifest covers it, so the
  medium check has read it) is copied to the same place under the account's `~/.local/state`, as
  the account's own (0644, folders 0755), streamed and compared with the source after the rename.
  It holds the depth model (mars-iso's `build-image`), so Depth effects start without a download. A
  folder, file or link of anything else stops the step; a medium without the folder seeds nothing.
- Before S11's keyring, the clock is set to the image's `/usr/lib/clock-epoch` (`steps/clock.rs`,
  `date --utc --set=@N`) when it reads earlier: the install is offline, and gpg refuses a key or
  signature made after its clock. mars-iso's `build-image` dates that file to the newest key and
  signature the install checks. A keyring or package step whose error names the clock (a key "in
  the future", "time warp") fails as `clock_wrong`, whose words send the user to the firmware's
  date in place of another USB port.
- S11's pacman.conf: `CacheDir = /mnt/` so packages are used in place (nothing copied into
  `@cache`), `-Sy` fetches only `mars-machine`'s database, which is deleted afterwards. The
  repository is `SigLevel = PackageRequired DatabaseNever`: its database isn't signed (the medium's
  signed manifest covers it) and every package keeps Arch's signature, checked against the target's
  own keyring. `HookDir` masks mkinitcpio's and mars-undo's hooks by name with `/dev/null` links,
  so nothing in the target's `/etc` needs restoring. Afterwards the installed `/etc/pacman.conf`
  must still require a signature on every repository package (`SigLevel` in `[options]` and in each
  repository, `RemoteFileSigLevel`). `LocalFileSigLevel` may be Arch's `Optional`, never weaker: it
  covers only files root hands `pacman -U`, and Mars's repos helper keeps `Optional` there for
  packages built on the machine.
- Boot (S12): sbctl's keys only where Mars's `/etc/sbctl/sbctl.conf` (shipped by root/, never by
  the installer) keeps them in `@boot-state`; the installer only runs `sbctl create-keys`.
  `sbctl sign -s -o …efi.signed` first, because `bootctl install` copies the `.signed` loader when
  there is one; the UKI is signed with `-s`, so sbctl's mkinitcpio post hook signs every later
  rebuild. loader.conf is written after `bootctl install`, which writes its own.
- The image's `/boot` is empty, while the kernel's preset names `/boot/vmlinuz-PKGBASE` (the
  install hook copies it there on every kernel update), so S12 copies
  `/usr/lib/modules/VERSION/vmlinuz` there first and builds only that preset (`mkinitcpio -p`).
- The command line opens the disk by itself: `rd.luks.name=UUID=root rd.luks.options=UUID=tries=0`.
  No `crypttab.initramfs`: a bare `rd.luks.options=` doesn't apply to a device crypttab lists, and
  `tries=0` keeps the passphrase screen asking after three wrong tries. Encryption off leaves out
  `sd-encrypt` and `mars-undo`: mars-undo's own `/etc/mkinitcpio.conf.d/20-mars-undo.conf` adds its hook
  there, so a mars-undo that can't undo on such a disk never gets one.
- `/etc/plymouth/plymouthd.conf` must choose `Theme=mars` under `[Daemon]` (the image sets it); S12
  puts `DeviceScale=1` there before building the boot image, so the theme sees real pixels.
- S13 reads only. Its checks, in order: LUKS header UUID and `isLuks`, the key slots, the table
  against the plan, the subvolume set, fstab (text, then `findmnt --verify` in the chroot), the
  boot image's config (command line, hooks drop-in, no crypttab), the splash, the UKI (PE sections
  via `object`, a certificate table, `.cmdline` (the planned line, then exactly the words of each
  hardware fix's `/etc/cmdline.d/mars-hw-ID.conf`, read from its
  `/usr/lib/mars/hw/cmdline.d/ID.conf` since target reads follow no link), `.uname` present in
  `/usr/lib/modules`, `.osrel` ID `mars`, `etc/vconsole.conf` and the keymap in `.initrd` via
  `lsinitcpio`), the loader (both copies, loader.conf, exactly `mars.conf` in `loader/entries`,
  nothing in `EFI/Linux`, `bootctl list --json=short` naming `mars.conf` as its only and default
  boot entry), `sbctl verify`, the swap file (size, `map-swapfile`), the packages and the update
  stamps. A failure names its `Check`.
- Release (S15): every mount of the root device and the ESP is unmounted, outermost first, with
  `umount --recursive`, until findmnt lists none; the mapper is closed only when its dm UUID is
  `CRYPT-LUKS2-<this LUKS UUID without dashes>-root`. Finalize's order: rename to `mars-root` (read
  back from the table), journal phase `done`, the NVRAM record forgotten if it is this install's
  (`NvramRecord::forget`: by install id, read back after the delete), the log copied to
  `/var/log/mars-install.log` (0600), the on-disk journal deleted, then release.

## The live engine (`engine/src/live`, `steps/write_image.rs`, `medium/`, `calibration/`, `hardware/`)

- `live::start` runs before the socket is served: it refuses while a disk holds swap (zram is
  memory), makes the process non-dumpable, reads the answer rules (themes from the packaged schemes
  in `/usr/share/mars/theme/schemes`, each with the wallpaper its `default_wallpaper` names under
  `/usr/share/mars/wallpapers` when that file is there), takes the ISO build id from
  `archisosearchuuid=`, looks for an unfinished install, and only then sets every disk not in use
  block-read-only. Whatever then writes to a disk first clears the flag on exactly that disk:
  preflight on the target, Finish on the found install, save_log on the picked stick.
  `live/write_access.rs` clears only the flags that were set and puts back exactly those, also when
  the write fails. The disks it set are kept in the system view (`held_read_only`), so a scan still
  offers them: only a disk that is read-only for another reason is refused as read-only.
- The keyboard, time zone and locale lists (`catalog/`) are read from the system: xkb's `base.lst`
  (each layout followed by its variants), the console keymap from `kbd-model-map` (exact
  layout+variant, then layout alone, then the layout's name, then `us`, each checked to exist),
  `zone.tab` plus `UTC`, and `/usr/share/i18n/SUPPORTED`.
- `log_targets` offers partitions of removable or USB disks, not in use by the plan or repair,
  vfat/exfat/ext4, and free to open exclusively; the list is made again from a fresh scan on each
  ask. `save_log` checks the stick is still offered, mounts it `nosuid,nodev,noexec,nosymfollow`,
  writes a new `mars-install-<secs>.log` with `O_NOFOLLOW` and `O_EXCL`, syncs, unmounts and sets
  the stick back read-only.
- `try_mars` stops `mars-installer-session.service` and starts `mars-session@mars.service`; if that
  fails the installer session is started again and the error returned. Restart and power off run
  while the session (and its inhibitor) is still held and drop it only once the call succeeded.
- `LiveSteps` keeps one `Session` per confirmed plan (by digest): the preflight result with the
  logind inhibitor (held until the session is dropped, so power actions drop it first), the
  partitions, the open root, what S8 wrote and what S10 applied. The journal and the temporary key
  sit in their own locks because WriteImage and Keys run at the same time. The journal phase is
  written before each step that has one (Writing, Applying, Boot); Checks finish at Checked.
- Scan, plan and check_shrink go through `plan::{scan_machine, plan_now, check_shrink_now}` with
  the adapter's one `BesideState`. A beside plan is prepared by `preflight_beside` (its NVRAM
  record lives in the session and gets each later phase too), shrunk by `shrink_neighbour`,
  partitioned by `partition_beside`, rolled back by `undo_beside`, and needs a firmware entry
  (`add_firmware_entry_on_shared_esp`).
- A plan that shares Windows' ESP (`BootPlace::WindowsEsp`) gets an XBOOTLDR (`mars-boot`, label
  `MARS-BOOT`) mounted at `/boot` for the UKI and `loader/entries/mars.conf`; Windows' ESP is
  mounted read-only at `/efi` and gets only `EFI/systemd/systemd-bootx64.efi` (the signed copy, no
  `bootctl install`) and `loader/loader.conf` (`timeout 3`). S12 writes them with
  `put_loader_on_windows_esp`: it pictures the ESP (path to SHA-256), journals the picture and our
  files' hashes in the record's `windows_esp` before writing, writes only new files, and requires
  the ESP to read back as the picture plus ours. Each check finds the ESP's kernel name and device
  number once (`CheckedEsp`); the mount uses `/dev/NAME`, never the by-partuuid link, and reads the
  device number again just before every mount. `remove_ours_from_windows_esp` (on failure, rollback
  and Remove) deletes only files whose hash still matches, and folders that did not hold files
  before; it then requires only that our files are gone and the paths outside our folders are the
  same set as before (Windows may have rewritten its own files), so a retry after a partial removal
  succeeds. S13 checks the ESP against that picture, the loader bytes against the signed copy, and
  leaves Windows' own files out of `sbctl verify`.
- S13 on a beside plan requires the table to be the plan's: the two new partitions, every kept
  partition identical to the preflight read, except the shrunk one, which ends where planned.
- Every disk change an install completes goes into the session's `DiskLedger` (in `Prepared`) in
  order: the erase (whole disk, recorded before the first wipe), the shrink (once the table reads
  back shrunk), each new partition (recorded before its write, dropped again if the disk never
  shows it), our files on Windows' ESP (mirrored from the journal) and an added firmware entry. A
  step error's effect is `DiskLedger::told(step, error)`: for Format to Checks, which write only
  inside our partitions, the ledger alone; for Preflight, Shrink, Partition, FirmwareEntry and
  Finalize the ledger plus the step's in-flight change (the error's own effect: `Untouched` for
  none, `ChangedSafely` changes appended, `Unfinished` as given). A beside ledger tells
  `ChangedSafely` with its changes, `RolledBack` once all undone, never "erased".
  `undo_beside(ledger)` undoes in reverse (firmware entry, ESP files, partitions; the shrink stays)
  for a failed Partition, Cancel and the unfinished Remove (whose ledger is rebuilt from the
  journal or the NVRAM record); a failed undo leaves in the ledger what the disk still shows.
- The shrink has no resume: a cut-off shrink can only be left (`ShrinkInterrupted`), so a run
  starts only from the partition as the plan found it. In-place rewrites of the neighbour
  (`ntfsresize`, `resize2fs`, `btrfs filesystem resize`, `e2fsck -p`) are
  `ToolCall::rewrite_in_place`: no timeout and no kill on drop, because killing one mid-way can
  leave the filesystem half-moved. `e2fsck -p` exiting 1 or 2 repaired something: the shrink stops
  and says so (`filesystem_repaired`). `ntfsresize` marks the volume dirty after a resize (Windows
  checks it at the next start), so only reads after our own resize pass `--force`. The btrfs resize
  names the device by `dev_item.devid` from dump-super, and the mount for it must leave fsid,
  devid, incompat and compat_ro flags as they were. A neighbour that doesn't read back after the
  shrink is `neighbour_unverified`, never safe.
- efivarfs makes every variable outside the kernel's known list (our `MarsInstall` among them)
  immutable, so each write and delete clears `FS_IMMUTABLE_FL` first. The NVRAM record carries our
  planned partitions (number, PARTUUID, extent), so an install cut off before the on-disk journal
  exists can still be removed; a removal is judged by the table read from the disk, before the
  kernel is told. The record is removable only from `partitions_planned` on and only while one of
  its partitions is on the disk; before that its phase alone decides. There is one `MarsInstall`
  variable: a beside preflight is refused while any record is there (the unfinished flow resolves
  it first), and each forget deletes only its own install id (Cancel also an unreadable one).
- The firmware entry reuses only an entry labelled `Mars` that starts our loader, so another
  Linux's entry for the same path is never taken over. The firmware is pictured once, at the first
  `EntryWriting`, and that picture only identifies the entries we created; each attempt checks and
  restores against a fresh picture with those entries taken out. A restore that fails is its own
  failure (`firmware_restore_failed`, the start-up order may have changed).
- Power is read by `scan::mains_power` from one folder: `/sys/class/power_supply`, or in a
  `test-hooks` build `/run/mars-install/test-hooks/power_supply` when it exists
  (`SystemView.power_supplies`).
- The `test-hooks` feature (`cargo build --release -p mars-installd --features test-hooks`, the
  vmtest ISO's engine only) also reads `/run/mars-install/test-hooks/pause`: one line,
  `before <step>` (checked as each step starts) or `phase <phase>` (checked after each write of the
  on-disk journal or the NVRAM record that leaves it at that phase, whichever comes first). The
  engine writes `paused` beside it and waits until `pause` is gone. A release build compiles the
  hooks to nothing (`test_hooks/production.rs`).
- B1, B2 and B3 run as their own sandboxed units and leave `medium.json`, `luks.json` and
  `hardware.json` in `/run/mars-install/{medium,luks,hardware}`. The state's `medium` shows the
  check as `medium_check` follows the result file: it holds one system-bus connection, subscribes
  to systemd and reads `mars-medium-verify.service` again on each of its `PropertiesChanged`. The
  unit has ended once it is active, failed, or inactive after running, and also when its condition
  or assert came out false or no start job is queued for it (the job failed or was dropped); ended
  without a result file is `check_not_run`, and 30 minutes without one `took_too_long`. Preflight
  reads it again. A result file that is there but unreadable or corrupt is an error at once, never
  "not done yet"; a corrupt calibration is logged and the default cost used. Keys use the
  calibrated Argon2id cost when there is one; machine packages fail closed without the hardware
  list. The release key is `release.pub`, built in.
- B3's hardware list (`hardware/machine_needs.rs`) is each graphics maker's `gpu-MAKER:` lines of
  packages.txt plus what `/usr/lib/mars/root/hw packages` prints: every hardware fix whose match
  fits (`src/mars-hw`), as mars-hw-ID; pacman adds what it needs. A failing helper fails B3.
- S8 writes the sealed image onto the open root, reads it back, then `btrfstune -f -u`: the live
  root is the same image with the same fsid, and the kernel refuses a second filesystem with a
  mounted one's fsid, so nothing mounts the new one before it has its own. `-f` because btrfstune
  asks before changing the fsid. Then the filesystem grows to the partition, the default subvolume
  becomes the top level (boot names `@` by `rootflags`, and mars-undo swaps `@` by rename, so a
  default pinned to `@`'s id would go stale), and a scrub reads everything a second time.
  `ImageWritten{image_fsid, fsid, scrub_summary}` stays in the session; Checks start by reading the
  root's fsid again and requiring the fresh one and a clean scrub (`check:image`).
- Unfinished installs are judged by `live/unfinished_verdict.rs` from the root partition's name,
  the on-disk journal (read with `mtype`, no mount) and the NVRAM variable. Finish has no
  passphrase on the wire, so it can't re-run S13: the journal phase `checked` already proves S13
  passed, and Finish runs S14, the rename, the variable's deletion and the journal's removal. A
  done journal and a stale variable are removed at start.
- The install log (`/run/mars-install/engine/install.log`, 0600) gets one line per step start and
  end, with the failing tool's call and stderr tail, as `<unix seconds> <text>` lines and never a
  secret; finalize copies it into the target.

## Repair (`state/repair*.rs`, `live/repair*.rs`, `repair/`)

The protocol for the front ends. Every action is `{"t": "repair", "action": {"kind": ...}}`;
the state carries `repair` (absent outside repair) and the phase `repairing`.

- `start` (from booting, scanning or an unfinished install): looks for Mars on every disk (a
  partition named `mars-root` beside one named `mars-efi`, or `mars-boot` where Mars shares Windows'
  ESP: that ESP is then the disk's only one, and none or several is refused). The reply comes once it has looked;
  `repair.found` lists `{disk, model, root_path, encrypted}`. An unfinished install stays
  answerable (`unfinished`) inside repair.
- `unlock{disk, secret}`: `secret` is the disk passphrase or the recovery key, left out for an
  unencrypted Mars. A wrong one is refused `wrong_secret`. Whatever an earlier unlock left is
  released first. The disk stays block-read-only: `cryptsetup open` makes a read-only mapping on a
  read-only partition, so the root partition is writable only while it opens and is set back after.
  When `HibernateLocation` is set nothing is mounted at all; otherwise the top level is mounted
  `ro,rescue=nologreplay` (a hibernated or crashed system's btrfs log is not replayed) in the
  engine's own mount namespace; `repair.unlocked` has `{disk, hibernated, undo_points}`, the points
  read from `@boot-state/history.json` (`{number, when, kind, kernel}`, newest first). One Mars at
  a time.
- While `hibernated` (the systemd `HibernateLocation` variable, or a suspend signature in the swap
  file; a swap file that can't be read counts as hibernated), every write below is refused
  `mars_hibernated`: start Mars and shut it down.
- Every write below goes through `live/repair_mounts.rs`: the read-only top is unmounted (a
  read-write remount would need the log replay), the disk, root and ESP are made writable and
  remembered, the system is mounted read-write, and when the write ends it is unmounted and the
  read-only top mounted again.
- `fix_startup`: rebuilds and signs the boot images and our loader (`set_up_boot`), runs the
  post-install checks, then makes the firmware entry with its snapshot and restore (a journal in
  the engine's work folder, never on the ESP). Where Mars shares Windows' ESP, this and a reinstall
  change nothing unless the system's own fstab names both partitions; our loader and `loader.conf` are then put
  back on that ESP (`put_loader_back_on_windows_esp`: only when they differ, each beside and
  renamed, and the rest must read back as it was), whether or not the firmware still has an entry
  for Windows, and a firmware that takes no entry of ours fails the repair, as there is no removable
  path of ours to start from. Both run with `Scope::Repair`, for a system that has
  been in use:
  - the main entry is rewritten under the name it has: `mars+N[-M].conf` while an update is on
    trial keeps its counter (mars-undo's), so no second `mars.conf` appears; two main entries are
    refused;
  - the kernel is the one a package installed (its `vmlinuz` in pacman's local database; a folder
    kernel-modules-hook kept is not) and, among several (`linux-lts` beside), the one whose preset
    builds `mars.efi`;
  - a splash theme the person chose stays; the swap file is neither made again nor checked;
  - the keymap checked is the system's own `vconsole.conf`'s (`us` when it names none, as
    mkinitcpio does), and the image needs that file only when the system has one;
  - the checks leave out what normal use changes (key slots, splash, swap file, packages, update
    stamps) and allow what use and undo leave: `@old-*`, `@undone-*` and other top-level subvolumes
    beside the layout's, fstab lines beside ours (ours must all be there, compared field by field),
    undo entries and a counted main entry (bootctl's default may be the undo entry, as mars-undo
    means it to be once the update is out of tries), and EFI files that aren't ours unsigned. The
    table is read from the disk itself, so partitions beside ours are the plan's. A fresh install's
    checks are unchanged.
- `undo_to_snapshot{snapshot, when}`: only a listed point (`not_offered` otherwise). Arms the undo
  with the system's own `mars-undo undo-to N` in a chroot, so the next start runs the undo entry
  and its initrd does the swap. While an update is on trial (the main entry counted) only that
  update's own undo entry is armed (`bootctl set-oneshot`). `when: now` arms the same way and the
  engine restarts the machine once it is armed; a log being saved delays the restart.
- `reinstall_keep_files`: writes the image into a scratch subvolume (through a loop device, so it
  gets its own fsid), copies its `@` into a new subvolume, carries the machine's files and the
  people's accounts over (the image's system accounts, the old system's uid 1000-59999 users, their
  groups and their seats in system groups), sets the old `@` aside as `@old-<UTC date>`, puts the
  new one in as `@`, then machine packages, boot, checks and firmware entry as above. `/home` and
  every other subvolume stay as they are. Progress comes as the task's `progress`.
- A failed repair says what it changed: before the swap nothing (`untouched`, the scratch
  subvolumes are deleted); after it `changed_safely` with `system_set_aside{kept_as}` first; from
  the boot setup on, `startup_files_written`. Never `unfinished`: the disk is not erased.
- A task runs alone: `repair.task` is `{job, status}` with `status.state` `running` (with
  `progress`), `done` or `failed` (with a `failure` like the install's). While it runs every other
  repair action, `restart` and `power_off` are refused (`busy` / `wrong_state`).
- `open_terminal`: mounts the system read-write and the engine itself runs
  `arch-chroot <root> /bin/bash -l` (cleared environment) on the first free virtual console from 3,
  switches to it and reports `repair.terminal{open, vt}`, in a scope of its own
  (`systemd-run --scope`). When the shell ends or `close_terminal` comes, the scope is stopped;
  when that fails or the scope isn't registered yet, the shell is killed, then the scope
  (`systemctl kill --signal=KILL`), the shell is reaped within 15 s, and the scope must then be
  gone. Anything left is the terminal's failure (`repair.terminal.failed`). The console is switched
  back and the system unmounted. The unit needs `CAP_SYS_TTY_CONFIG` and `/dev/tty0`, `/dev/tty3`+
  in `DeviceAllow`.
- `leave`: unmounts everything, closes the mapping and checks it is gone, sets the disks it made
  writable read-only, then back to scanning (or the unfinished install). A failed step fails it.
- `save_log` and `log_report` work throughout.

## Fixture mode

`mars-installd --fixture FILE --socket PATH` serves the full protocol with simulated steps.
`fixtures/*.json` hold a `machine` (the scan) and optionally `timing`,
`fail{step, at_percent, code, tool, times, disk_effect}` (the failure says the given effect,
through the same `exact_account` the live engine uses), `medium_fault`, `unfinished`,
`answers{zoneinfo_dir, keymaps_dir, xkb_rules, kbd_model_map, locales, themes, typable_beyond_ascii}`
(the lists are built by the real `catalog`; `locales` replaces the locale list), `recovery_key`,
`network{connected_wifi}` (the network a wifi copy finds connected: `Home` unless given, `null` for
none) and `repair{found, passphrase, hibernated, undo_points, fails}` (`fails` names the repair job
that fails). Shipped: a blank 512 GB NVMe, a Windows 11 laptop with BitLocker (whole offered,
shrink refused) and the same without BitLocker (shrink offered), two disks with the live stick
refused, and a copy that fails at 60 %. Whole plans go through the real `plan_whole_disk`; shrink
plans are made by the fixture. A `log_report` reads a log of each step up to the planned failure,
on build `fixture` and machine `Fixture Laptop 14`.

## Tests

`cargo test` needs `sfdisk` (util-linux): the table tests write real GPTs into sparse files, no
root. `tests/fixtures/*.json` are recorded `lsblk` trees with made-up serials; the scan tests give
the engine a fake `/proc`, `/sys` and `/dev` (empty files stand in for devices). `FakeRunner` and
`FakeDevices` exist only with the `test-support` feature, which the tests turn on through the
crate's dev-dependency on itself. `fingerprint_of` needs a real block device and is tested in the
VM rig. The beside write tests (`tests/beside_shrink.rs`, `tests/beside_writes.rs`) run the real
steps against `beside_support::FakeDisks`, whose table changes when a scripted `sfdisk` runs
(`FakeRunner::when_run`); `FakeRunner::reply_after` gives a tool a new answer once another has run,
so a filesystem reads back smaller after its resize. `mars-installd scan` prints the scan of the
machine it runs on (read-only; unprivileged it can't read partitions, so disks come back as "can't
tell"). `engine/tests/fixture_run.rs` runs the engine over a real socket against the shipped
fixtures. Tests that place root-owned files (`boot_setup_runs_the_whole_disk_sequence…`,
`applying_the_answers_replaces_the_live_user…`) are `#[ignore]`d: run them as root with
`cargo test -- --ignored` in the rig.
