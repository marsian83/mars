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
The git bundle of the main branch whose commit gives a build what isn't packaged (the boot
splash, the live layer, the installer), so a build uses committed work only.
_Avoid_: tarball, checkout, source archive

**Pack**:
Turning a build root and its system image into the ISO file: boot files copied out, the
EFI partition fitted with the shim (the small signed loader Secure Boot trusts first) and
the boot image (see **Boot image** in [mars-undo](../mars-undo/GLOSSARY.md)). A root can be
packed again.
_Avoid_: build (that is the root), burn, master, compose

**Live session**:
The desktop that starts from the ISO: it opens unlocked as the live user, whose password is
"mars", with the Welcome (see **Welcome** in [mars-shell](../mars-shell/GLOSSARY.md)) left out. Nothing in it is installed.
_Avoid_: try mode, demo, live CD

**Live user**:
The account `mars` of the build root, which owns the live session. The installer removes it
with its home.
_Avoid_: guest, liveuser, default user

**MOK**:
The long-lived Machine Owner Key that signs the ISO's boot image. Shim trusts it once the
person enrolls its certificate (`mok.cer` on the medium) in MokManager, at the first start with
Secure Boot on. Its key is kept outside the repo; the dev pair is made by `make-dev-keys`.
_Avoid_: pack key (the per-pack key it replaced), signing key

**Root hash**:
The dm-verity root hash of the system image on the ISO, on the boot image's command line
(`mars.verity=`): the live system reads the image only through it.
_Avoid_: checksum, signature

**System image**:
The Mars root laid out as an installed disk holds it (Btrfs, the layout's subvolumes), sealed for
the installer's writer. The installer writes it to the disk, and the live session runs from the
same file, so the ISO carries it once.
_Avoid_: root image, airootfs (archiso's file name for it), disk image

**Live layer**:
The files only the live system has (installer units, the mars-live account, the live hostname),
carried in the boot image and laid over the system image at each start. Never part of an install.
_Avoid_: overlay (the live root is the system image with a device in memory added), live root

**Package store**:
The pacman repository on the ISO beside the system image: the packages only some machines need
(graphics, by maker), with Arch's signatures, from which the installer adds a machine's own.
_Avoid_: offline mirror, cache, repo

**Installer session**:
sway on tty1 running the graphical installer full screen as `mars-live`. The text installer
waits on tty2.
_Avoid_: kiosk, installer desktop
