use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::super::files::trash::MountTable;
use super::job::{JobId, JobKind, Problem, ProblemCode, Request, Settled, SourcePrint};
use super::mounts::{self, MountKind};
use super::placing::{self, Placer};
use super::removing;
use super::walking::Folder;
use crate::util::wire_path::StoredPath;
use crate::util::xdg;

const SYNC_EVERY: Duration = Duration::from_secs(2);
const EXTENSION: &str = "jsonl";
const OLDER_EXTENSION: &str = "json";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    kind: String,
    sources: Vec<StoredPath>,
    into: Option<StoredPath>,
    window: Option<String>,
    started: f64,
    partly_landed: Vec<Settled>,
    prints: Vec<SourcePrint>,
    #[serde(skip_serializing)]
    finished: Vec<StoredPath>,
    #[serde(skip_serializing)]
    temp_folders: Vec<StoredPath>,
    #[serde(skip_serializing)]
    replacing: Option<StoredPath>,
    #[serde(skip)]
    unreadable: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
    Finished(StoredPath),
    TempFolder(StoredPath),
    Replacing(StoredPath),
    Replaced,
}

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

fn path_of(folder: &Path, id: JobId, kind: JobKind) -> PathBuf {
    folder.join(format!("{id}.{kind}.{EXTENSION}"))
}

fn appended_to(path: &Path) -> io::Result<(fs::File, u64)> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    let length = file.metadata()?.len();
    if length > 0 && !ends_a_line(&file, length)? {
        file.write_all(b"\n")?;
    }
    Ok((file, length))
}

fn ends_a_line(file: &fs::File, length: u64) -> io::Result<bool> {
    let mut last = [0];
    file.read_exact_at(&mut last, length - 1)?;
    Ok(last == *b"\n")
}

#[must_use]
pub(super) fn earlier_run_swept(folder: &Path, id: JobId, kind: JobKind) -> Vec<Problem> {
    let path = path_of(folder, id, kind);
    if !path.exists() {
        return Vec::new();
    }
    let record = recorded(&path, &kind.to_string());
    let mut folders: Vec<PathBuf> = record.temp_folders.into_iter().map(PathBuf::from).collect();
    folders.extend(record.into.map(PathBuf::from));
    let mut problems = parts_removed(&folders, id.0);
    if let Some(target) = record.replacing.map(PathBuf::from) {
        let table = MountTable::read();
        if replace_settled(&table, &target) {
            let _named_again_if_unwritten = replace_dropped(&path);
        }
        problems.extend(replace_cut_off(&table, target));
    }
    problems
}

fn replace_settled(table: &MountTable, target: &Path) -> bool {
    mounts::stallable_top_in(table, target).is_none()
        && fs::symlink_metadata(target)
            .map_or_else(|error| error.kind() == io::ErrorKind::NotFound, |_| true)
}

fn replace_dropped(journal: &Path) -> io::Result<()> {
    let (mut file, _) = appended_to(journal)?;
    file.write_all(&line_of(&Line::Replaced)?)
}

fn line_of(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

#[derive(Debug)]
pub(super) struct CutOff {
    pub id: JobId,
    pub kind: String,
    pub sources: Vec<PathBuf>,
    pub into: Option<PathBuf>,
    pub window: Option<String>,
    pub started: f64,
    pub finished: HashSet<PathBuf>,
    pub partly_landed: Vec<Settled>,
    pub prints: Vec<SourcePrint>,
    pub problems: Vec<Problem>,
    pub parts_on_mounts: Vec<PathBuf>,
    pub journal: PathBuf,
}

#[must_use]
pub(super) fn cut_off_jobs(folder: &Path) -> Vec<CutOff> {
    let Ok(found) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let table = MountTable::read();
    let mut cut = Vec::new();
    for entry in found.flatten() {
        let file = entry.path();
        let Some((id, kind)) = job_of(&file) else {
            fs::remove_file(&file).ok();
            continue;
        };
        let job = cleaned_up(id, recorded(&file, kind), &table, file);
        if job.parts_on_mounts.is_empty() {
            fs::remove_file(&job.journal).ok();
        }
        cut.push(job);
    }
    cut.sort_by_key(|cut| cut.id);
    cut
}

fn job_of(file: &Path) -> Option<(JobId, &str)> {
    let extension = file.extension()?;
    if extension != EXTENSION && extension != OLDER_EXTENSION {
        return None;
    }
    let stem = file.file_stem()?.to_str()?;
    let (id, kind) = stem.split_once('.').unwrap_or((stem, ""));
    Some((id.parse().ok()?, kind))
}

fn recorded(file: &Path, kind_in_name: &str) -> Record {
    let text = fs::read(file).unwrap_or_default();
    let mut lines = text.split(|byte| *byte == b'\n');
    let mut record = lines
        .next()
        .and_then(|first| serde_json::from_slice(first).ok())
        .unwrap_or_else(|| Record {
            kind: kind_in_name.to_string(),
            started: modified_s(file),
            unreadable: true,
            ..Record::default()
        });
    for line in lines.filter_map(|line| serde_json::from_slice(line).ok()) {
        match line {
            Line::Finished(source) => record.finished.push(source),
            Line::TempFolder(folder) => record.temp_folders.push(folder),
            Line::Replacing(target) => record.replacing = Some(target),
            Line::Replaced => record.replacing = None,
        }
    }
    record
}

fn modified_s(file: &Path) -> f64 {
    fs::metadata(file)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |since| since.as_secs_f64())
}

