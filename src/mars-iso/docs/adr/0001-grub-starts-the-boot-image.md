# GRUB starts the boot image from the ISO 9660 side

Status: accepted

The live boot image (about 98 MB) has to start both from the EFI partition, which firmware
starts, and from the ISO 9660 side, which tools that start an ISO from its files read, without
being on the ISO twice. It lives on the ISO 9660 side, and both sides carry the same small
loaders: shim, MokManager, a GRUB built for the ISO and `mok.cer`. GRUB reads ISO 9660 itself,
and since 2.14 starts an image through shim's loader protocol (shim 16), so shim checks the
boot image against the MOK, its revocation lists and SBAT exactly as when it starts a file
itself; the GRUB is locked down under Secure Boot, has no shell and only the modules its config
needs. The same GRUB also reads FAT and exFAT, so it starts the boot image from a file-copy
stick (the ISO's files copied onto a stick, Rufus's default), found by archiso's marker file.

systemd-boot lost: it reads only FAT, so it would need a separate ISO 9660 driver, signed with
the MOK and loaded from the EFI partition, and firmware would have to connect it to the medium
before systemd-boot looks: two more signed programs and a firmware step that varies between
machines, for no stronger check.
