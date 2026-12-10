# mars-iso

Order: `build-root BUNDLE WORK`, then `build-image WORK KEY` (KEY: the release's minisign secret
key, matching `src/mars-installer/release.pub`), then `build-iso WORK OUT`, all as root on the
builder. The builder needs archiso, systemd-ukify, shim-signed, btrfs-progs 6.12 or later
(`mkfs.btrfs --rootdir` with `--subvol` and `--compress`), pacman's `repo-add`, and the
installer's `mars-image-seal` on `PATH`. The installer's programs (`mars-installd`,
`mars-installer-text`) go in `WORK/installer-bin` before `build-iso`; the graphical installer is
the image's own `mars-ui installer`, which the live `setup` bind-mounts under `/usr` with its
data.

## One image, two uses

The system image is the root an install writes to disk and the root the live system runs
from, so the ISO carries the system once. archiso already knows the shape: a squashfs at
`mars/x86_64/airootfs.sfs` holding a file `airootfs.img` is mounted through a dm-snapshot whose
copy-on-write store is a tmpfs of `cow_spacesize` (`_mnt_dmsnapshot` in archiso's hook), and the
file system on it is mounted without options, so the image's default subvolume is `@`.
`build-iso` puts the sealed image there, marks mkarchiso's squashfs step done, and mkarchiso still
writes the checksum and the pack key's CMS signature of it, which the boot image checks.

What only the live system has is the live layer (`live/layer`): it travels in the boot image
(the `mars-live` mkinitcpio hook) and is copied over the mounted image before the switch to it,
so it is covered by the boot image Secure Boot trusts and never reaches an installed disk.
`mars-live-generator` wires its units from the kernel command line: the installer (no word),
`mars.installer=text`, or `mars.live=try` (the desktop, `mars-session@mars` unlocked).

The live boot image is built with `mkinitcpio -c live/mkinitcpio.conf`: with `-c`, mkinitcpio
reads no `mkinitcpio.conf.d` drop-in, so the image's own boot settings (`00-mars-installed.conf`,
sd-encrypt and Plymouth, made for an installed disk) stay out of it.

## Facts the scripts rely on

- `copytoram=n`: archiso copies an image under 4 GiB into memory when there is room and then
  unmounts the medium, which takes the package store and the medium check with it.
- `cow_spacesize` defaults to 256M; a dm-snapshot that fills up turns the live root to I/O
  errors, and Btrfs writes metadata copy-on-write, so the live system gets 8G (a limit: memory
  is used only as it is written).
- The dm device archiso makes is `/dev/mapper/arch_airootfs` (`dm_snap_prefix` "arch" and the
  image's file name); `home.mount` mounts `@home` from it.
- On the Secure Boot path (shim, then one boot image with its command line inside) there is no
  boot menu: it starts "Install Mars". The other entries are in systemd-boot's menu on the ISO
  9660 side (media made by copying files, Secure Boot off) and syslinux's.
- `pacman -Sw` keeps each package's `.sig`, which `repo-add --include-sigs` puts in the store's
  database; the packages keep Arch's signatures, checked by the installed system's keyring.
- The installer session is sway, not Hyprland: Hyprland finds no renderer on qxl, vboxvideo or
  the firmware's framebuffer (`/etc/mars/session-display`), where sway draws with pixman, and the
  keyboard step must switch the layout while the session runs (`swaymsg input`), which a
  kiosk compositor such as cage can't.
