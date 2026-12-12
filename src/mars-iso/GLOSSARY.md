# mars-iso

Builds the Mars ISO: an installed Mars made of Mars's packages, packed into a bootable image
that starts a live desktop.

## Words

**Build root**:
The finished file system of the ISO: an installed Mars, pacstrapped from [mars] and the Arch
snapshot its packages are built against, with the live user added. Packing does not change it.
_Avoid_: chroot, image root, airootfs (archiso's name for the same folder; use it only
when talking to mkarchiso), base system

**Arch snapshot**:
The Arch Archive day Mars's packages are built against, named by the mars-snapshot package
(`/etc/pacman.d/mars-snapshot`): the build root's Arch packages come from that day only, with
[mars] listed above it.
_Avoid_: snapshot alone (an undo point is a Btrfs snapshot), mirror date

**Bundle**:
The git bundle of the main branch whose commit gives a build what isn't packaged (the live
layer, the installer), so a build uses committed work only.
_Avoid_: tarball, checkout, source archive

**Pack**:
Turning a build root and its system image into the ISO file: boot files copied out, the
boot image (see **Boot image** in [mars-undo](../mars-undo/GLOSSARY.md)) put on the ISO 9660
side, and the loaders on both sides. A root can be packed again.
_Avoid_: build (that is the root), burn, master, compose

**Loaders**:
The small signed files that start the boot image: shim (the loader Secure Boot trusts first,
through Microsoft's signature), MokManager, the ISO's own GRUB and `mok.cer`. The EFI partition
and the ISO 9660 side carry the same ones; the boot image itself is on the ISO 9660 side once.
_Avoid_: bootloader (alone: which one?), boot chain, EFI files

**Live session**:
The desktop that starts from the ISO: it opens unlocked as the live user, whose password is
"mars", with the Welcome (see **Welcome** in [mars-shell](../mars-shell/GLOSSARY.md)) left out. Nothing in it is installed.
_Avoid_: try mode, demo, live CD

**Live user**:
The account `mars` of the build root, which owns the live session. The installer removes it
with its home.
_Avoid_: guest, liveuser, default user

**MOK**:
The long-lived Machine Owner Key that signs the ISO's boot image and its GRUB. Shim trusts it once the
person enrolls its certificate (`mok.cer`, one of the loaders) in MokManager, at the first start with
Secure Boot on. Its key is kept outside the repo; the dev pair is made by `make-dev-keys`.
_Avoid_: pack key (the per-pack key it replaced), signing key

**Root hash**:
The dm-verity root hash of the system image on the ISO, on the boot image's command line
(`mars.verity=`): the live system reads the image only through it. The live layer has its own,
carried in the boot image.
_Avoid_: checksum, signature

**System image**:
The Mars root laid out as an installed disk holds it (Btrfs, the layout's subvolumes), sealed for
the installer's writer. The installer writes it to the disk, and the live session runs from the
same file, so the ISO carries it once.
_Avoid_: root image, airootfs (archiso's file name for it), disk image

**Live layer**:
The files only the live system has (the installer's programs and units, sway, the mars-live
account, the live hostname), an image of its own on the medium beside the system image, checked
against the boot image and copied over the system image at each start. Never part of an install.
_Avoid_: overlay (the live root is the system image with a device in memory added), live root

**Package store**:
The pacman repository on the ISO beside the system image: the packages only some machines need
(graphics, by maker), with Arch's signatures, from which the installer adds a machine's own.
_Avoid_: offline mirror, cache, repo

**State seed**:
The files on the ISO, beside the package store and covered by its manifest, that the installer
copies into the new account's `~/.local/state` as the account's own: today the depth model, so
a fresh install needs no download for it.
_Avoid_: home seed, skeleton, skel (that is useradd's `/etc/skel`, part of the system image)

**Installer session**:
sway on tty1 running the graphical installer full screen as `mars-live`. The text installer
waits on tty2.
_Avoid_: kiosk, installer desktop

**Ventoy stick**:
A USB stick set up with Ventoy, which keeps ISO files on a partition of its own and starts one
from a menu. Mars starts from its ISO file there, found through Ventoy's `VentoyOsParam` variable;
the stick is then the live medium.
_Avoid_: multiboot stick, Ventoy drive, Ventoy USB

**File-copy stick**:
A USB stick holding the ISO's files copied onto a FAT32 (or exFAT) partition rather than the ISO
written whole: what Rufus's ISO image mode makes of a hybrid ISO, or a person extracting it by
hand. GRUB and archiso's hook find it by archiso's marker file `boot/UUID.uuid`; the stick is
then the live medium.
_Avoid_: Rufus stick (Rufus can write the ISO whole too), extracted ISO, ISO-mode stick
