use std::path::{Path, PathBuf};
use std::time::Duration;

use super::super::files::trash::{self, Mount, MountTable};

pub const FILE_SYSTEM_LIMIT: Duration = Duration::from_secs(2);

const NETWORK: &[&str] = &["nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "afs", "ceph"];
const SERVER_NUMBERED: &[&str] = &["nfs", "nfs4", "ceph"];
const NUMBERED_WHEN_ASKED: &[&str] = &["cifs", "smb3"];
const SERVER_NUMBERS_OPTION: &str = "serverino";
const REMOVABLE: &[&str] = &[
    "vfat", "msdos", "exfat", "ntfs", "ntfs3", "fuseblk", "iso9660", "udf",
];
const FOLDS_CASE: &[&str] = &["vfat", "msdos", "exfat"];
const MIRRORS: &[&str] = &["fuse.portal"];
const VIRTUAL: &[&str] = &[
    "proc",
    "sysfs",
    "cgroup2",
    "devpts",
    "devtmpfs",
    "securityfs",
    "debugfs",
    "tracefs",
    "bpf",
    "pstore",
    "efivarfs",
    "mqueue",
    "hugetlbfs",
    "configfs",
    "fusectl",
    "autofs",
    "binfmt_misc",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MountKind {
    Local,
    Removable,
    Fuse,
    Gvfs,
    Network,
    Virtual,
}

impl MountKind {
    #[must_use]
    pub(super) fn of(folder: &Path) -> MountKind {
        MountKind::within(&MountTable::read(), folder)
    }

    #[must_use]
    pub(super) fn within(table: &MountTable, folder: &Path) -> MountKind {
        table
            .mount_inside(folder)
            .map_or(MountKind::Local, |mount| {
                MountKind::from_file_system(&mount.file_system)
            })
    }

    #[must_use]
    pub(crate) fn from_file_system(file_system: &str) -> MountKind {
        if file_system == trash::GVFS_FILE_SYSTEM {
            MountKind::Gvfs
        } else if REMOVABLE.contains(&file_system) {
            MountKind::Removable
        } else if VIRTUAL.contains(&file_system) {
            MountKind::Virtual
        } else if file_system.starts_with("fuse") {
            MountKind::Fuse
        } else if NETWORK.contains(&file_system) {
            MountKind::Network
        } else {
            MountKind::Local
        }
    }

    #[must_use]
    pub(crate) fn may_stall(self) -> bool {
        matches!(self, MountKind::Fuse | MountKind::Gvfs | MountKind::Network)
    }

    #[must_use]
    pub(crate) fn known_by_its_path_only(self) -> bool {
        self.may_stall() || self == MountKind::Virtual
    }

    #[must_use]
    pub(super) fn keeps_holes(self) -> bool {
        self == MountKind::Local
    }

    #[must_use]
    pub(super) fn reports_metadata_failures(self) -> bool {
        self == MountKind::Local
    }

    #[must_use]
    pub(super) fn needs_flush(self) -> bool {
        self != MountKind::Local
    }

    #[must_use]
    pub(super) fn may_check_then_rename(self) -> bool {
        self == MountKind::Gvfs
    }
}

#[must_use]
pub(super) fn keeps_inode_identity(table: &MountTable, folder: &Path) -> bool {
    table.mount_inside(folder).is_none_or(identity_lasts)
}

fn identity_lasts(mount: &Mount) -> bool {
    match MountKind::from_file_system(&mount.file_system) {
        MountKind::Local => true,
        MountKind::Network => numbers_files_on_the_server(mount),
        MountKind::Removable | MountKind::Fuse | MountKind::Gvfs | MountKind::Virtual => false,
    }
}

fn numbers_files_on_the_server(mount: &Mount) -> bool {
    let file_system = mount.file_system.as_str();
    let asked = mount
        .super_options
        .split(',')
        .any(|option| option == SERVER_NUMBERS_OPTION);
    SERVER_NUMBERED.contains(&file_system) || (asked && NUMBERED_WHEN_ASKED.contains(&file_system))
}

#[must_use]
pub fn stallable_top(path: &Path) -> Option<PathBuf> {
    stallable_top_in(&MountTable::read(), path)
}

#[must_use]
pub(super) fn stallable_top_in(table: &MountTable, path: &Path) -> Option<PathBuf> {
    let mount = table.mount_inside(path)?;
    MountKind::from_file_system(&mount.file_system)
        .may_stall()
        .then(|| mount.top.clone())
}

#[must_use]
pub(crate) fn folds_case(file_system: &str) -> bool {
    FOLDS_CASE.contains(&file_system)
}

#[must_use]
pub(crate) fn mirrors_other_files(file_system: &str) -> bool {
    MIRRORS.contains(&file_system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_systems_sort_into_the_kinds_that_change_how_files_are_written() {
        assert_eq!(MountKind::from_file_system("ext4"), MountKind::Local);
        assert_eq!(MountKind::from_file_system("tmpfs"), MountKind::Local);
        assert_eq!(MountKind::from_file_system("vfat"), MountKind::Removable);
        assert_eq!(MountKind::from_file_system("fuseblk"), MountKind::Removable);
        assert_eq!(MountKind::from_file_system("fuse.sshfs"), MountKind::Fuse);
        assert_eq!(
            MountKind::from_file_system("fuse.gvfsd-fuse"),
            MountKind::Gvfs
        );
        assert_eq!(MountKind::from_file_system("nfs4"), MountKind::Network);
        assert_eq!(MountKind::from_file_system("afs"), MountKind::Network);
        assert_eq!(MountKind::from_file_system("smbfs"), MountKind::Network);
        assert_eq!(MountKind::from_file_system("proc"), MountKind::Virtual);
        assert_eq!(MountKind::from_file_system("fusectl"), MountKind::Virtual);
        assert!(MountKind::Gvfs.may_check_then_rename());
        assert!(!MountKind::Fuse.may_check_then_rename());
    }

    #[test]
    fn only_file_systems_whose_inode_numbers_last_match_entries_by_identity() {
        let table = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
41 22 8:1 / /media/stick rw - vfat /dev/sda1 rw,fmask=0022
42 22 8:2 / /media/disk rw - exfat /dev/sdb1 rw
43 22 0:50 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw
44 22 0:51 / /mnt/ssh rw - fuse.sshfs me@box: rw
45 22 0:52 / /mnt/nfs rw - nfs4 box:/srv rw,vers=4.2
46 22 0:53 / /mnt/smb rw - cifs box-share rw,vers=3.1.1,serverino
47 22 0:54 / /mnt/smb-own rw - cifs box-own rw,vers=3.1.1,noserverino
";
        let mounts = MountTable::new(
            trash::mounts(table),
            Path::new("/home/me/.local/share/Trash"),
        );
        for kept in ["/home/me", "/mnt/nfs/a", "/mnt/smb/a"] {
            assert!(keeps_inode_identity(&mounts, Path::new(kept)), "{kept}");
        }
        for renumbered in [
            "/media/stick/a",
            "/media/disk/a",
            "/run/user/1000/gvfs/a",
            "/mnt/ssh/a",
            "/mnt/smb-own/a",
        ] {
            assert!(
                !keeps_inode_identity(&mounts, Path::new(renumbered)),
                "{renumbered}"
            );
        }
    }
}
