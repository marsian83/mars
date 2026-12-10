# mars-iso

Order, all as root on the builder, with `MARS_ISO_WORK` and `MARS_ISO_OUT` choosing the build's
folder and the ISO's (`lib.sh`; /var/lib/mars-iso/work and /out):

    build-root BUNDLE                 the build root, from a git bundle of main
    build-image RELEASE_KEY           the system image, sealed and signed (minisign secret key
                                      matching src/mars-installer/release.pub)
    build-iso MOK_KEY MOK_CERT        the ISO, its boot image signed with the MOK

`make-dev-keys` makes the development MOK pair once in `~/.cache/mars/release-dev/`.

The builder needs: arch-install-scripts, archiso 92 and mkinitcpio-archiso (hook pinned by
hash in build-iso), syslinux, systemd-ukify, sbsigntools, shim-signed (AUR), mtools,
libisoburn, cryptsetup (veritysetup), btrfs-progs 6.12 or later (`--rootdir` with `--subvol`),
squashfs-tools, minisign, pacman's `repo-add`, binutils (objcopy), rust (cargo).

## One commit per ISO

build-root checks the bundle out once to `WORK/src`. Everything the ISO is made of is read
from there: `image-packages`, `live/`, the installer's programs and the seal tool (built by
build-image with `--release`), `release.pub`. The scripts themselves only drive. The live
user's `~/stow` is a depth-1 clone of the same commit; `git pull` (mars-update) works on it.

The commit also fixes what the build would otherwise take from the clock or make up (`lib.sh`):
`SOURCE_DATE_EPOCH` is its time (mkarchiso's dates, label and ISO UUID, xorriso, mksquashfs, the
image's file times). The image's Btrfs UUID, its dm-verity salt and UUID, and the ISO's name
(`mars-DATE-HASH-x86_64.iso`) come from the build's hash: the commit and `pacman -Q` of the root
(`build_hash`), so a build of the same commit with other package versions (the mirrors serve
what they have that day; no Arch Archive date is pinned) gets other ids and never writes over
an earlier ISO. Not claimed to be byte for byte: the Rust toolchain the builder has, Btrfs's own
creation times inside the image and the store's database still differ between two builds.

## Per-machine state

Nothing in the image belongs to one machine. build-image resets what every booted system makes
for itself (`machine-id`, the random seed, pacman's keyring: the live layer's
`mars-pacman-keyring.service` makes the live system's at each start, and the installer makes the
installed disk's) and refuses an image holding any other: ssh host keys, systemd's credential secret, keys in `~/.ssh` or `~/.gnupg`, the login
keyring, mars-link's identity, Wi-Fi and Bluetooth pairings, WireGuard keys, sbctl's keys. The
fix for one found is to keep whatever made it from running in the build (setup.sh's
`MARS_IMAGE_BUILD`, which build-root sets), not to delete it afterwards.

Settings an installed disk has come from setup.sh's root/apply.sh, as on any Mars machine:
build-root makes `/var/lib/mars-boot` and installs the boot splash first, so apply.sh gives the
root sbctl's home, Plymouth's settings (written only while plymouthd.conf sets nothing) and UTC
until a zone is set. The one exception is the boot image's hooks (`00-mars-installed.conf`),
which name the undo's hook: build-image installs the undo and that file, and apply.sh keeps it
current only on a disk the installer wrote, which it knows by the installer's mark
`/var/lib/mars-boot/installer-layout` (on @boot-state, written by the installer's engine; the
image never has it). What the image leaves out of packages is the root's pacman.conf
`NoExtract` (`no_extract` in lib.sh), the same list the live layer and every later update use.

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
- The build container sees an empty `/sys/bus/pci/devices`, so setup.sh installs no
  `gpu-MAKER:` packages for the builder; every maker's go in the package store.
- Dictation and depth are off while setup.sh runs in the build (they download gigabytes); the
  image leaves with setup.sh's new-machine default (dictation off), and the live session turns
  depth off too. Caches are removed whole except setup.sh's stamps (`~/.cache/mars/setup`).
- The installer session is sway, not Hyprland: Hyprland finds no renderer on qxl, vboxvideo or
  the firmware's framebuffer (`/etc/mars/session-display`), where sway draws with pixman, and the
  keyboard step must switch the layout while the session runs (`swaymsg input`), which a
  kiosk compositor such as cage can't.
- It waits for the display's driver only while a PCI display device has a driver bound or one
  that matches (`wait-display`, at most 90 s, saying so on the splash after 3 s).
