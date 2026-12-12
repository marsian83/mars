# mars-iso

Order, all as root on the builder, with `MARS_ISO_WORK` and `MARS_ISO_OUT` choosing the build's
folder and the ISO's (`lib.sh`; /var/lib/mars-iso/work and /out):

    build-root BUNDLE                 the build root, from Mars's packages and a git bundle of main
    build-image RELEASE_KEY           the system image, sealed and signed (minisign secret key
                                      matching src/mars-installer/release.pub)
    build-iso MOK_KEY MOK_CERT        the ISO, its boot image signed with the MOK

`make-dev-keys` makes the development MOK pair once in `~/.cache/mars/release-dev/`.

The builder needs: mars-keyring and mars-mirrorlist (from [mars]; see below), arch-install-scripts,
archiso 92 and mkinitcpio-archiso (hook pinned by hash in build-iso), syslinux, systemd-ukify,
sbsigntools, shim-signed (AUR), grub 2.14 or later, dosfstools, mtools, libisoburn, cryptsetup (veritysetup), btrfs-progs 6.12 or
later (`--rootdir` with `--subvol`), squashfs-tools, minisign, pacman's `repo-add`, binutils
(objcopy), rust (cargo), git, make, gnupg, libarchive (bsdtar).

## The root is Mars's packages

