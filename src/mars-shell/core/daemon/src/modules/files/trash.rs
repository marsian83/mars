use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::moving::{self, MoveError};
use crate::util::fingerprint::Fingerprint;
pub(crate) use crate::util::mount_table::Mount;
#[cfg(test)]
pub(crate) use crate::util::mount_table::mounts;
use crate::util::wire_path;

mod folders;
mod info_file_room;
mod mount_list;
mod places;
mod recording;
mod usable;

pub(crate) use crate::util::free_name::{LONGEST_NAME_BYTES, cut_to_fit};
pub(crate) use folders::{home_trash, own_drive_trash, trash_folder_if_present};
pub(crate) use info_file_room::{BatchRoom, InfoFileRoom};
pub(crate) use places::{DriveTrash, MountTable, TrashPlace};
pub(crate) use recording::{NotMoved, Recorded, made_durable, recorded};
#[cfg(test)]
pub(crate) use usable::usable_in;
pub(crate) use usable::{Untrashable, Usable, usable_place};

pub(crate) const MOUNT_TABLE: &str = "/proc/self/mountinfo";
pub(crate) const GVFS_FILE_SYSTEM: &str = "fuse.gvfsd-fuse";
pub(crate) const INFO_SUFFIX: &str = ".trashinfo";
const SHARED_TRASH: &str = ".Trash";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Trashed {
    #[serde(with = "wire_path::one")]
    pub trash: PathBuf,
    #[serde(with = "wire_path::one")]
    pub name: OsString,
    #[serde(with = "wire_path::one")]
    pub original: PathBuf,
    print: Fingerprint,
}
pub(crate) fn trashed(original: &Path, usable: &Usable) -> io::Result<Trashed> {
    trashed_as(original, original, usable)
}

pub(crate) fn trashed_as(current: &Path, original: &Path, usable: &Usable) -> io::Result<Trashed> {
    recorded(current, original, usable)?.moved_in()
}
#[cfg(test)]
pub(crate) mod steps;

#[must_use]
pub(crate) fn info_name(trash_name: &OsStr) -> OsString {
    let mut name = trash_name.to_os_string();
    name.push(INFO_SUFFIX);
    name
}

#[must_use]
pub(crate) fn trash_name_of_info(info_name: &OsStr) -> Option<&OsStr> {
    info_name
        .as_bytes()
        .strip_suffix(INFO_SUFFIX.as_bytes())
        .map(OsStr::from_bytes)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum RestoreError {
    #[error("it is no longer in the Trash")]
    Gone,
    #[error("{0}")]
    Move(#[from] MoveError),
}

pub(crate) fn restored(trashed: &Trashed) -> Result<(), RestoreError> {
    let inside = trashed.trash.join("files").join(&trashed.name);
    if !Fingerprint::read(&inside).is_ok_and(|now| now.same_item(&trashed.print)) {
        return Err(RestoreError::Gone);
    }
    moving::moved_without_replacing(&inside, &trashed.original)?;
    let info = trashed
        .trash
        .join("info")
        .join(info_name(OsStr::new(&trashed.name)));
    match fs::remove_file(info) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(RestoreError::Move(MoveError::Failed(error)))
        }
        Ok(()) | Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests;
