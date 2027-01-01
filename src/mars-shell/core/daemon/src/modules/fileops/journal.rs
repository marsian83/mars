use std::borrow::Cow;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::answered::AnsweredScan;
use super::job::{JobId, Request, SettledClash};
use crate::util::wire_path::StoredPath;
use crate::util::xdg;

mod cut_off;
mod record;
mod sweeping;

use record::{Line, Record, appended_to, line_of, path_of};

pub(super) use cut_off::{CutOff, cut_off_jobs, earlier_run_swept};
pub(super) use sweeping::parts_removed;

const SYNC_EVERY: Duration = Duration::from_secs(2);

pub(super) struct Journal {
    folder: PathBuf,
    path: PathBuf,
    file: fs::File,
    folders: HashSet<PathBuf>,
    synced_folders: HashSet<PathBuf>,
    replacing: bool,
    synced_at: Option<Instant>,
}

#[must_use]
pub(super) fn folder() -> PathBuf {
    xdg::state().join("mars/fileops")
}

impl Journal {
    pub(super) fn begin(
        folder: &Path,
        id: JobId,
        request: &Request,
        started: f64,
    ) -> io::Result<Journal> {
        fs::create_dir_all(folder)?;
        let record = Record {
            kind: request.kind.to_string(),
            sources: request
                .sources
                .iter()
                .map(|path| path.as_path().into())
                .collect(),
            into: request.into.as_deref().map(StoredPath::from),
            window: request.window.clone(),
            started,
            on_clash: request.on_clash,
            answered: request.answered.clone(),
            settled_clashes: request.settled_clashes.clone(),
            partly_landed: request.partly_landed.clone(),
            prints: request.prints.clone(),
            ..Record::default()
        };
        let path = path_of(folder, id, request.kind);
        let (mut file, length) = appended_to(&path)?;
        if length == 0 {
            file.write_all(&line_of(&record)?)?;
        }
        Ok(Journal {
            folder: folder.to_path_buf(),
            path,
            file,
            folders: HashSet::new(),
            synced_folders: HashSet::new(),
            replacing: false,
            synced_at: None,
        })
    }

    pub(super) fn finished(&mut self, source: &Path) -> io::Result<()> {
        self.written(&Line::Finished(source.into()))
    }

    pub(super) fn answered(&mut self, scan: &AnsweredScan) -> io::Result<()> {
        self.written(&Line::Answered(Cow::Borrowed(scan)))
    }

    pub(super) fn settled_clash(&mut self, clash: &SettledClash) -> io::Result<()> {
        self.written(&Line::SettledClash(Cow::Borrowed(clash)))
    }

    pub(super) fn temp_folder(&mut self, folder: &Path) -> io::Result<()> {
        if !self.synced_folders.insert(folder.to_path_buf()) {
            return Ok(());
        }
        if self.folders.insert(folder.to_path_buf()) {
            self.file
                .write_all(&line_of(&Line::TempFolder(folder.into()))?)?;
        }
        self.sync()
    }

    pub(super) fn aside_folder(&mut self, folder: &Path) -> io::Result<()> {
        if !self.folders.insert(folder.to_path_buf()) {
            return Ok(());
        }
        self.written(&Line::TempFolder(folder.into()))
    }

    pub(super) fn replacing(&mut self, target: &Path) -> io::Result<()> {
        self.file
            .write_all(&line_of(&Line::Replacing(target.into()))?)?;
        self.replacing = true;
        self.sync()
    }

    pub(super) fn replaced(&mut self) -> io::Result<()> {
        if !std::mem::take(&mut self.replacing) {
            return Ok(());
        }
        self.written(&Line::Replaced)
    }

    pub(super) fn end(self) -> io::Result<()> {
        fs::remove_file(&self.path)
    }

    fn written(&mut self, line: &Line) -> io::Result<()> {
        self.file.write_all(&line_of(line)?)?;
        if self
            .synced_at
            .is_some_and(|synced| synced.elapsed() >= SYNC_EVERY)
        {
            self.sync()?;
        }
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()?;
        if self.synced_at.is_none() {
            fs::File::open(&self.folder)?.sync_all()?;
        }
        self.synced_at = Some(Instant::now());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