The build root is an installed Mars, made of packages: build-root pacstraps `base`, the kernel and its headers (DKMS builds the camera's modules),
firmware and microcode, the `mars` meta package, `zen-browser-bin` and `image-packages` into it.
No checkout, no setup.sh: every machine installs from this ISO, and updates through pacman.

- Trust comes from the builder: mars-keyring puts Mars's keys in its pacman keyring with their
  trust (build-root checks the primary key's fingerprint, `mars_key` in `lib.sh`, is there and
  valid), and `pacstrap -K` fills the root's keyring from the builder's keyring packages. [mars]'s
  address is the builder's `/etc/pacman.d/mars-mirrorlist` (mars-mirrorlist), written nowhere in
  these scripts.
- Mars's packages pin exact Arch versions, so Arch's packages come only from the Arch Archive day
  in the current mars-snapshot package, never the live mirrors. build-root reads that file out of
  the package (its own database, signature checked against the builder's keyring) and writes a
  build pacman.conf (`WORK/pacman.conf`): [mars] first (`SigLevel = Required`), then core, extra
  and multilib from the snapshot (`Required DatabaseOptional`: Arch's databases aren't signed).
- A pacstrap's chroot is not a container, so mars-system's and mars-desktop's install scripts do
  their work there (unit presets, sysusers and tmpfiles, the boot image, and the `repos` step that
  gives the root's pacman.conf [mars], the snapshot and Mars's `NoExtract`). build-root checks
  the results it can see (the root's [mars], its mars-snapshot being the one it read, Plymouth
  choosing the mars splash, the mars splash theme).
- Per-account files come from the user unit mars-first-login.service at each session start
  (seeded where missing), so the live user `mars` is a plain `useradd -m`.
- What isn't packaged comes from the bundle's commit: the live layer, the installer's programs
  and the list of machine packages (`root/packages`). The boot splash is the mars-plymouth
  package, which `mars` depends on.

## One commit per ISO

build-root checks the bundle out once to `WORK/src`. Everything the ISO takes beyond the
packages is read from there: `image-packages`, `live/`, the installer's programs
and the seal tool (built by build-image with `--release`), `release.pub`. The scripts themselves
only drive.

The commit also fixes what the build would otherwise take from the clock or make up (`lib.sh`):
`SOURCE_DATE_EPOCH` is its time (mkarchiso's dates, label and ISO UUID, xorriso, mksquashfs, the
image's file times). The image's Btrfs UUID, its dm-verity salt and UUID, and the ISO's name
(`mars-DATE-HASH-x86_64.iso`) come from the build's hash: the commit and `pacman -Q` of the root
(`build_hash`), so a build of the same commit with other package versions ([mars] moved, or
mars-snapshot moved to another Arch Archive day) gets other ids and never writes over an
earlier ISO. Not claimed to be byte for byte: the Rust toolchain the builder has, Btrfs's own
creation times inside the image and the store's database still differ between two builds.

## Per-machine state

Nothing in the image belongs to one machine. build-image resets what every booted system makes
for itself (`machine-id`, the random seed, pacman's keyring: the live layer's
`mars-pacman-keyring.service` makes the live system's at each start, and the installer makes the
installed disk's) and refuses an image holding any other: ssh host keys, systemd's credential secret, keys in `~/.ssh` or `~/.gnupg`, the login
keyring, mars-link's identity, Wi-Fi and Bluetooth pairings, WireGuard keys, sbctl's keys. The
fix for one found is to keep whatever made it from running in the build (a package's install
script, or a step of build-root), not to delete it afterwards.

Settings an installed disk has come from the packages, as on any Mars machine: build-root
makes `/var/lib/mars-boot` before pacstrap, so mars-system's install script finds sbctl's
home. The boot image's hooks of an installed disk (sd-encrypt,
Plymouth, the undo's) are the installer's own drop-in (`10-mars-install.conf`, see
src/mars-installer); the image carries none. The installer's mark
`/var/lib/mars-boot/installer-layout` (on @boot-state, written by the installer's engine) is never
the image's. What the image leaves out of packages is the root's pacman.conf `NoExtract`
(`no_extract` in lib.sh), the same list the live layer and every later update use.

## One image, two uses

The system image is the root an install writes to disk and the root the live system runs from,
so the ISO carries the system once. archiso finds a squashfs at `mars/x86_64/airootfs.sfs`
holding a file `airootfs.img` and hands that file to `_mnt_dmsnapshot`, which the `mars-live`
hook replaces.

- The image is a Btrfs seed with single metadata, shrunk to its files, default subvolume `@`.
  At boot the hook mounts it read-only, adds a device in memory (a sparse file on archiso's
  copy-on-write tmpfs, through a loop device) with `btrfs device add`, and remounts it
  read-write: every write lands on that device, the root's free space is the store's, and
  Btrfs's discards give memory back. `@home` is mounted there too, since after the switch
  nothing knows the file system's devices.
- The installer's writer copies the medium's sealed image, never the live root, and must clear
  the seed flag (`btrfstune -f -S0`) on the disk it wrote before mounting it read-write.
- `airootfs.verity` beside it is its dm-verity hash tree; the root hash is `mars.verity=` on
  the command line, inside the signed boot image on UEFI. The `mars-live` hook replaces
  archiso's `_mnt_fs` to open the squashfs through dm-verity, so every block is checked as it
  is read and nothing reads the whole image at boot. The installer's medium check (B1) still
  hashes every file at idle priority.

What only the live system has is the live layer (`live/layer`). build-iso stages it with the
installer's programs and sway (fetched by build-root with what it needs beyond the image), so
none of those are in the image, and packs it as an image of its own beside the system image:
`mars/x86_64/live-layer.sfs` (zstd squashfs) with its dm-verity hash tree `live-layer.verity`.

- Its root hash is a file in the boot image (`/mars-live-layer.roothash`, put there by the
  mars-live install hook), so the signed boot image is what the layer is checked against. It is
  not on the command line: that comes from mkarchiso's systemd-boot entry, and a file in the
  boot image can't be changed by the words a firmware without Secure Boot passes.
- The mars-live hook's latehook opens it through dm-verity, mounts it, copies it over the
  mounted system image (`cp -a`), then unmounts it and closes the mapping: after the switch no
  device or mount of it is left, and every file of the layer is in the root at its own path.
  A layer that doesn't match its root hash stops the start with the hook's message, as the
  system image does. The copy gives a folder the image already has the layer's mode and owner,
  so build-iso makes every folder of the layer 0755 and root's.
- It is outside the medium's manifest: the installer copies only `airootfs.sfs`, so installed
  disks are the same as before, and the medium check (B1) covers what an install reads.
- Files the boot image itself carries at `/mars-iso/layer` are copied after it: a release has
  none; the VM tests append their guest layer and test engine there.
- The boot image keeps only what finds the medium, checks and mounts the two images and sets up
  the copy-on-write store. In place of mkinitcpio's `filesystems` hook it has
  `mars-live-filesystems`: the same, less the file systems that can't hold a block device's data
  (network, cluster, flash, ecryptfs), which nothing before the switch could mount. build-iso
  checks it carries the layer's root hash and no layer files, and stays under
  `initramfs_limit_mib`. Its bulk is the microcode and the storage and file system modules,
  which mkinitcpio stores uncompressed (they are compressed already); the firmware and shim
  read and check all of it before the kernel starts.

The live boot image is built with `mkinitcpio -c live/mkinitcpio.conf`: with `-c`, mkinitcpio
reads no `mkinitcpio.conf.d` drop-in, so the image's own boot settings (`00-mars-installed.conf`,
sd-encrypt and Plymouth, made for an installed disk) stay out of it.

## Boot

- UEFI has one way in, no menu: shim (Microsoft-signed, SBAT checked at build time) as
  `BOOTX64.EFI`, then as `grubx64.efi` a GRUB build-iso makes and signs with the MOK, then the
  boot image `mars/boot/x86_64/mars-live.efi` (a UKI, signed with the MOK). The first start with
  Secure Boot on stops in MokManager to enroll `mok.cer` from the medium.
- The boot image is on the ISO 9660 side, once. The loaders (shim, `mmx64.efi`, the GRUB and
  `mok.cer`) are on both sides, the same bytes: the EFI partition, which firmware starts
  (xorriso appends it as a partition and as the El Torito UEFI image; build-iso makes it anew,
  about 11 MiB), and the ISO 9660 side's `EFI/BOOT`, which tools that start an ISO from its
  files read. Both reach the same boot image. systemd-boot is removed after mkarchiso made it.
- The GRUB holds only the modules its config needs (ISO 9660, FAT and exFAT, the two partition
  tables, `search`, `chain`, `echo`, `read`, `halt`), the config (`grub-mkimage -c`) and its SBAT
  (upstream's `sbat.csv` plus a `grub.mars` line), all under the MOK's signature, and has no
  shell (`--disable-cli`). Without `normal` the config runs in GRUB's simple parser (one command
  a line, no `if`) and nothing of normal's (crypto, cryptodisk, gettext) is in; `chain` still
  brings `efinet` and `net`. The config searches by the ISO's UUID (`search --fs-uuid`: the ISO
  9660 volume of a written stick, a CD or Ventoy's disk), then by archiso's marker file
  `/boot/UUID.uuid` (`search --file`: also a stick made by copying the ISO's files), the second
  winning when it finds one; both try the disk GRUB started from first (`--hint`), so of two
  sticks whose builds share an ISO UUID (one commit's) each starts its own boot image. That disk
  is the root GRUB starts with: the prefix `()/` names an empty device, which GRUB fills with the
  disk of the one it started from (`hd0` for `(hd0,gpt2)/EFI/BOOT`, `cd0` on a CD or Ventoy's
  disk). Nothing reads the prefix: the config ends in `halt`. It starts the boot image with no
  words of its own (its command line is signed inside it), and otherwise says, after a blank
  line, that the stick's start-up files are missing or failed the check, waits for Enter and
  powers off.
- Under Secure Boot GRUB is locked down and starts the boot image through shim's loader
  protocol (shim 16, GRUB 2.14): shim checks it against the MOK, its own certificate, the
  revocation lists and SBAT before it runs, as when shim starts a file itself. build-iso checks
  both binaries carry the protocol, that GRUB's SBAT generation is at least shim's newest grub
  revocation, the signatures, and that the two sides match; why GRUB: docs/adr/0001.
- BIOS starts no kernel. The ISO stays hybrid, so a BIOS machine starts syslinux from a stick or
  a CD, and syslinux shows one screen: the stick started in legacy (BIOS) mode, Mars needs UEFI,
  restart and pick the stick's UEFI entry in the boot menu (`syslinux.cfg`, written by
  boot-entries). With no BIOS menu to start them, the bare kernel and initramfs never reach the
  ISO 9660 side (build-iso marks mkarchiso's step that copies them done); build-iso checks both.
- `mars-live-generator` starts the graphical installer (tty1). `mars.installer=text`, which only
  a kernel started outside the signed boot image can be given (the VM tests), starts on the text
  installer instead. The text installer waits on tty2 in every mode behind a "press Enter"
  prompt; it also offers the graphical installer and power off, and is where a quit or failed
  graphical installer leads.
- Try Mars is the engine stopping `mars-installer-session.service` and starting
  `mars-session@mars.service` (the two conflict). The desktop's "Install Mars" entry starts the
  installer session again; `50-mars-live.rules` allows that one unit to the live users at the seat.

## File-copy sticks

Rufus's default for a hybrid ISO ("ISO image mode"), like extracting the ISO to a FAT32 stick by
hand, copies the ISO 9660 side's files onto a FAT32 partition (exFAT or NTFS if the person picks
one) labelled with the ISO's label. There is no ISO 9660 volume, so:

- GRUB finds the partition by archiso's marker file (`boot/UUID.uuid`, made by mkarchiso) and
  reads it with its `fat` or `exfat` module; it prints "no such device" for the UUID search
  first. NTFS is not read: no file needs it, and each file system GRUB carries is one more
  parser run on every disk it searches. Rufus's exFAT and NTFS sticks start through its own
  UEFI:NTFS loader, whose exFAT driver isn't signed for Secure Boot.
- archiso's hook, finding no ISO 9660 volume with the UUID, mounts each partition (removable
  ones first) and takes the one with the marker file at `/run/archiso/bootmnt`; the live boot
  image has `vfat` and `exfat` (`mars-live-filesystems`, `mars-live`; the kernel's codepage 437
  and `ascii` are built in). From there everything reads files, as from the ISO 9660 volume: the
  two images through loop devices and dm-verity, the store, the medium check; the installer
  counts the disk mounted at `/run/archiso/bootmnt` as the live medium.
- FAT32 holds files under 4 GiB, no `:` and no two names differing only in case: build-iso
  checks every file on the ISO 9660 side for all three (the system image is about 2.5 GB), and
  build-image names the store's packages with `_` where pacman's names have the epoch's `:` (as
  Rufus would write them), which repo-add then puts in the store's database.
- vmtest's `firmware-file-copy` makes such a stick and starts it with Secure Boot on.

With two Mars sticks of builds sharing a UUID plugged in, GRUB starts its own stick's boot image,
but archiso's hook takes whichever volume with that UUID the kernel lists (a copied stick has
none, so a written one wins). The same build's images match either way; another build's fail
their dm-verity check, and the start stops with the hook's message.

## Ventoy

A Ventoy stick keeps ISO files on a partition of its own (exFAT unless the person chose another)
and, in UEFI mode, starts an ISO's `EFI/BOOT/BOOTX64.EFI` from a disk it makes of the file in
firmware memory. That disk is gone once Linux starts, and Ventoy can't add its own code to the
signed boot image, so Mars finds the file itself:

- The ISO's application id carries `VENTOY COMPATIBLE` (boot-entries; build-iso checks it):
  Ventoy's mark for an ISO that does so. Ventoy then only makes its disk and starts our shim,
  GRUB and boot image as they are; GRUB finds the ISO 9660 volume on that disk (`cd0` to GRUB)
  by its UUID as on a stick of its own.
- Ventoy leaves the file's place in the EFI variable `VentoyOsParam` (GUID
  `77772020-2e77-6576-6e74-6f792e6e6574`, volatile: only a start through Ventoy has it; its
  attributes read 06, boot service and runtime access, and the hook ignores a variable marked
  non-volatile, which Ventoy never sets), 512 bytes laid out in www.ventoy.net/en/doc_compatible_format.html: a checksum, Ventoy's id for the
  stick (bytes 384 to 399 of its first sector) and the MBR's signature, the partition's number
  and the file's path. Its chunk list points into physical memory, which `lockdown=integrity`
  keeps closed, so the file is read through its file system.
- With the variable, the `mars-live` hook's mount handler finds the one disk carrying that id
  (waiting up to `rootdelay`, as archiso does), mounts the partition read-only at
  `/run/archiso/img_dev` (archiso's place for a disk holding an ISO file), opens the file through
  a read-only loop device, checks it carries the ISO's UUID (`archisosearchuuid`) and mounts it
  at `/run/archiso/bootmnt`; archiso goes on from there. A variable that is malformed, a stick
  that doesn't show up or a file that isn't this ISO stops the start with the hook's message.
  Without the variable nothing changes.
- Nothing from the stick is trusted more than from any medium: the two images are opened
  through dm-verity against the boot image, the package store keeps its signatures and the
  installer's medium check reads the same files. The installer counts the disk mounted at
  `/run/archiso/img_dev` as the live medium, so the Ventoy stick is never offered.
- Secure Boot: Ventoy's own shim needs its key enrolled in MokManager, and by default Ventoy lets
  every EFI program it starts run unchecked, but our shim still checks our GRUB and boot image
  against Mars's MOK, which must be enrolled too. Ventoy's `VTOY_LINUX_REMOUNT` option makes the
  SecureBoot variable read 0 to what it starts, which turns those checks off as Secure Boot off
  does.
- vmtest's `firmware-ventoy` makes a stick with Ventoy's own release and installs from it.

## Facts the scripts rely on

- mkarchiso never sees the build root: build-iso gives it a folder of its own (`WORK/pack`)
  whose "airootfs" holds only what its boot steps copy out, and reads the root only in
  read-only containers (the live boot image, the live setup's `--check`). build-image can run
  again after build-iso.
- sway and what it needs reach the live layer through `pacman --root` into a staging root
  holding the image's package database, so the live system's database lists them. A fetched
  package the image already has stops the build.
- A failure in the live boot image (the medium not found, the image or the live layer not
  matching its root hash, any of archiso's own) shows one message on the splash or the console, its reason (a general
  one for archiso's) and "press a key to turn the computer off", waits for the key and powers
  off; `mars.debug=shell` on the command line gives the root shell instead. archiso's saved live
  system (`cow_device`, `cow_label`, `cow_persistent=P`) is refused the same way: the device in
  memory can't be kept.
- `copytoram=n` (forced by the mars-live hook): archiso would copy an image under 4 GiB into
  memory and unmount the medium, which takes the package store and the medium check with it.
- The copy-on-write store is half the memory (the mars-live hook) unless `cow_spacesize=` is
  given; memory is used only as it is written. Logs (`/var/log`) and the live user's
  `~/.cache` are capped tmpfs, and the root is remounted `noatime,commit=120`.
- `pacman -Sw` keeps each package's `.sig`, which `repo-add --include-sigs` puts in the store's
  database; the packages keep Arch's signatures, checked by the installed system's keyring.
- The `gpu-MAKER:` packages are what `root/packages` lists on a made-up sysfs with one chip of
  each maker beyond what it lists on one with none, so the builder's own graphics never count;
  every maker's go in the package store, downloaded by the builder's pacman on the root's
  database (`pacman --root -Sw`), as sway is for the live layer.
- The state seed (`mars/state-seed/` beside the store, in the manifest): what the installer
  copies into the new account's `~/.local/state` (rooted there so no name on the medium starts
  with a dot, which a file-copy stick could lose). `build-image` puts the depth model there as the depth module's
  `model-pin` names it, downloaded once into `MARS_ISO_CACHE` and checked against the pin at
  every build. It costs the ISO its 99 MB (a model's weights barely compress) and saves a
  download at the first start of every install.
- The live user starts with dictation and depth off (both download gigabytes, here into memory):
  the live setup writes its `settings.toml` and makes its state folder at each start, as the
  user and before its first session, so mars-first-login seeds around them and the Welcome stays
  out.
- The installer session is sway, not Hyprland: Hyprland finds no renderer on qxl, vboxvideo or
  the firmware's framebuffer (`/usr/lib/mars/root/session-display`), where sway draws with pixman, and the
  keyboard step must switch the layout while the session runs (`swaymsg input`), which a
  kiosk compositor such as cage can't.
- The graphical installer is the image's own `/usr/bin/mars-ui installer`, run as mars-live and
  reading the packages' files in place: the schemes (`/usr/share/mars/theme/schemes`, read by the
  engine), the Welcome's planet (`/usr/share/mars/welcome`) and the wallpaper the Mars scheme's
  `default_wallpaper` names under `/usr/share/mars/wallpapers`. The live setup's `--check` (run by
  build-iso) and every live start check they are there.
- It waits for the display's driver only while a PCI display device has a driver bound or one
  that matches (`wait-display`, at most 90 s, saying so on the splash after 3 s).
