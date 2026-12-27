use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use super::super::super::fileops::mounts::{self, MountKind};
use super::folders::{DriveTrashes, home_trash, own_drive_trash_name};
use super::mount_list::{real_entry, real_folder};
use super::{MOUNT_TABLE, SHARED_TRASH};
use crate::util::mount_table::{Mount, mount_of, mounts};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TrashPlace {
    Home,
    Drive { top: PathBuf },
    NoTrashHere { why: &'static str },
    Refused { why: &'static str },
}

impl TrashPlace {
    #[must_use]
    pub(in super::super) fn as_str(&self) -> &'static str {
        match self {
            TrashPlace::Home => "home",
            TrashPlace::Drive { .. } => "drive",
            TrashPlace::NoTrashHere { .. } | TrashPlace::Refused { .. } => "none",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DriveTrash {
    Usable,
    ReadOnly,
    LeftoverOnly { why: &'static str },
    Never { why: &'static str },
}

impl DriveTrash {
    #[must_use]
    fn of(mount: &Mount) -> DriveTrash {
        if mounts::mirrors_other_files(&mount.file_system) {
            return DriveTrash::Never {
                why: "its file system has no Trash",
            };
        }
        match MountKind::from_file_system(&mount.file_system) {
            MountKind::Virtual => DriveTrash::Never {
                why: "its file system has no Trash",
            },
            MountKind::Gvfs => DriveTrash::Never {
                why: "network places and phones have no Trash here",
            },
            MountKind::Fuse | MountKind::Network => DriveTrash::LeftoverOnly {
                why: "network places have no Trash here",
            },
            MountKind::Local | MountKind::Removable if mount.read_only => DriveTrash::ReadOnly,
            MountKind::Local | MountKind::Removable => DriveTrash::Usable,
        }
    }
}

pub(crate) struct MountTable {
    mounts: Vec<Mount>,
    home_trash_named: PathBuf,
    home: OnceLock<HomeTrash>,
}

struct HomeTrash {
    real: PathBuf,
    top: Option<PathBuf>,
}

impl MountTable {
    #[must_use]
    pub(crate) fn read() -> MountTable {
        MountTable::try_read().unwrap_or_else(|_| MountTable::new(Vec::new(), &home_trash()))
    }

    pub(crate) fn try_read() -> io::Result<MountTable> {
        let table = fs::read(MOUNT_TABLE)
            .inspect_err(|error| log::warn!("The mount table can't be read: {error}"))?;
        Ok(MountTable::new(mounts(&table), &home_trash()))
    }

    #[must_use]
    pub(crate) fn new(mounts: Vec<Mount>, home_trash: &Path) -> MountTable {
        MountTable {
            mounts,
            home_trash_named: home_trash.to_path_buf(),
            home: OnceLock::new(),
        }
    }

    fn home(&self) -> &HomeTrash {
        self.home.get_or_init(|| {
            let real = real_entry(&self.home_trash_named, &self.mounts);
            let top = mount_of(&self.mounts, &real).map(|mount| mount.top.clone());
            HomeTrash { real, top }
        })
    }

    #[must_use]
    pub(crate) fn mount_of(&self, real: &Path) -> Option<&Mount> {
        mount_of(&self.mounts, real)
    }

    #[must_use]
    pub(crate) fn real_entry(&self, path: &Path) -> PathBuf {
        real_entry(path, &self.mounts)
    }

    #[must_use]
    pub(crate) fn real_folder(&self, path: &Path) -> PathBuf {
        real_folder(path, &self.mounts)
    }

    #[must_use]
    pub(crate) fn takes_no_trash_inside(&self, folder: &Path) -> bool {
        match self.place_of(&self.real_folder(folder)) {
            TrashPlace::NoTrashHere { .. } => true,
            TrashPlace::Drive { top } => DriveTrashes::of(&top).cannot_be_made(&top),
            TrashPlace::Home | TrashPlace::Refused { .. } => false,
        }
    }

    #[must_use]
    pub(crate) fn mount_holding(&self, path: &Path) -> Option<&Mount> {
        self.mount_of(&self.real_entry(path))
    }

    #[must_use]
    pub(crate) fn mount_inside(&self, folder: &Path) -> Option<&Mount> {
        self.mount_of(&self.real_folder(folder))
    }

    #[must_use]
    pub(crate) fn tops_that_may_stall(&self) -> Vec<PathBuf> {
        self.mounts
            .iter()
            .filter(|mount| MountKind::from_file_system(&mount.file_system).may_stall())
            .map(|mount| mount.top.clone())
            .collect()
    }

    pub(crate) fn drives(&self) -> impl Iterator<Item = (&Path, DriveTrash)> {
        self.mounts
            .iter()
            .enumerate()
            .filter(|(at, mount)| {
                !self.mounts[at + 1..]
                    .iter()
                    .any(|later| later.top == mount.top)
            })
            .filter(|(_, mount)| !self.holds_home_trash(mount))
            .map(|(_, mount)| (mount.top.as_path(), DriveTrash::of(mount)))
    }

    fn holds_home_trash(&self, mount: &Mount) -> bool {
        Some(&mount.top) == self.home().top.as_ref()
    }

    #[must_use]
    pub(crate) fn place_for(&self, path: &Path) -> TrashPlace {
        self.place_of(&self.real_entry(path))
    }

    pub(super) fn place_of(&self, real: &Path) -> TrashPlace {
        let mount = self.mount_of(real);
        if self.in_a_trash(real, mount) {
            return TrashPlace::Refused {
                why: "it is already in the Trash",
            };
        }
        let Some(mount) = mount else {
            return TrashPlace::Refused {
                why: "it is on no mounted drive",
            };
        };
        if self.holds_home_trash(mount) {
            return TrashPlace::Home;
        }
        match DriveTrash::of(mount) {
            DriveTrash::Usable => TrashPlace::Drive {
                top: mount.top.clone(),
            },
            DriveTrash::ReadOnly => TrashPlace::Refused {
                why: "its drive is read-only",
            },
            DriveTrash::LeftoverOnly { why } | DriveTrash::Never { why } => {
                TrashPlace::NoTrashHere { why }
            }
        }
    }

    fn in_a_trash(&self, real: &Path, mount: Option<&Mount>) -> bool {
        if real.starts_with(&self.home().real) {
            return true;
        }
        let Some(mount) = mount.filter(|mount| !self.holds_home_trash(mount)) else {
            return false;
        };
        let Some(Component::Normal(first)) = real
            .strip_prefix(&mount.top)
            .ok()
            .and_then(|inside| inside.components().next())
        else {
            return false;
        };
        let first = first.to_string_lossy();
        let folds_case = mounts::folds_case(&mount.file_system);
        [own_drive_trash_name(), SHARED_TRASH.to_string()]
            .iter()
            .any(|trash| {
                if folds_case {
                    first.eq_ignore_ascii_case(trash)
                } else {
                    first == trash.as_str()
                }
            })
    }

    #[must_use]
    pub(super) fn holds_its_trash(&self, real: &Path, place: &TrashPlace) -> bool {
        match place {
            TrashPlace::Home => self.home().real.starts_with(real),
            TrashPlace::Drive { top } => top.starts_with(real),
            TrashPlace::NoTrashHere { .. } | TrashPlace::Refused { .. } => false,
        }
    }
}
