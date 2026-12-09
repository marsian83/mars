use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use jiff::Zoned;

use super::super::moving::{self, MoveError};
use super::folders::trash_folder;
#[cfg(test)]
use super::steps;
use super::{INFO_SUFFIX, LONGEST_NAME_BYTES, Trashed, Usable, info_name};
use crate::util::fingerprint::Fingerprint;
use mars_fetch::http::{self, Quoting};

pub(super) fn info_text(recorded: &Path) -> String {
    let deleted = Zoned::now().strftime("%Y-%m-%dT%H:%M:%S");
    format!(
        "[Trash Info]\nPath={}\nDeletionDate={deleted}\n",
        http::quote_bytes(recorded.as_os_str().as_bytes(), Quoting::Path)
    )
}

fn reserved_info(
    info: &Path,
    name: &OsStr,
    number: u32,
) -> io::Result<Option<(OsString, fs::File)>> {
    let candidate = trash_name(name, number);
    let opened = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(info.join(info_name(&candidate)));
    match opened {
        Ok(file) => Ok(Some((candidate, file))),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn trash_name(name: &OsStr, number: u32) -> OsString {
    let suffix = if number == 1 {
        String::new()
    } else {
        format!(".{number}")
    };
    let room = LONGEST_NAME_BYTES - INFO_SUFFIX.len() - suffix.len();
    let mut kept = OsStr::from_bytes(cut_to_fit(name.as_bytes(), room)).to_os_string();
    kept.push(suffix);
    kept
}

#[must_use]
pub(crate) fn cut_to_fit(name: &[u8], room: usize) -> &[u8] {
    let cut = std::str::from_utf8(name)
        .map_or(name.len().min(room), |text| text.floor_char_boundary(room));
    &name[..cut]
}

pub(crate) const TRASHED_TOGETHER: usize = 64;

#[derive(Clone)]
struct Bound {
    current: PathBuf,
    original: PathBuf,
    recorded: PathBuf,
    trash: PathBuf,
    name: OsString,
}

pub(crate) struct Recorded {
    bound: Bound,
    trash_name: OsString,
    number: u32,
    file: fs::File,
    synced: Option<io::Result<()>>,
    moved: bool,
}

pub(crate) fn recorded(current: &Path, original: &Path, usable: &Usable) -> io::Result<Recorded> {
    let name = original
        .file_name()
        .ok_or_else(|| io::Error::other("it has no name"))?;
    let bound = Bound {
        current: current.to_path_buf(),
        original: original.to_path_buf(),
        recorded: usable.recorded.clone(),
        trash: trash_folder(&usable.place)?,
        name: name.to_os_string(),
    };
    Recorded::first_free(bound, 1)
}

pub(crate) fn made_durable<'batch>(batch: impl IntoIterator<Item = &'batch mut Recorded>) {
    let mut batch: Vec<&mut Recorded> = batch.into_iter().collect();
    for recorded in &batch {
        started_writing_back(&recorded.file);
    }
    for recorded in &mut batch {
        recorded
            .synced
            .get_or_insert_with(|| synced(&recorded.file));
    }
}

fn started_writing_back(file: &fs::File) {
    rustix::fs::fadvise(file, 0, None, rustix::fs::Advice::DontNeed).ok();
}

fn synced(file: &fs::File) -> io::Result<()> {
    file.sync_data()?;
    #[cfg(test)]
    steps::note(steps::Step::Synced);
    Ok(())
}

impl Recorded {
    fn first_free(bound: Bound, from: u32) -> io::Result<Recorded> {
        let info = bound.trash.join("info");
        let mut number = from;
        let (trash_name, file) = loop {
            if let Some(reserved) = reserved_info(&info, &bound.name, number)? {
                break reserved;
            }
            number += 1;
        };
        let mut recorded = Recorded {
            bound,
            trash_name,
            number,
            file,
            synced: None,
            moved: false,
        };
        let text = info_text(&recorded.bound.recorded);
        recorded.file.write_all(text.as_bytes())?;
        Ok(recorded)
    }

    pub(crate) fn moved_in(mut self) -> io::Result<Trashed> {
        loop {
            self.synced.take().unwrap_or_else(|| synced(&self.file))?;
            if !self.still_holds_its_info() {
                self = self.recorded_again()?;
                continue;
            }
            match self.moved() {
                Ok(print) => return Ok(self.kept(print)),
                Err(MoveError::Taken) => self = self.under_next_name()?,
                Err(MoveError::Failed(error)) => return Err(error),
                Err(error @ MoveError::NoReplaceUnsupported) => {
                    return Err(io::Error::other(error));
                }
            }
        }
    }

    fn moved(&self) -> Result<Fingerprint, MoveError> {
        let current = &self.bound.current;
        let print = Fingerprint::read(current).map_err(|error| MoveError::Failed(error.into()))?;
        let inside = self.bound.trash.join("files").join(&self.trash_name);
        moving::moved_without_replacing(current, &inside)?;
        #[cfg(test)]
        steps::note(steps::Step::Moved);
        Ok(print)
    }

    fn recorded_again(self) -> io::Result<Recorded> {
        let from = self.number;
        self.recorded_from(from)
    }

    fn under_next_name(self) -> io::Result<Recorded> {
        let from = self.number + 1;
        self.recorded_from(from)
    }

    fn recorded_from(self, number: u32) -> io::Result<Recorded> {
        let bound = self.bound.clone();
        drop(self);
        Recorded::first_free(bound, number)
    }

    fn kept(mut self, print: Fingerprint) -> Trashed {
        self.moved = true;
        Trashed {
            print,
            trash: std::mem::take(&mut self.bound.trash),
            name: std::mem::take(&mut self.trash_name),
            original: std::mem::take(&mut self.bound.original),
        }
    }

    fn info_file(&self) -> PathBuf {
        self.bound
            .trash
            .join("info")
            .join(info_name(&self.trash_name))
    }

    fn still_holds_its_info(&self) -> bool {
        match (self.file.metadata(), self.info_file().symlink_metadata()) {
            (Ok(held), Ok(there)) => held.dev() == there.dev() && held.ino() == there.ino(),
            _ => false,
        }
    }
}

impl Drop for Recorded {
    fn drop(&mut self) {
        if self.moved || !self.still_holds_its_info() {
            return;
        }
        let info_file = self.info_file();
        if let Err(cleanup) = fs::remove_file(&info_file) {
            log::warn!("{} was left behind: {cleanup}", info_file.display());
        }
    }
}
