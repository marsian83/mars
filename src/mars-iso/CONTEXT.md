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
sbsigntools, shim-signed (AUR), mtools, libisoburn, cryptsetup (veritysetup), btrfs-progs 6.12 or
later (`--rootdir` with `--subvol`), squashfs-tools, minisign, pacman's `repo-add`, binutils
(objcopy), rust (cargo), git, make, gnupg, libarchive (bsdtar).

## The root is Mars's packages

The build root is an installed Mars, made of packages: build-root pacstraps `base`, the kernel,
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
  choosing the mars splash) and presets ghostty's user unit, installed after mars-desktop ran
  its preset.
- Per-account files come from the user unit mars-first-login.service at each session start
  (seeded where missing), so the live user `mars` is a plain `useradd -m`.
- What isn't packaged comes from the bundle's commit: the boot splash's theme
  (`src/mars-plymouth`, installed before pacstrap so the packages' scripts find it), the live
  layer, the installer's programs and the list of machine packages (`root/packages`).

## One commit per ISO

build-root checks the bundle out once to `WORK/src`. Everything the ISO takes beyond the
packages is read from there: `image-packages`, `live/`, the boot splash, the installer's programs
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
makes `/var/lib/mars-boot` and installs the boot splash before pacstrap, so mars-system's install
script finds sbctl's home and the splash. The boot image's hooks of an installed disk (sd-encrypt,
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

What only the live system has is the live layer (`live/layer`): it travels in the boot image
and is copied over the mounted image before the switch to it, so it is covered by the boot
image Secure Boot trusts and never reaches an installed disk. build-iso stages it with the
installer's programs and sway (fetched by build-root with what it needs beyond the image), so
none of those are in the image.

The live boot image is built with `mkinitcpio -c live/mkinitcpio.conf`: with `-c`, mkinitcpio
reads no `mkinitcpio.conf.d` drop-in, so the image's own boot settings (`00-mars-installed.conf`,
sd-encrypt and Plymouth, made for an installed disk) stay out of it.

## Boot

- UEFI has one way in, no menu: shim (Microsoft-signed, SBAT checked at build time), then the
  UKI as `grubx64.efi`, signed with the MOK. The first start with Secure Boot on stops in
  MokManager to enroll `mok.cer` from the medium. The ESP and the ISO 9660 side's `EFI/BOOT`
  hold the same files; systemd-boot is removed from both after mkarchiso made them.
- BIOS keeps syslinux's menu: Install Mars, Install Mars (text), Try Mars.
- `mars-live-generator` starts the graphical installer (tty1) by default; `mars.installer=text`
  starts on the text installer instead, `mars.live=try` the desktop. The text installer waits on
  tty2 in every mode behind a "press Enter" prompt; it also offers the graphical installer and
  power off, and is where a quit or failed graphical installer leads.
- Try Mars is the engine stopping `mars-installer-session.service` and starting
  `mars-session@mars.service` (the two conflict). The desktop's "Install Mars" entry starts the
  installer session again; `50-mars-live.rules` allows that one unit to the live users at the seat.

## Facts the scripts rely on

- mkarchiso never sees the build root: build-iso gives it a folder of its own (`WORK/pack`)
  whose "airootfs" holds only what its boot steps copy out, and reads the root only in
  read-only containers (the live boot image, the live setup's `--check`). build-image can run
  again after build-iso.
- sway and what it needs reach the live layer through `pacman --root` into a staging root
  holding the image's package database, so the live system's database lists them. A fetched
  package the image already has stops the build.
- A failure in the live boot image (the medium not found, the image not matching its root hash,
  any of archiso's own) shows one message on the splash or the console, its reason (a general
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