fn cleaned_up(id: JobId, record: Record, table: &MountTable, journal: PathBuf) -> CutOff {
    let sources: Vec<PathBuf> = record.sources.into_iter().map(PathBuf::from).collect();
    let finished: HashSet<PathBuf> = record.finished.into_iter().map(PathBuf::from).collect();
    let into = record.into.map(PathBuf::from);
    let mut folders: Vec<PathBuf> = record.temp_folders.into_iter().map(PathBuf::from).collect();
    folders.extend(into.clone());
    let (parts_on_mounts, folders): (Vec<PathBuf>, Vec<PathBuf>) = folders
        .into_iter()
        .partition(|folder| mounts::stallable_top_in(table, folder).is_some());
    let mut problems = parts_removed(&folders, id.0);
    if record.unreadable {
        problems.push(Problem {
            path: journal.clone(),
            code: ProblemCode::CutOff,
            msg: "Its own record was cut off too, so what else it had done is unknown".into(),
        });
    }
    problems.extend(
        sources
            .iter()
            .filter(|source| !finished.contains(*source))
            .map(|source| Problem {
                path: source.clone(),
                code: ProblemCode::CutOff,
                msg: "It was cut off when the shell stopped".into(),
            }),
    );
    problems.extend(
        record
            .replacing
            .map(PathBuf::from)
            .and_then(|target| replace_cut_off(table, target)),
    );
    CutOff {
        id,
        kind: record.kind,
        sources,
        into,
        window: record.window,
        started: record.started,
        finished,
        partly_landed: record.partly_landed,
        prints: record.prints,
        problems,
        parts_on_mounts,
        journal,
    }
}

#[must_use]
pub(super) fn parts_removed(folders: &[PathBuf], job: u64) -> Vec<Problem> {
    folders
        .iter()
        .flat_map(|folder| swept(folder, JobId(job)))
        .collect()
}

fn swept(folder: &Path, job: JobId) -> Vec<Problem> {
    let opened = match Folder::open(folder) {
        Ok(opened) => opened,
        Err(rustix::io::Errno::NOENT) => return Vec::new(),
        Err(_) => return vec![unremoved(folder)],
    };
    let Ok(names) = opened.names() else {
        return vec![unremoved(folder)];
    };
    let placer = Placer::new(job, MountKind::of(folder));
    let mut problems = Vec::new();
    let mut removed = true;
    for name in names {
        if let Some(target) = placer.aside_of(&name) {
            problems.extend(set_aside_again(&placer, &opened, &name, target));
        } else if placer.temp_of(&name).is_some() {
            removed &= removing::remove_tree(&opened, &name, None).is_ok();
        }
    }
    if !removed {
        problems.push(unremoved(folder));
    }
    problems
}

fn set_aside_again(
    placer: &Placer,
    folder: &Folder,
    aside: &OsStr,
    target: &OsStr,
) -> Option<Problem> {
    let stopped = "The shell stopped while it was moving or replacing this";
    let (code, msg) = match placer.renamed(folder, aside, folder, target) {
        Ok(()) if !placing::may_be_cut(aside) => return None,
        Ok(()) => (
            ProblemCode::CutOff,
            format!(
                "{stopped}; its name may have been shortened; it is back as {}",
                target.to_string_lossy()
            ),
        ),
        Err(_) => match placer.kept_both(folder, aside, folder, target) {
            Ok(kept) => (
                ProblemCode::KeptBoth,
                format!(
                    "{stopped}; kept both, the other as {}",
                    kept.to_string_lossy()
                ),
            ),
            Err(error) => (
                ProblemCode::Failed,
                format!(
                    "{stopped}; the other file is left at {} ({error})",
                    folder.path_of(aside).display()
                ),
            ),
        },
    };
    Some(Problem {
        path: folder.path_of(target),
        code,
        msg,
    })
}

fn replace_cut_off(table: &MountTable, target: PathBuf) -> Option<Problem> {
    let msg = if mounts::stallable_top_in(table, &target).is_some() {
        "The shell stopped while it was replacing this; if it is missing, the old one is in the Trash"
    } else if fs::symlink_metadata(&target)
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        "The shell stopped while it was replacing this; the old one is in the Trash"
    } else {
        return None;
    };
    Some(Problem {
        path: target,
        code: ProblemCode::CutOff,
        msg: msg.into(),
    })
}

fn unremoved(folder: &Path) -> Problem {
    Problem {
        path: folder.to_path_buf(),
        code: ProblemCode::Failed,
        msg: "Unfinished pieces here couldn't be removed".into(),
    }
}

#[cfg(test)]
mod tests;
