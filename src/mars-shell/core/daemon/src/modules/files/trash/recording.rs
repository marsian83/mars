use std::convert::Infallible;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;

use jiff::Zoned;

use super::super::moving::{self, MoveError};
use super::folders::trash_folder;
#[cfg(test)]
use super::steps;
use super::{INFO_SUFFIX, LONGEST_NAME_BYTES, Trashed, Usable, cut_to_fit, info_name};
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

const SYNCED_SIDE_BY_SIDE: usize = 64;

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

pub(crate) enum NotMoved<Why> {
    Unwanted(Why),
    Failed(io::Error),
}

impl<Why> From<io::Error> for NotMoved<Why> {
    fn from(error: io::Error) -> NotMoved<Why> {
        NotMoved::Failed(error)
    }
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

pub(crate) fn made_durable<'batch>(
    batch: impl IntoIterator<Item = &'batch mut Recorded>,
    held_up: &(impl Fn() -> bool + Sync),
) {
    let mut batch: Vec<&mut Recorded> = batch.into_iter().collect();
    for recorded in &batch {
        started_writing_back(&recorded.file);
    }
    let share = batch.len().div_ceil(SYNCED_SIDE_BY_SIDE).max(1);
    thread::scope(|scope| {
        let mut shares = batch.chunks_mut(share);
        let own = shares.next();
        #[cfg(test)]
        let mut threads = 1;
        for other in shares {
            let started =
                thread::Builder::new().spawn_scoped(scope, move || each_synced(other, held_up));
            if started.is_err() {
                break;
            }
            #[cfg(test)]
            {
                threads += 1;
            }
        }
        each_synced(own.unwrap_or_default(), held_up);
        #[cfg(test)]
        steps::note_side_by_side(threads);
    });
    each_synced(&mut batch, held_up);
    #[cfg(test)]
    for recorded in &batch {
        if matches!(recorded.synced, Some(Ok(()))) {
            steps::note(steps::Step::Synced);
        }
    }
}

fn each_synced(share: &mut [&mut Recorded], held_up: &impl Fn() -> bool) {
    for recorded in share {
        if held_up() {
            return;
        }
        if recorded.synced.is_none() {
            recorded.synced = Some(recorded.file.sync_data());
        }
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

    pub(crate) fn moving_from(mut self, current: &Path) -> Recorded {
        self.bound.current = current.to_path_buf();
        self
    }

    pub(crate) fn is_for(&self, usable: &Usable) -> bool {
        self.bound.recorded == usable.recorded
            && trash_folder(&usable.place).is_ok_and(|trash| trash == self.bound.trash)
    }

    pub(crate) fn moved_in(self) -> io::Result<Trashed> {
        self.moved_in_unless(|_| None::<Infallible>)
            .map_err(|stayed| match stayed {
                NotMoved::Unwanted(never) => match never {},
                NotMoved::Failed(error) => error,
            })
    }

    pub(crate) fn moved_in_unless<Why>(
        mut self,
        unwanted: impl Fn(&Fingerprint) -> Option<Why>,
    ) -> Result<Trashed, NotMoved<Why>> {
        loop {
            self.synced.take().unwrap_or_else(|| synced(&self.file))?;
            if !self.still_holds_its_info() {
                self = self.recorded_again()?;
                continue;
            }
            let print = Fingerprint::read(&self.bound.current).map_err(io::Error::from)?;
            if let Some(why) = unwanted(&print) {
                return Err(NotMoved::Unwanted(why));
            }
            match self.moved() {
                Ok(()) => return Ok(self.kept(print)),
                Err(MoveError::Taken) => self = self.under_next_name()?,
                Err(MoveError::Failed(error)) => return Err(NotMoved::Failed(error)),
                Err(error @ MoveError::NoReplaceUnsupported) => {
                    return Err(NotMoved::Failed(io::Error::other(error)));
                }
            }
        }
    }

    fn moved(&self) -> Result<(), MoveError> {
        let inside = self.bound.trash.join("files").join(&self.trash_name);
        moving::moved_without_replacing(&self.bound.current, &inside)?;
        #[cfg(test)]
        steps::note(steps::Step::Moved);
        Ok(())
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
