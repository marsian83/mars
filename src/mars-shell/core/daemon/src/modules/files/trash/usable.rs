use std::io;
use std::path::{Path, PathBuf};

use super::folders::{DriveTrashes, trash_folder};
use super::places::{MountTable, TrashPlace};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Untrashable {
    #[error("{0}")]
    NoTrashHere(&'static str),
    #[error("{0}")]
    Refused(&'static str),
    #[error(transparent)]
    Failed(#[from] io::Error),
}

#[derive(Debug)]
pub(crate) struct Usable {
    pub(super) place: TrashPlace,
    pub(super) recorded: PathBuf,
}

pub(crate) fn usable_place(path: &Path, table: &MountTable) -> Result<Usable, Untrashable> {
    let real = table.real_entry(path);
    let place = table.place_of(&real);
    if table.holds_its_trash(&real, &place) {
        return Err(Untrashable::Refused("the Trash is inside it"));
    }
    usable_at(place, &real, path)
}

#[cfg(test)]
pub(crate) fn usable_in(place: TrashPlace, path: &Path) -> Result<Usable, Untrashable> {
    usable_at(place, path, path)
}

fn usable_at(place: TrashPlace, real: &Path, path: &Path) -> Result<Usable, Untrashable> {
    let recorded = match &place {
        TrashPlace::NoTrashHere { why } => return Err(Untrashable::NoTrashHere(why)),
        TrashPlace::Refused { why } => return Err(Untrashable::Refused(why)),
        TrashPlace::Drive { top } => real
            .strip_prefix(top)
            .map_or_else(|_| path.to_path_buf(), Path::to_path_buf),
        TrashPlace::Home => path.to_path_buf(),
    };
    trash_folder(&place).map_err(|error| unmade(&place, error))?;
    Ok(Usable { place, recorded })
}

fn unmade(place: &TrashPlace, error: io::Error) -> Untrashable {
    let not_allowed = error.kind() == io::ErrorKind::PermissionDenied;
    match place {
        TrashPlace::Drive { top } if not_allowed && DriveTrashes::of(top).none_there() => {
            Untrashable::NoTrashHere("its drive doesn't let you make a Trash on it")
        }
        _ => Untrashable::Failed(error),
    }
}
