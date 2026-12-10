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

## One image, two uses

The system image is the root an install writes to disk and the root the live system runs from,
so the ISO carries the system once. archiso already knows the shape: a squashfs at
`mars/x86_64/airootfs.sfs` holding a file `airootfs.img` is mounted through a dm-snapshot whose
copy-on-write store is a tmpfs (`_mnt_dmsnapshot` in archiso's hook), and the file system on it
is mounted without options, so the image's default subvolume is `@`.

- The image is Btrfs with single metadata, shrunk to its files, followed by 6 GiB of holes
  (stored as nothing in the squashfs). At boot `mars-live-grow.service` grows the live root
  into them, by at most three quarters of the copy-on-write store.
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

- `copytoram=n` (forced by the mars-live hook): archiso would copy an image under 4 GiB into
  memory and unmount the medium, which takes the package store and the medium check with it.
- The copy-on-write store is half the memory (the mars-live hook) unless `cow_spacesize=` is
  given; memory is used only as it is written. Logs (`/var/log`) and the live user's
  `~/.cache` are capped tmpfs, and the root is remounted `noatime,commit=120`.
- The dm device archiso makes is `/dev/mapper/arch_airootfs` (`dm_snap_prefix` "arch" and the
  image's file name); `home.mount` mounts `@home` from it.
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
