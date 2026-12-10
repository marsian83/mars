use std::time::Duration;

pub(super) const ARCH_CHROOT: &str = "/usr/bin/arch-chroot";
pub(super) const BLOCKDEV: &str = "/usr/bin/blockdev";
pub(super) const BOOTCTL: &str = "/usr/bin/bootctl";
pub(super) const BTRFS: &str = "/usr/bin/btrfs";
pub(super) const CHATTR: &str = "/usr/bin/chattr";
pub(super) const CP: &str = "/usr/bin/cp";
pub(super) const CRYPTSETUP: &str = "/usr/bin/cryptsetup";
pub(super) const FALLOCATE: &str = "/usr/bin/fallocate";
pub(super) const LOADKEYS: &str = "/usr/bin/loadkeys";
pub(super) const LOCALE_GEN: &str = "/usr/bin/locale-gen";
pub(super) const LOSETUP: &str = "/usr/bin/losetup";
pub(super) const LSBLK: &str = "/usr/bin/lsblk";
pub(super) const MARS_UNDO: &str = "/usr/lib/mars-undo/mars-undo";
pub(super) const MOUNT: &str = "/usr/bin/mount";
pub(super) const MTYPE: &str = "/usr/bin/mtype";
pub(super) const SYNC: &str = "/usr/bin/sync";
pub(super) const SYSTEMCTL: &str = "/usr/bin/systemctl";
pub(super) const SYSTEMD_RUN: &str = "/usr/bin/systemd-run";
pub(super) const UMOUNT: &str = "/usr/bin/umount";

pub(super) const QUICK: Duration = Duration::from_secs(30);
