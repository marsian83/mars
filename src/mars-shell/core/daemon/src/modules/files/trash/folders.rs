use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::OnceLock;

use super::SHARED_TRASH;
use super::places::TrashPlace;
#[cfg(not(test))]
use crate::util::xdg;

const STICKY: u32 = 0o1000;
const PRIVATE: u32 = 0o700;

pub(crate) fn home_trash() -> PathBuf {
    data_home().join("Trash")
}

#[cfg(not(test))]
fn data_home() -> PathBuf {
    xdg::data()
}

#[cfg(test)]
const TEST_DATA: &str = "mars-test-data-";

#[cfg(test)]
fn data_home() -> PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        forget_test_data_of_ended_runs();
        std::env::temp_dir().join(format!("{TEST_DATA}{}", std::process::id()))
    })
    .clone()
}

#[cfg(test)]
fn forget_test_data_of_ended_runs() {
    let Ok(found) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in found.flatten() {
        let name = entry.file_name();
        let ended = name
            .to_str()
            .and_then(|name| name.strip_prefix(TEST_DATA))
            .and_then(|pid| pid.parse::<u32>().ok())
            .is_some_and(|pid| !Path::new(&format!("/proc/{pid}")).exists());
        if ended && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            fs::remove_dir_all(entry.path()).ok();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Parents {
    Make,
    MustExist,
}

pub(super) fn private_dir(path: &Path, parents: Parents) -> io::Result<()> {
    let made = fs::DirBuilder::new()
        .recursive(parents == Parents::Make)
        .mode(PRIVATE)
        .create(path);
    if let Err(error) = made
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    own_dir(path)
}

fn own_dir(path: &Path) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    let ours = metadata.uid() == rustix::process::getuid().as_raw();
    if metadata.file_type().is_dir() && ours {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{} is not a folder of this user's own",
            path.display()
        )))
    }
}

pub(super) struct DriveTrashes {
    in_shared: Option<PathBuf>,
    own: PathBuf,
}

impl DriveTrashes {
    pub(super) fn of(top: &Path) -> DriveTrashes {
        let uid = rustix::process::getuid().as_raw();
        let shared = top.join(SHARED_TRASH);
        let usable_shared = shared
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_dir() && metadata.mode() & STICKY != 0);
        DriveTrashes {
            in_shared: usable_shared.then(|| shared.join(uid.to_string())),
            own: own_drive_trash(top),
        }
    }

    pub(super) fn none_there(&self) -> bool {
        let gone = |path: &PathBuf| {
            path.symlink_metadata()
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        };
        self.in_shared.iter().all(gone) && gone(&self.own)
    }

    pub(super) fn cannot_be_made(&self, top: &Path) -> bool {
        let unwritable =
            |folder: &Path| rustix::fs::access(folder, rustix::fs::Access::WRITE_OK).is_err();
        self.none_there()
            && unwritable(top)
            && self
                .in_shared
                .as_deref()
                .and_then(Path::parent)
                .is_none_or(unwritable)
    }

    fn chosen(self, usable: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
        if let Some(in_shared) = self.in_shared
            && usable(&in_shared).is_ok()
        {
            return Ok(in_shared);
        }
        usable(&self.own)?;
        Ok(self.own)
    }
}

pub(super) fn drive_trash(top: &Path) -> io::Result<PathBuf> {
    DriveTrashes::of(top).chosen(|path| private_dir(path, Parents::MustExist))
}

#[must_use]
pub(crate) fn own_drive_trash(top: &Path) -> PathBuf {
    top.join(own_drive_trash_name())
}

pub(super) fn own_drive_trash_name() -> String {
    let uid = rustix::process::getuid().as_raw();
    format!(".Trash-{uid}")
}

pub(super) fn trash_folder(place: &TrashPlace) -> io::Result<PathBuf> {
    let trash = match place {
        TrashPlace::Home => {
            let trash = home_trash();
            private_dir(&trash, Parents::Make)?;
            trash
        }
        TrashPlace::Drive { top } => drive_trash(top)?,
        TrashPlace::NoTrashHere { why } | TrashPlace::Refused { why } => {
            return Err(io::Error::other(*why));
        }
    };
    private_dir(&trash.join("files"), Parents::MustExist)?;
    private_dir(&trash.join("info"), Parents::MustExist)?;
    Ok(trash)
}

#[must_use]
pub(crate) fn trash_folder_if_present(place: &TrashPlace) -> Option<PathBuf> {
    let trash = match place {
        TrashPlace::Home => {
            let trash = home_trash();
            own_dir(&trash).ok()?;
            trash
        }
        TrashPlace::Drive { top } => DriveTrashes::of(top).chosen(own_dir).ok()?,
        TrashPlace::NoTrashHere { .. } | TrashPlace::Refused { .. } => return None,
    };
    own_dir(&trash.join("files")).ok()?;
    own_dir(&trash.join("info")).ok()?;
    Some(trash)
}
