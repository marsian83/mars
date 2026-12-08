# mars-iso

Builds the Mars ISO: a root made the way a person installs Mars, packed into a bootable image
that starts a live desktop. The installer that will run from it is still only plans.

## Words

**Build root**:
The finished file system of the ISO: Mars set up the way a person installs it (plain Arch, the
repo cloned into the live user's home, `setup.sh` run there inside a booted container). Packing
does not change it.
_Avoid_: chroot, image root, airootfs (archiso's name for the same folder; use it only
when talking to mkarchiso), base system

**Bundle**:
The git bundle of the main branch that a build root is made from, so a build uses committed
work only.
_Avoid_: tarball, checkout, source archive

**Pack**:
Turning a build root into the ISO file: boot files copied out, the squashfs made and signed,
the EFI partition fitted with the shim (the small signed loader Secure Boot trusts first) and
the boot image (see **Boot image** in [mars-undo](../mars-undo/GLOSSARY.md)). A root can be
packed again.
_Avoid_: build (that is the root), burn, master, compose

**Live session**:
The desktop that starts from the ISO: it opens unlocked as the live user, whose password is
"mars", with the Welcome (see **Welcome** in [mars-shell](../mars-shell/GLOSSARY.md)) left out. Nothing in it is installed.
_Avoid_: try mode, demo, live CD

**Live user**:
The account `mars` that owns the build root's home and the live session.
_Avoid_: guest, liveuser, default user

**Pack key**:
The signing key made for one pack and deleted when it ends. The initramfs holds its
certificate and mounts no squashfs it doesn't match, so the boot image trusts this root alone.
_Avoid_: release key, signing key (there is no long-lived one)

